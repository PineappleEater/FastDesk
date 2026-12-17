package com.fastdesk.mobile

import android.Manifest
import android.annotation.SuppressLint
import android.content.Context
import android.content.pm.PackageManager
import android.media.AudioFormat
import android.media.AudioRecord
import android.media.MediaCodec
import android.media.MediaFormat
import android.media.MediaRecorder
import android.media.audiofx.AcousticEchoCanceler
import android.media.audiofx.NoiseSuppressor
import android.net.wifi.WifiManager
import android.os.Process
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.platform.LocalContext
import androidx.core.content.ContextCompat
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleEventObserver
import androidx.lifecycle.compose.LocalLifecycleOwner
import java.util.concurrent.atomic.AtomicBoolean

internal class CoreMicStreamer(private val appContext: Context) {
    var active by mutableStateOf(false)
        private set
    var aecActive by mutableStateOf(false)
        private set

    private val running = AtomicBoolean(false)
    @Volatile
    private var worker: Thread? = null

    @SuppressLint("MissingPermission")
    fun start(onMessage: (String) -> Unit): Boolean {
        if (running.get()) return true
        if (ContextCompat.checkSelfPermission(appContext, Manifest.permission.RECORD_AUDIO) !=
            PackageManager.PERMISSION_GRANTED
        ) {
            onMessage("未授予麦克风权限")
            return false
        }
        val enableResp = runCatching {
            NativeCore.json.decodeFromString(GenericOkResp.serializer(), NativeCore.coreMicSetEnabled(true))
        }.getOrNull()
        if (enableResp?.ok != true) {
            onMessage(enableResp?.error ?: "当前连接暂不支持麦克风回传")
            return false
        }

        if (!running.compareAndSet(false, true)) return true
        active = true

        val t = Thread({
            Process.setThreadPriority(Process.THREAD_PRIORITY_URGENT_AUDIO)
            val wifiLock = acquireLowLatencyWifiLock()
            try {
                runCaptureLoop()
            } finally {
                runCatching { NativeCore.coreMicSetEnabled(false) }
                runCatching { if (wifiLock?.isHeld == true) wifiLock.release() }
                running.set(false)
                active = false
                aecActive = false
            }
        }, "fastdesk-mic-uplink")
        t.isDaemon = true
        worker = t
        t.start()
        return true
    }

    fun stop() {
        if (!running.compareAndSet(true, false)) {
            active = false
            aecActive = false
            return
        }
        active = false
        aecActive = false
        val t = worker
        worker = null
        if (t != null && t !== Thread.currentThread()) {
            runCatching { t.join(250L) }
        }
        runCatching { NativeCore.coreMicSetEnabled(false) }
    }

    @Suppress("DEPRECATION")
    private fun acquireLowLatencyWifiLock(): WifiManager.WifiLock? = runCatching {
        val wm = appContext.applicationContext.getSystemService(Context.WIFI_SERVICE) as? WifiManager
            ?: return@runCatching null
        val mode = if (android.os.Build.VERSION.SDK_INT >= 29) {
            WifiManager.WIFI_MODE_FULL_LOW_LATENCY
        } else {
            WifiManager.WIFI_MODE_FULL_HIGH_PERF
        }
        wm.createWifiLock(mode, "FastDesk:LowLatencyMic").apply {
            setReferenceCounted(false)
            acquire()
        }
    }.getOrNull()

    private class OpenedRecorder(
        val record: AudioRecord,
        val aec: AcousticEchoCanceler?,
        val ns: NoiseSuppressor?,
        val source: Int
    ) {
        fun close() {
            runCatching { aec?.release() }
            runCatching { ns?.release() }
            runCatching {
                if (record.recordingState == AudioRecord.RECORDSTATE_RECORDING) {
                    record.stop()
                }
            }
            runCatching { record.release() }
        }
    }

