package com.fastdesk.mobile

import android.media.AudioAttributes
import android.media.AudioFormat
import android.media.AudioTrack
import android.media.MediaCodec
import android.media.MediaFormat
import android.os.Process
import android.util.Log
import java.nio.ByteBuffer
import java.nio.ByteOrder

internal class StreamAudioPlayer(initiallyMuted: Boolean) {
    @Volatile private var muted = initiallyMuted
    @Volatile private var closed = false
    private var thread: Thread? = null

    @Synchronized
    fun start() {
        if (thread == null && !closed) {
            thread = Thread(::play, "FastDesk audio").apply { start() }
        }
    }

    fun setMuted(value: Boolean) {
        muted = value
    }

    @Synchronized
    fun close() {
        closed = true
    }

    private fun play() {
        runCatching { Process.setThreadPriority(Process.THREAD_PRIORITY_AUDIO) }
        var generation = 0L
        var playback: OpusPlayback? = null
        var retryAtNs = 0L
        try {
            while (!closed) {
                val current = NativeCore.streamAudioGeneration()
                if (generation != current) {
                    playback?.close()
                    playback = null
                    retryAtNs = 0L
                    generation = current
                }
                val packet = NativeCore.streamNextAudioPacket(
                    generation,
                    if (playback == null) 25L else 5L
                )
                if (closed || NativeCore.streamAudioGeneration() != generation) continue

                try {
                    val active = playback
                    if (active != null) {
                        active.drain(muted)
                    }
                    if (packet != null && packet.size > AUDIO_HEADER_BYTES &&
                        ByteBuffer.wrap(packet).order(ByteOrder.LITTLE_ENDIAN).int == SAMPLE_RATE &&
                        (retryAtNs == 0L || System.nanoTime() >= retryAtNs)
                    ) {
                        val decoder = playback ?: OpusPlayback().also { playback = it }
                        decoder.submit(packet)
                        if (!closed && NativeCore.streamAudioGeneration() == generation) {
                            decoder.drain(muted)
                        }
                    }
                } catch (error: Exception) {
                    Log.w(TAG, "Could not play Core audio", error)
                    playback?.close()
                    playback = null
                    retryAtNs = System.nanoTime() + 1_000_000_000L
                }
            }
        } finally {
            playback?.close()
        }
    }

    private class OpusPlayback {
        private class PcmBuffer(val index: Int, val bytes: ByteBuffer) {
            val receivedAtNs = System.nanoTime()
        }

        private val codec = openDecoder()
        private val bufferInfo = MediaCodec.BufferInfo()
        private var track: AudioTrack? = null
        private var pendingPcm: PcmBuffer? = null
        private var appliedMute: Boolean? = null
        private val startNs = System.nanoTime()

        fun submit(packet: ByteArray) {
            val index = codec.dequeueInputBuffer(5_000L)
            if (index < 0) return
            val length = packet.size - AUDIO_HEADER_BYTES
            val input = checkNotNull(codec.getInputBuffer(index))
            input.put(packet, AUDIO_HEADER_BYTES, length)
            val timeUs = (System.nanoTime() - startNs) / 1_000L
            codec.queueInputBuffer(index, 0, length, timeUs, 0)
        }

        fun drain(muted: Boolean) {
            applyMute(muted)
            while (true) {
                val pending = pendingPcm
                if (pending != null) {
                    val sink = checkNotNull(track)
                    // Retry short writes while the sample is still fresh.
                    if (System.nanoTime() - pending.receivedAtNs < MAX_PCM_AGE_NS) {
                        val written = sink.write(
                            pending.bytes,
                            pending.bytes.remaining(),
                            AudioTrack.WRITE_NON_BLOCKING
                        )
                        check(written >= 0) { "AudioTrack write failed ($written)" }
                        if (pending.bytes.hasRemaining()) return
                    }
                    codec.releaseOutputBuffer(pending.index, false)
                    pendingPcm = null
                }
                when (val index = codec.dequeueOutputBuffer(bufferInfo, 0L)) {
                    MediaCodec.INFO_OUTPUT_FORMAT_CHANGED -> {
                        track?.let(::releaseTrack)
                        track = null
                        track = openTrack(codec.outputFormat)
                        appliedMute = null
                        applyMute(muted)
                        track?.play()
                    }
                    else -> {
                        if (index < 0) return
                        val pcm = codec.getOutputBuffer(index)
                        if (track == null || pcm == null || bufferInfo.size <= 0) {
                            codec.releaseOutputBuffer(index, false)
                            continue
                        }
                        pcm.limit(bufferInfo.offset + bufferInfo.size)
                        pcm.position(bufferInfo.offset)
                        pendingPcm = PcmBuffer(index, pcm)
                    }
                }
            }
        }

