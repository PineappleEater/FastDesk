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
import java.util.concurrent.locks.ReentrantLock
import kotlin.concurrent.withLock

internal class StreamAudioPlayer(
    initiallyMuted: Boolean,
    initiallyBackgrounded: Boolean = false
) {
    private val pauseLock = ReentrantLock()
    private val pauseCondition = pauseLock.newCondition()
    @Volatile private var muted = initiallyMuted
    @Volatile private var backgrounded = initiallyBackgrounded
    @Volatile private var voiceMode = false
    @Volatile private var closed = false
    private var thread: Thread? = null

    private val shouldPause: Boolean
        get() = muted || backgrounded

    @Synchronized
    fun start() {
        if (thread == null && !closed) {
            thread = Thread(::play, "FastDesk audio").apply { start() }
        }
    }

    fun setMuted(value: Boolean) {
        pauseLock.withLock {
            if (muted == value) return
            muted = value
            pauseCondition.signalAll()
        }
    }

    fun setBackgrounded(value: Boolean) {
        pauseLock.withLock {
            if (backgrounded == value) return
            backgrounded = value
            pauseCondition.signalAll()
        }
    }

    fun setVoiceMode(value: Boolean) {
        pauseLock.withLock {
            if (voiceMode == value) return
            voiceMode = value
            pauseCondition.signalAll()
        }
    }

    @Synchronized
    fun close() {
        pauseLock.withLock {
            closed = true
            pauseCondition.signalAll()
        }
    }

    private fun waitWhilePaused() {
        pauseLock.withLock {
            while (!closed && shouldPause) {
                try {
                    pauseCondition.await()
                } catch (_: InterruptedException) {
                    if (closed) return
                }
            }
        }
    }

    private fun play() {
        runCatching { Process.setThreadPriority(Process.THREAD_PRIORITY_AUDIO) }
        var generation = 0L
        var playback: OpusPlayback? = null
        var playbackVoiceMode = voiceMode
        var retryAtNs = 0L
        var wasPaused = false
        try {
            while (!closed) {
                if (shouldPause) {
                    if (playback != null) {
                        playback.close()
                        playback = null
                    }
                    retryAtNs = 0L
                    wasPaused = true
                    waitWhilePaused()
                    continue
                }
                val wantVoice = voiceMode
                if (playback != null && playbackVoiceMode != wantVoice) {
                    playback.close()
                    playback = null
                    playbackVoiceMode = wantVoice
                    retryAtNs = 0L
                }
                if (wasPaused) {
                    wasPaused = false
                    generation = NativeCore.streamAudioGeneration()
                    if (generation != 0L) {
                        // Discard stale packets accumulated while muted or backgrounded.
                        for (i in 0 until 16) {
                            if (NativeCore.streamNextAudioPacket(generation, 0L) == null) break
                        }
                    }
                }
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
                if (closed || shouldPause || NativeCore.streamAudioGeneration() != generation) continue

                try {
                    val active = playback
                    if (active != null) {
                        active.drain()
                    }
                    if (packet != null && packet.size > AUDIO_HEADER_BYTES &&
                        ByteBuffer.wrap(packet).order(ByteOrder.LITTLE_ENDIAN).int == SAMPLE_RATE &&
                        (retryAtNs == 0L || System.nanoTime() >= retryAtNs)
                    ) {
                        val decoder = playback ?: OpusPlayback(wantVoice).also {
                            playback = it
                            playbackVoiceMode = wantVoice
                        }
                        decoder.submit(packet)
                        if (!closed && !shouldPause && NativeCore.streamAudioGeneration() == generation) {
                            decoder.drain()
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

    private class OpusPlayback(private val voiceMode: Boolean) {
        private class PcmBuffer(val index: Int, val bytes: ByteBuffer) {
            val receivedAtNs = System.nanoTime()
        }

        private val codec = openDecoder()
        private val bufferInfo = MediaCodec.BufferInfo()
        private var track: AudioTrack? = null
        private var pendingPcm: PcmBuffer? = null
        private val startNs = System.nanoTime()

        fun submit(packet: ByteArray) {
            val index = codec.dequeueInputBuffer(5_000L)
            if (index < 0) return
            val length = packet.size - AUDIO_HEADER_BYTES
            val input = checkNotNull(codec.getInputBuffer(index))
            input.clear()
            if (input.remaining() < length) {
                codec.queueInputBuffer(index, 0, 0, 0L, 0)
                return
            }
            input.put(packet, AUDIO_HEADER_BYTES, length)
            val timeUs = (System.nanoTime() - startNs) / 1_000L
            codec.queueInputBuffer(index, 0, length, timeUs, 0)
        }

        fun drain() {
            while (true) {
                val pending = pendingPcm
                if (pending != null) {
                    val sink = track
                    if (sink == null) {
                        codec.releaseOutputBuffer(pending.index, false)
                        pendingPcm = null
                        return
                    }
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
                        track = openTrack(codec.outputFormat, voiceMode)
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

        fun close() {
            track?.let(::releaseTrack)
            track = null
            pendingPcm = null
            runCatching { codec.stop() }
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

        fun openTrack(format: MediaFormat, voiceMode: Boolean): AudioTrack {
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
                        .setUsage(if (voiceMode) AudioAttributes.USAGE_VOICE_COMMUNICATION else AudioAttributes.USAGE_GAME)
                        .setContentType(if (voiceMode) AudioAttributes.CONTENT_TYPE_SPEECH else AudioAttributes.CONTENT_TYPE_MUSIC)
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