    @SuppressLint("MissingPermission")
    private fun openAudioRecord(source: Int, frameSamples: Int): OpenedRecorder? {
        val sampleRate = 48_000
        val minBuf = AudioRecord.getMinBufferSize(
            sampleRate,
            AudioFormat.CHANNEL_IN_MONO,
            AudioFormat.ENCODING_PCM_16BIT
        )
        if (minBuf <= 0) return null
        val targetBytes = maxOf(minBuf, frameSamples * 2 * 4)
        val format = AudioFormat.Builder()
            .setEncoding(AudioFormat.ENCODING_PCM_16BIT)
            .setSampleRate(sampleRate)
            .setChannelMask(AudioFormat.CHANNEL_IN_MONO)
            .build()
        val record: AudioRecord = runCatching {
            AudioRecord.Builder()
                .setAudioSource(source)
                .setAudioFormat(format)
                .setBufferSizeInBytes(targetBytes)
                .build()
        }.getOrElse {
            runCatching {
                AudioRecord(
                    source,
                    sampleRate,
                    AudioFormat.CHANNEL_IN_MONO,
                    AudioFormat.ENCODING_PCM_16BIT,
                    targetBytes
                )
            }.getOrNull()
        } ?: return null

        if (record.state != AudioRecord.STATE_INITIALIZED) {
            runCatching { record.release() }
            return null
        }

        val sessionId = record.audioSessionId
        val aec = runCatching {
            if (AcousticEchoCanceler.isAvailable()) {
                AcousticEchoCanceler.create(sessionId)?.apply { enabled = true }
            } else null
        }.getOrNull()
        val ns = runCatching {
            if (NoiseSuppressor.isAvailable()) {
                NoiseSuppressor.create(sessionId)?.apply { enabled = true }
            } else null
        }.getOrNull()

        return runCatching {
            record.startRecording()
            if (record.recordingState != AudioRecord.RECORDSTATE_RECORDING) {
                aec?.release()
                ns?.release()
                record.release()
                null
            } else {
                OpenedRecorder(record, aec, ns, source)
            }
        }.getOrNull()
    }

    private fun runCaptureLoop() {
        val useNativeOpus = runCatching { NativeCore.coreMicHasNativeOpus() }.getOrDefault(false)
        val frameSamples = if (useNativeOpus) 480 else 960
        var opened = openAudioRecord(MediaRecorder.AudioSource.VOICE_COMMUNICATION, frameSamples)
            ?: openAudioRecord(MediaRecorder.AudioSource.MIC, frameSamples)
            ?: return

        aecActive = opened.aec?.enabled == true
        var codec: MediaCodec? = null
        if (!useNativeOpus) {
            codec = runCatching {
                MediaCodec.createEncoderByType(MediaFormat.MIMETYPE_AUDIO_OPUS).apply {
                    val fmt = MediaFormat.createAudioFormat(MediaFormat.MIMETYPE_AUDIO_OPUS, 48_000, 1)
                    fmt.setInteger(MediaFormat.KEY_BIT_RATE, 24_000)
                    fmt.setInteger(MediaFormat.KEY_MAX_INPUT_SIZE, frameSamples * 2 * 2)
                    configure(fmt, null, null, MediaCodec.CONFIGURE_FLAG_ENCODE)
                    start()
                }
            }.getOrNull()
            if (codec == null) {
                opened.close()
                return
            }
        }

        val pcm = ShortArray(frameSamples)
        var zeroStartupFrames = 0
        var checkedSilentSource = opened.source != MediaRecorder.AudioSource.VOICE_COMMUNICATION
        var captureTsUs = 0L
        val info = MediaCodec.BufferInfo()
        val opusScratch = ByteArray(512)

        try {
            while (running.get()) {
                var offset = 0
                while (offset < frameSamples && running.get()) {
                    val n = opened.record.read(pcm, offset, frameSamples - offset, AudioRecord.READ_BLOCKING)
                    if (n <= 0) {
                        offset = -1
                        break
                    }
                    offset += n
                }
                if (offset != frameSamples || !running.get()) break

                // Automatic fallback if VOICE_COMMUNICATION yields 20 consecutive all-zero frames.
                if (!checkedSilentSource) {
                    val allZero = pcm.all { it == 0.toShort() }
                    if (!allZero) {
                        checkedSilentSource = true
                    } else {
                        zeroStartupFrames++
                        if (zeroStartupFrames >= 20) {
                            checkedSilentSource = true
                            opened.close()
                            opened = openAudioRecord(MediaRecorder.AudioSource.MIC, frameSamples) ?: break
                            aecActive = opened.aec?.enabled == true
                            continue
                        }
                    }
                }

                if (useNativeOpus) {
                    val rc = NativeCore.coreMicPushPcm(pcm, frameSamples)
                    if (rc < 0) break
                } else if (codec != null) {
                    val inIdx = codec.dequeueInputBuffer(5_000L)
                    if (inIdx >= 0) {
                        val inBuf = codec.getInputBuffer(inIdx)
                        if (inBuf != null) {
                            inBuf.clear()
                            for (i in 0 until frameSamples) {
                                val s = pcm[i].toInt()
                                inBuf.put((s and 0xFF).toByte())
                                inBuf.put(((s ushr 8) and 0xFF).toByte())
                            }
                            codec.queueInputBuffer(inIdx, 0, frameSamples * 2, captureTsUs, 0)
                            captureTsUs += 20_000L
                        }
                    }
                    while (running.get()) {
                        val outIdx = codec.dequeueOutputBuffer(info, 0L)
                        if (outIdx < 0) break
                        val isConfig = (info.flags and MediaCodec.BUFFER_FLAG_CODEC_CONFIG) != 0
                        if (!isConfig && info.size in 1..512) {
                            val outBuf = codec.getOutputBuffer(outIdx)
                            if (outBuf != null) {
                                outBuf.position(info.offset)
                                outBuf.get(opusScratch, 0, info.size)
                                val toc = opusScratch[0].toInt() and 0xFF
                                val cfg = toc ushr 3
                                val is10ms = cfg == 0 || cfg == 4 || cfg == 8 || cfg == 12 ||
                                    cfg == 14 || cfg == 18 || cfg == 22 || cfg == 26 || cfg == 30
                                val flags = (if (info.size == 1) 1 else 2) or (if (is10ms) 4 else 0)
                                val rc = NativeCore.coreMicSendOpus(
                                    opusScratch,
                                    info.size,
                                    flags,
                                    (info.presentationTimeUs and 0xFFFF_FFFFL).toInt()
                                )
                                if (rc < 0) {
                                    codec.releaseOutputBuffer(outIdx, false)
                                    return
                                }
                            }
                        }
                        codec.releaseOutputBuffer(outIdx, false)
                    }
                }
            }
        } finally {
            runCatching { codec?.stop() }
            runCatching { codec?.release() }
            opened.close()
        }
    }
}