        private fun applyMute(muted: Boolean) {
            val sink = track ?: return
            if (appliedMute != muted) {
                check(sink.setVolume(if (muted) 0f else 1f) == AudioTrack.SUCCESS)
                appliedMute = muted
            }
        }

        fun close() {
            track?.let(::releaseTrack)
            runCatching { codec.release() }
        }
    }

    private companion object {
        const val TAG = "FastDeskAudio"
        const val AUDIO_HEADER_BYTES = 4
        const val SAMPLE_RATE = 48_000
        const val CHANNELS = 2
        const val MAX_PCM_AGE_NS = 20_000_000L

        fun openDecoder(): MediaCodec {
            val format = MediaFormat.createAudioFormat(MediaFormat.MIMETYPE_AUDIO_OPUS, SAMPLE_RATE, CHANNELS)
            // The live Core stream starts at the first received packet, without an Ogg header.
            val header = ByteBuffer.allocate(19).order(ByteOrder.LITTLE_ENDIAN)
                .put("OpusHead".toByteArray(Charsets.US_ASCII))
                .put(1)
                .put(CHANNELS.toByte())
                .putShort(0)
                .putInt(SAMPLE_RATE)
                .putShort(0)
                .put(0)
            header.flip()
            format.setByteBuffer("csd-0", header)
            format.setByteBuffer("csd-1", opusTimeNs(0L))
            format.setByteBuffer("csd-2", opusTimeNs(80_000_000L))
            val decoder = MediaCodec.createDecoderByType(MediaFormat.MIMETYPE_AUDIO_OPUS)
            try {
                decoder.configure(format, null, null, 0)
                decoder.start()
                return decoder
            } catch (error: Exception) {
                runCatching { decoder.release() }
                throw error
            }
        }

        fun opusTimeNs(value: Long): ByteBuffer =
            ByteBuffer.allocate(8).order(ByteOrder.nativeOrder()).apply {
                putLong(value)
                flip()
            }

        fun openTrack(format: MediaFormat): AudioTrack {
            val rate = format.getInteger(MediaFormat.KEY_SAMPLE_RATE)
            val channels = when (format.getInteger(MediaFormat.KEY_CHANNEL_COUNT)) {
                1 -> AudioFormat.CHANNEL_OUT_MONO
                2 -> AudioFormat.CHANNEL_OUT_STEREO
                else -> error("Unsupported Core audio channel count")
            }
            val encoding = if (format.containsKey(MediaFormat.KEY_PCM_ENCODING)) {
                format.getInteger(MediaFormat.KEY_PCM_ENCODING)
            } else {
                AudioFormat.ENCODING_PCM_16BIT
            }
            val minimum = AudioTrack.getMinBufferSize(rate, channels, encoding)
            check(minimum > 0) { "Unsupported Core audio output format" }
            val track = AudioTrack.Builder()
                .setAudioAttributes(
                    AudioAttributes.Builder()
                        .setUsage(AudioAttributes.USAGE_GAME)
                        .setContentType(AudioAttributes.CONTENT_TYPE_MUSIC)
                        .build()
                )
                .setAudioFormat(
                    AudioFormat.Builder()
                        .setSampleRate(rate)
                        .setChannelMask(channels)
                        .setEncoding(encoding)
                        .build()
                )
                .setTransferMode(AudioTrack.MODE_STREAM)
                .setPerformanceMode(AudioTrack.PERFORMANCE_MODE_LOW_LATENCY)
                .setBufferSizeInBytes(minimum)
                .build()
            if (track.state != AudioTrack.STATE_INITIALIZED) {
                releaseTrack(track)
                error("Could not initialize Core AudioTrack")
            }
            return track
        }

        fun releaseTrack(track: AudioTrack) {
            runCatching { track.pause() }
            runCatching { track.flush() }
            runCatching { track.release() }
        }
    }
}
