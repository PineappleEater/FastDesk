package com.fastdesk.mobile

import android.Manifest
import android.content.Intent
import android.content.pm.PackageManager
import android.os.Build
import android.os.Bundle
import android.speech.RecognitionListener
import android.speech.RecognizerIntent
import android.speech.SpeechRecognizer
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

internal class StreamVoiceCapture {
    var active by mutableStateOf(false)
    private var recognizer: SpeechRecognizer? = null

    fun attach(recognizer: SpeechRecognizer) {
        cancel()
        this.recognizer = recognizer
        active = true
    }

    fun release() {
        if (!active) return
        recognizer?.stopListening()
    }

    fun cancel() {
        recognizer?.destroy()
        recognizer = null
        active = false
    }
}

@Composable
internal fun rememberStreamVoiceCapture(
    onResult: (String) -> Unit,
    onMessage: (String) -> Unit
): Pair<StreamVoiceCapture, () -> Unit> {
    val context = LocalContext.current
    val capture = remember { StreamVoiceCapture() }
    val result by rememberUpdatedState(onResult)
    val message by rememberUpdatedState(onMessage)
    val permission = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { granted ->
        message(if (granted) "按住语音按钮开始说话" else "未授予麦克风权限")
    }
    DisposableEffect(capture) { onDispose { capture.cancel() } }
    return capture to start@{
        if (capture.active) return@start
        if (ContextCompat.checkSelfPermission(context, Manifest.permission.RECORD_AUDIO) != PackageManager.PERMISSION_GRANTED) {
            permission.launch(Manifest.permission.RECORD_AUDIO)
            return@start
        }
        val recognizer = runCatching {
            if (Build.VERSION.SDK_INT >= 31 && SpeechRecognizer.isOnDeviceRecognitionAvailable(context)) {
                SpeechRecognizer.createOnDeviceSpeechRecognizer(context)
            } else if (SpeechRecognizer.isRecognitionAvailable(context)) {
                SpeechRecognizer.createSpeechRecognizer(context)
            } else null
        }.getOrNull()
        if (recognizer == null) {
            message("语音不可用，可在 AI 窗口输入指令")
            return@start
        }
        val listener = object : RecognitionListener {
            override fun onReadyForSpeech(params: Bundle?) = Unit
            override fun onBeginningOfSpeech() = Unit
            override fun onRmsChanged(value: Float) = Unit
            override fun onBufferReceived(buffer: ByteArray?) = Unit
            override fun onEndOfSpeech() = Unit
            override fun onPartialResults(partialResults: Bundle?) = Unit
            override fun onEvent(eventType: Int, params: Bundle?) = Unit
            override fun onError(error: Int) {
                if (!capture.active) return
                capture.cancel()
                message("未能识别语音")
            }
            override fun onResults(results: Bundle?) {
                if (!capture.active) return
                capture.cancel()
                val text = results?.getStringArrayList(SpeechRecognizer.RESULTS_RECOGNITION)?.firstOrNull()
                if (!text.isNullOrBlank()) result(text) else message("未能识别语音")
            }
        }
        capture.attach(recognizer)
        recognizer.setRecognitionListener(listener)
        val intent = Intent(RecognizerIntent.ACTION_RECOGNIZE_SPEECH)
            .putExtra(RecognizerIntent.EXTRA_LANGUAGE_MODEL, RecognizerIntent.LANGUAGE_MODEL_FREE_FORM)
        runCatching { recognizer.startListening(intent) }.onFailure {
            capture.cancel()
            message("语音输入暂不可用")
        }
    }
}