@Composable
internal fun rememberCoreMicStreamer(
    enabledInSession: Boolean,
    onMessage: (String) -> Unit
): Pair<CoreMicStreamer, () -> Unit> {
    val context = LocalContext.current
    val lifecycleOwner = LocalLifecycleOwner.current
    val streamer = remember { CoreMicStreamer(context.applicationContext) }
    val message by rememberUpdatedState(onMessage)

    val permissionLauncher = rememberLauncherForActivityResult(
        ActivityResultContracts.RequestPermission()
    ) { granted ->
        if (granted) {
            if (streamer.start(message)) {
                message("手机麦克风已开启（低延迟回传）")
            }
        } else {
            message("未授予麦克风权限")
        }
    }

    DisposableEffect(lifecycleOwner, streamer) {
        val observer = LifecycleEventObserver { _, event ->
            if (event == Lifecycle.Event.ON_STOP || event == Lifecycle.Event.ON_DESTROY) {
                streamer.stop()
            }
        }
        lifecycleOwner.lifecycle.addObserver(observer)
        onDispose {
            lifecycleOwner.lifecycle.removeObserver(observer)
            streamer.stop()
        }
    }

    DisposableEffect(enabledInSession) {
        if (!enabledInSession) {
            streamer.stop()
        }
        onDispose {}
    }

    val toggle = toggle@{
        if (streamer.active) {
            streamer.stop()
            message("手机麦克风已静音")
            return@toggle
        }
        if (!enabledInSession) {
            message("当前连接尚未就绪")
            return@toggle
        }
        if (ContextCompat.checkSelfPermission(context, Manifest.permission.RECORD_AUDIO) !=
            PackageManager.PERMISSION_GRANTED
        ) {
            permissionLauncher.launch(Manifest.permission.RECORD_AUDIO)
            return@toggle
        }
        if (streamer.start(message)) {
            message("手机麦克风已开启（低延迟回传）")
        }
    }

    return streamer to toggle
}
