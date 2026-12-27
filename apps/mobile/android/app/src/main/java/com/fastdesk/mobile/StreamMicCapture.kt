package com.fastdesk.mobile

import android.annotation.SuppressLint
import android.media.AudioFormat
import android.media.AudioRecord
import android.media.MediaRecorder
import android.media.audiofx.AcousticEchoCanceler
import android.media.audiofx.NoiseSuppressor
import android.os.Process
import android.util.Log
import kotlin.math.min
import kotlin.math.sqrt

internal class StreamMicCapture(
    private val onLevel: (Float) -> Unit
) {
    @Volatile private var running = false
    private var thread: Thread? = null

    @Synchronized
    fun start() {
        if (running) return
        running = true
        thread = Thread(::captureLoop, "FastDesk mic").apply { start() }
    }

    @Synchronized
    fun stop() {
        if (!running) return
        running = false
        thread?.interrupt()
        thread = null
        onLevel(0f)
    }

    @SuppressLint("MissingPermission")
    private fun captureLoop() {
        runCatching { Process.setThreadPriority(Process.THREAD_PRIORITY_URGENT_AUDIO) }
        var record: AudioRecord? = null
        var aec: AcousticEchoCanceler? = null
        var ns: NoiseSuppressor? = null
        try {
            val chosen = openRecorder() ?: return
            record = chosen.first
            val sampleRate = chosen.second
            val sessionId = record.audioSessionId
            if (AcousticEchoCanceler.isAvailable()) {
                aec = runCatching {
                    AcousticEchoCanceler.create(sessionId)?.apply { enabled = true }
                }.getOrNull()
            }
            if (NoiseSuppressor.isAvailable()) {
                ns = runCatching {
                    NoiseSuppressor.create(sessionId)?.apply { enabled = true }
                }.getOrNull()
            }

            val chunkSamples = sampleRate / 50 // 20 ms
            val buf = ShortArray(chunkSamples)
            var lastLevelNs = 0L
            record.startRecording()

            while (running) {
                var offset = 0
                while (running && offset < chunkSamples) {
                    val n = record.read(buf, offset, chunkSamples - offset)
                    if (n <= 0) break
                    offset += n
                }
                if (!running || offset == 0) break
                val slice = if (offset == chunkSamples) buf else buf.copyOf(offset)
                NativeCore.coreSendMicPcm(slice, sampleRate)

                val now = System.nanoTime()
                if (now - lastLevelNs >= 80_000_000L) {
                    lastLevelNs = now
                    var sumSq = 0.0
                    for (i in 0 until offset) {
                        val f = slice[i] / 32768.0
                        sumSq += f * f
                    }
                    val rms = sqrt(sumSq / offset.coerceAtLeast(1))
                    onLevel(min(1f, (rms * 5.0).toFloat()))
                }
            }
        } catch (error: Exception) {
            Log.w(TAG, "Microphone capture stopped", error)
        } finally {
            runCatching { aec?.release() }
            runCatching { ns?.release() }
            runCatching { record?.stop() }
            runCatching { record?.release() }
            onLevel(0f)
        }
    }

    @SuppressLint("MissingPermission")
    private fun openRecorder(): Pair<AudioRecord, Int>? {
        for (rate in intArrayOf(24_000, 16_000)) {
            val minBytes = AudioRecord.getMinBufferSize(
                rate,
                AudioFormat.CHANNEL_IN_MONO,
                AudioFormat.ENCODING_PCM_16BIT
            )
            if (minBytes <= 0) continue
            val chunkBytes = (rate / 50) * 2
            val bufBytes = maxOf(minBytes, chunkBytes * 4)
            val rec = runCatching {
                AudioRecord(
                    MediaRecorder.AudioSource.VOICE_COMMUNICATION,
                    rate,
                    AudioFormat.CHANNEL_IN_MONO,
                    AudioFormat.ENCODING_PCM_16BIT,
                    bufBytes
                )
            }.getOrNull()
            if (rec != null && rec.state == AudioRecord.STATE_INITIALIZED) {
                return rec to rate
            }
            runCatching { rec?.release() }
        }
        return null
    }

    private companion object {
        const val TAG = "FastDeskMic"
    }
}
