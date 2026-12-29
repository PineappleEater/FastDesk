package com.fastdesk.mobile

import android.media.MediaCodec
import android.media.MediaFormat
import android.os.Build
import android.util.Log
import android.view.Surface
import java.nio.ByteBuffer

/** One codec per output surface and native session. Input uses Annex B. */
internal class MediaCodecVideoDecoder(private val requestIdr: () -> Unit) {
    private var codec: MediaCodec? = null
    private var surface: Surface? = null
    private var generation = 0L
    private var latestGeneration = 0L
    private data class Format(val mime: String, val width: Int, val height: Int)
    private var format: Format? = null
    private var config: ByteArray? = null
    private var configQueued = false
    private var waitingForIdr = true
    private val info = MediaCodec.BufferInfo()
    private var submittedOutput = false

    @Volatile var targetFps: Int = 60
    @Volatile var attached = false
        private set
    @Volatile var presented = false
        private set
    @Volatile var failed = false
        private set

    private fun applySurfaceFrameRate(s: Surface) {
        if (Build.VERSION.SDK_INT >= 30) {
            runCatching {
                s.setFrameRate(
                    targetFps.coerceIn(30, 240).toFloat(),
                    Surface.FRAME_RATE_COMPATIBILITY_DEFAULT
                )
            }
        }
    }

    @Synchronized fun updateTargetFps(fps: Int) {
        val clamped = fps.coerceIn(30, 240)
        if (targetFps == clamped) return
        targetFps = clamped
        surface?.takeIf { it.isValid }?.let(::applySurfaceFrameRate)
    }

    @Synchronized fun attachSurface(target: Surface) {
        closeCodec()
        surface = target
        applySurfaceFrameRate(target)
        attached = true
        failed = false
        if (generation != 0L) requestIdr()
    }

    @Synchronized fun detachSurface() {
        attached = false
        closeCodec()
        surface = null
    }

    @Synchronized fun resetSession() {
        generation = 0L
        closeCodec()
        format = null
        config = null
        failed = false
    }

    @Synchronized fun beginSession(id: Long) {
        if (id <= 0 || id < latestGeneration) return
        resetSession()
        generation = id
        latestGeneration = id
        if (attached) requestIdr()
    }

    // TextureView also updates on layout. Require a released output buffer first.
    @Synchronized fun textureUpdated() {
        if (generation != 0L && submittedOutput && attached) presented = true
    }

    @Synchronized fun pump(packet: ByteArray?, id: Long) {
        if (id != generation || generation == 0L || failed) return
        try {
            if (packet != null && packet.size > 17) submit(packet)
            // Poll even on a receive timeout. A VFR stream can go quiet immediately after IDR.
            codec?.let { drain(it) }
        } catch (error: Exception) {
            Log.w("FastDeskVideo", "Decoder failed for $format", error)
            closeCodec()
            failed = true
        }
    }

    private fun submit(packet: ByteArray) {
        val flags = packet[0].toInt()
        val header = ByteBuffer.wrap(packet, 1, 16)
        val mime = if (flags and 4 != 0) MediaFormat.MIMETYPE_VIDEO_HEVC else MediaFormat.MIMETYPE_VIDEO_AVC
        val next = Format(mime, header.int, header.int)
        val pts = header.long
        if (next.width <= 0 || next.height <= 0) return
        if (format != next) {
            closeCodec()
            format = next
            config = null
        }
        if (flags and 1 != 0) {
            val updated = packet.copyOfRange(17, packet.size)
            if (!updated.contentEquals(config)) {
                closeCodec()
                config = updated
            }
            return
        }
        val output = surface?.takeIf { it.isValid } ?: return
        val csd = config ?: return
        if (waitingForIdr && flags and 2 == 0) return
        val decoder = codec ?: create(next, output).also { codec = it }
        drain(decoder)
        if (!configQueued) {
            if (!queue(decoder, csd, 0, 0L, MediaCodec.BUFFER_FLAG_CODEC_CONFIG)) return
            configQueued = true
        }
        if (queue(decoder, packet, 17, pts, 0)) waitingForIdr = false
    }

    private fun create(spec: Format, target: Surface): MediaCodec {
        fun start(lowLatency: Boolean): MediaCodec {
            val decoder = MediaCodec.createDecoderByType(spec.mime)
            try {
                val media = MediaFormat.createVideoFormat(spec.mime, spec.width, spec.height)
                if (lowLatency && Build.VERSION.SDK_INT >= 30) {
                    media.setInteger(MediaFormat.KEY_LOW_LATENCY, 1)
                }
                decoder.configure(media, target, null, 0)
                decoder.start()
                return decoder
            } catch (e: Exception) {
                runCatching { decoder.release() }
                throw e
            }
        }
        if (Build.VERSION.SDK_INT >= 30) {
            try { return start(true) } catch (e: Exception) {
                Log.i("FastDeskVideo", "Retrying without low-latency hint", e)
            }
        }
        return start(false)
    }

    private fun queue(decoder: MediaCodec, data: ByteArray, offset: Int, pts: Long, flags: Int): Boolean {
        val index = decoder.dequeueInputBuffer(8000L)
        if (index < 0) {
            if (!waitingForIdr) requestIdr()
            waitingForIdr = true
            return false
        }
        val buffer = checkNotNull(decoder.getInputBuffer(index))
        buffer.clear()
        val count = data.size - offset
        check(buffer.remaining() >= count) { "Video frame exceeds decoder capacity" }
        buffer.put(data, offset, count)
        decoder.queueInputBuffer(index, 0, count, pts, flags)
        return true
    }

    private fun drain(decoder: MediaCodec) {
        // Present only the latest of the already-decoded outputs. Never skip
        // the compressed reference pictures needed to decode it.
        var newest = -1
        while (true) {
            val index = decoder.dequeueOutputBuffer(info, 0L)
            when {
                index >= 0 -> {
                    if (info.flags and MediaCodec.BUFFER_FLAG_CODEC_CONFIG == 0) {
                        if (newest >= 0) decoder.releaseOutputBuffer(newest, false)
                        newest = index
                    } else decoder.releaseOutputBuffer(index, false)
                }
                index == MediaCodec.INFO_OUTPUT_FORMAT_CHANGED -> continue
                else -> break
            }
        }
        if (newest >= 0) {
            decoder.releaseOutputBuffer(newest, true)
            submittedOutput = true
        }
    }

    private fun closeCodec() {
        codec?.let { decoder ->
            runCatching { decoder.stop() }
            runCatching { decoder.release() }
        }
        codec = null
        submittedOutput = false
        presented = false
        configQueued = false
        waitingForIdr = true
    }

    @Synchronized fun release() {
        resetSession()
        detachSurface()
    }
}
