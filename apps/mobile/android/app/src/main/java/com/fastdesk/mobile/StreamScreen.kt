package com.fastdesk.mobile

import android.Manifest
import android.app.Activity
import android.content.Context
import android.content.ContextWrapper
import android.content.pm.ActivityInfo
import android.content.pm.PackageManager
import android.graphics.SurfaceTexture
import android.os.Build
import android.view.HapticFeedbackConstants
import android.view.InputDevice
import android.view.KeyCharacterMap
import android.view.KeyEvent as AndroidKeyEvent
import android.view.MotionEvent
import android.view.Surface
import android.view.TextureView
import androidx.activity.compose.BackHandler
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.core.content.ContextCompat
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.Size
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.Crossfade
import androidx.compose.animation.core.Spring
import androidx.compose.animation.core.animateDpAsState
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.spring
import androidx.compose.animation.core.tween
import androidx.compose.animation.expandHorizontally
import androidx.compose.animation.expandVertically
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.scaleIn
import androidx.compose.animation.scaleOut
import androidx.compose.animation.shrinkHorizontally
import androidx.compose.animation.shrinkVertically
import androidx.compose.animation.slideInVertically
import androidx.compose.animation.slideOutVertically
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.focusable
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.detectDragGestures
import androidx.compose.foundation.gestures.detectVerticalDragGestures
import androidx.compose.foundation.verticalScroll
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.outlined.KeyboardArrowLeft
import androidx.compose.material.icons.automirrored.outlined.KeyboardArrowRight
import androidx.compose.material.icons.automirrored.outlined.RotateRight
import androidx.compose.material.icons.outlined.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.AbsoluteAlignment
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.zIndex
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.key.onPreviewKeyEvent
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.LayoutCoordinates
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalSoftwareKeyboardController
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.platform.LocalWindowInfo
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.TextFieldValue
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.viewinterop.AndroidView
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleEventObserver
import androidx.lifecycle.compose.LocalLifecycleOwner
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.cancelAndJoin
import kotlinx.coroutines.delay
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import kotlinx.serialization.builtins.ListSerializer
import kotlinx.serialization.decodeFromString
import java.util.concurrent.Executors
import java.util.concurrent.TimeUnit
import kotlin.math.abs
import kotlin.math.hypot
import kotlin.math.round
import kotlin.math.roundToInt


internal const val BUTTON_ACTION_PRESS = 0x07
internal const val BUTTON_ACTION_RELEASE = 0x08
internal const val BUTTON_LEFT = 0x01
private const val BUTTON_MIDDLE = 0x02
internal const val BUTTON_RIGHT = 0x03

internal const val MOD_SHIFT = 0x01
internal const val MOD_CTRL = 0x02
internal const val MOD_ALT = 0x04
internal const val MOD_META = 0x08
internal const val MOD_EXTENDED = 0x10

internal const val VK_LSHIFT = 0xA0
internal const val VK_LCONTROL = 0xA2
internal const val VK_LMENU = 0xA4
internal const val VK_LWIN = 0x5B

/** What to keep in view while typing. */
private class TypingAnchor {
    /** The text caret, not the place of the last tap. */
    var caret = false
    var moved = false
}

/**
 * Serializes translated input events into Rust's live FastDesk Core / Moonlight input channel
 * so touches, trackpad deltas, and keyboard chords arrive in strict FIFO order.
 * Slow HTTP Unicode text requests run on a separate serial executor so they never stall
 * pointer/key events, while Enter/Backspace wait behind any in-flight Unicode text.
 */
class MoonlightInputDispatcher {
    private val executor = Executors.newSingleThreadExecutor { r ->
        Thread(r, "fastdesk-input").apply { isDaemon = true }
    }
    private val textExecutor = Executors.newSingleThreadExecutor { r ->
        Thread(r, "fastdesk-text-input").apply { isDaemon = true }
    }

    private val textStateLock = Any()
    private var activeTextGen = 0L
    private var pendingTextCount = 0

    @Volatile private var generation = 0L
    @Volatile var enabled = false
        private set

    fun invalidate() {
        leftHeld = false
        enabled = false
        val nextGen = generation + 1L
        generation = nextGen
        synchronized(textStateLock) {
            activeTextGen = nextGen
            pendingTextCount = 0
        }
    }

    fun enable() {
        enabled = true
    }

    private fun enqueueForGeneration(expected: Long, block: () -> Unit) {
        runCatching {
            executor.execute {
                if (enabled && expected == generation) block()
            }
        }
    }

    fun enqueue(block: () -> Unit) {
        if (!enabled) return
        enqueueForGeneration(generation, block)
    }

    var leftHeld = false
        private set
    /** When the mouse was last moved from here, and whether to a place instead of by a distance. */
    var movedAt = 0L
        private set
    var movedToPlace = false
        private set

    fun sendEvents(events: List<MoonlightInputEventDto>) {
        if (events.isEmpty() || !enabled) return
        for (event in events) {
            when (event.kind) {
                "mouse_button" -> if (event.button == 1) leftHeld = event.action == 7
                "mouse_move_abs", "mouse_move_rel" -> {
                    movedAt = android.os.SystemClock.uptimeMillis()
                    movedToPlace = event.kind == "mouse_move_abs"
                }
            }
        }
        val batch = events.toList()
        enqueue {
            val payload = NativeCore.json.encodeToString(
                ListSerializer(MoonlightInputEventDto.serializer()), batch
            )
            NativeCore.streamSendInputJson(payload)
        }
    }

    /**
     * Enqueues key/button release events so they still drain on `fastdesk-input` even if
     * [invalidate] is called immediately afterwards on the UI thread before stream teardown.
     */
    fun sendReleaseEvents(events: List<MoonlightInputEventDto>) {
        if (events.any { it.kind == "mouse_button" && it.button == 1 && it.action == 8 }) leftHeld = false
        if (events.isEmpty() || !enabled) return
        val payload = NativeCore.json.encodeToString(
            ListSerializer(MoonlightInputEventDto.serializer()),
            events
        )
        runCatching {
            executor.execute {
                NativeCore.streamSendInputJson(payload)
            }
        }
    }

    fun enqueueText(block: () -> Unit) {
        if (!enabled) return
        val expected = generation
        synchronized(textStateLock) {
            if (activeTextGen != expected) {
                activeTextGen = expected
                pendingTextCount = 0
            }
            pendingTextCount++
        }
        val submitted = runCatching {
            textExecutor.execute {
                try {
                    if (enabled && expected == generation) {
                        block()
                    }
                } finally {
                    synchronized(textStateLock) {
                        if (activeTextGen == expected && pendingTextCount > 0) {
                            pendingTextCount--
                        }
                    }
                }
            }
        }.isSuccess
        if (!submitted) {
            synchronized(textStateLock) {
                if (activeTextGen == expected && pendingTextCount > 0) {
                    pendingTextCount--
                }
            }
        }
    }

    fun sendTextOrderedEvents(events: List<MoonlightInputEventDto>) {
        if (events.isEmpty() || !enabled) return
        val expected = generation
        val deferBehindText = synchronized(textStateLock) {
            if (activeTextGen == expected && pendingTextCount > 0) {
                pendingTextCount++
                true
            } else {
                false
            }
        }
        if (!deferBehindText) {
            sendEvents(events)
            return
        }
        val payload = NativeCore.json.encodeToString(
            ListSerializer(MoonlightInputEventDto.serializer()),
            events
        )
        val submitted = runCatching {
            textExecutor.execute {
                try {
                    if (enabled && expected == generation) {
                        enqueueForGeneration(expected) {
                            NativeCore.streamSendInputJson(payload)
                        }
                    }
                } finally {
                    synchronized(textStateLock) {
                        if (activeTextGen == expected && pendingTextCount > 0) {
                            pendingTextCount--
                        }
                    }
                }
            }
        }.isSuccess
        if (!submitted) {
            synchronized(textStateLock) {
                if (activeTextGen == expected && pendingTextCount > 0) {
                    pendingTextCount--
                }
            }
        }
    }

    fun flush(timeoutMs: Long = 150L) {
        val barrier = runCatching { executor.submit {} }.getOrNull() ?: return
        runCatching { barrier.get(timeoutMs, TimeUnit.MILLISECONDS) }
    }

    fun flushAndClose(timeoutMs: Long = 150L) {
        invalidate()
        textExecutor.shutdownNow()
        executor.shutdown()
        runCatching { executor.awaitTermination(timeoutMs, TimeUnit.MILLISECONDS) }
        executor.shutdownNow()
    }

    fun close() {
        flushAndClose(150L)
    }
}

/** Why a text is missing on the computer. The core has already tried again for a while. */
internal fun notTyped(text: String, reason: String): String {
    val line = text.replace('\n', ' ')
    val what = if (line.length > 16) line.take(15) + "…" else line
    return when (reason) {
        "connection_lost" -> words("连接中断，“$what”没有输入到电脑", "The connection was lost. “$what” was not typed.")
        "desktop_blocked" -> words("电脑已锁屏，或正在显示管理员窗口，现在不能输入文字",
            "The computer is locked or shows an administrator window. It accepts no text now.")
        else -> words("“$what”没有输入到电脑：$reason", "“$what” was not typed: $reason")
    }
}

private val nativeStreamSessions =
    NativeStreamSessionCoordinator(NativeCore::coreStartStream, NativeCore::streamStop)

@Composable
fun StreamScreen(
    config: WorkspaceConfig,
    peer: PeerDevice,
    tunnel: TunnelConnectResp,
    trace: ConnectionTrace,
    onDarkBarsChanged: (Boolean) -> Unit = {},
    onDisconnect: () -> Unit
) = key(tunnel.session_id) {
    val context = LocalContext.current
    val density = LocalDensity.current
    val scope = rememberCoroutineScope()
    val prefs = remember { context.getSharedPreferences("fastdesk_mobile", Context.MODE_PRIVATE).also(PictureFilter::load) }
    val peerKey = peer.endpoint_id.ifBlank { peer.device_id }

    var fitWindow by remember { mutableStateOf(prefs.getBoolean("remote.fitWindow", true)) }
    var backdrop by remember { mutableStateOf(StreamBackdrop.saved(prefs)) }
    val isPhone = LocalConfiguration.current.smallestScreenWidthDp < 600
    var options by remember {
        val saved = prefs.getInt("remote.touch.layout", TouchControlMode.DIRECT_TOUCH.code)
        val (preset, migratedHighFps) = StreamPreset.fromSaved(prefs.getString("remote.quality", null))
        val base = StreamSessionOptions(
            touchMode = TouchControlMode.entries.firstOrNull { it.code == saved } ?: TouchControlMode.DIRECT_TOUCH,
            displayMode = if (fitWindow) DisplayModeOption.SUPER_SCREEN else DisplayModeOption.PHYSICAL,
            privacyScreen = fitWindow
        )
        val initial = when {
            migratedHighFps -> {
                prefs.edit()
                    .putString("remote.quality", StreamPreset.CUSTOM.name)
                    .putInt("remote.fps", 120)
                    .putInt("remote.bitrateKbps", 0)
                    .putBoolean("remote.chroma444", false)
                    .putInt("remote.resolutionWidth", 2560)
                    .putInt("remote.resolutionHeight", 1440)
                    .apply()
                base.copy(preset = StreamPreset.CUSTOM, width = 2560, height = 1440, fps = 120, bitrateKbps = 0, chroma444 = false, dpiPercent = if (isPhone) 200 else 150)
            }
            preset == StreamPreset.CUSTOM -> {
                val savedFps = prefs.getInt("remote.fps", 60)
                val savedBr = prefs.getInt("remote.bitrateKbps", 0)
                val savedW = prefs.getInt("remote.resolutionWidth", 2560)
                val savedH = prefs.getInt("remote.resolutionHeight", 1600)
                val w = if (savedW >= 640) savedW else 2560
                val h = if (savedH >= 480) savedH else 1600
                base.copy(
                    preset = StreamPreset.CUSTOM,
                    width = w,
                    height = h,
                    fps = if (savedFps in StreamQualityChoices.fpsOptions) savedFps else 60,
                    bitrateKbps = if (savedBr in StreamQualityChoices.bitrateOptions) savedBr else 0,
                    chroma444 = prefs.getBoolean("remote.chroma444", false),
                    dpiPercent = if (w > 1920 && isPhone) 200 else 150
                )
            }
            else -> base.withPreset(preset, phone = isPhone)
        }
        mutableStateOf(initial)
    }
    val capsAsEsc = remember { prefs.getBoolean(KeyMapping.CAPS_LOCK, false) }
    val swapMeta = remember { prefs.getBoolean(KeyMapping.META, true) }
    var zoom by remember { mutableFloatStateOf(1f) }
    var panX by remember { mutableFloatStateOf(0f) }
    var panY by remember { mutableFloatStateOf(0f) }
    val glide = remember { PictureGlide() }
    // Where the mouse of the computer is, as a fraction of the desktop.
    var cursor by remember { mutableStateOf(Offset(.5f, .5f)) }
    LaunchedEffect(glide) { glide.run() }
    var systemKeyboardActive by remember { mutableStateOf(false) }
    var imeWasVisibleDuringSession by remember { mutableStateOf(false) }
    var kbdFieldValue by remember { mutableStateOf(TextFieldValue(" ", TextRange(1))) }
    val kbdFocusRequester = remember { FocusRequester() }
    val canvasFocusRequester = remember { FocusRequester() }
    val softwareKeyboard = LocalSoftwareKeyboardController.current

    val sticky = remember { mutableStateMapOf<StickyKey, StickyState>() }
    val stickyLastTapMs = remember { HashMap<StickyKey, Long>() }

    var panel by remember { mutableStateOf<StreamPanel?>(null) }
    var dockFolded by remember { mutableStateOf(prefs.getBoolean("remote.dock.folded", false)) }
    var dockOrbXFraction by remember { mutableFloatStateOf(prefs.getFloat("remote.dock.orb.v2.x", -1f).let { if (it >= 0f) it.coerceIn(0f, 1f) else -1f }) }
    var dockOrbYFraction by remember { mutableFloatStateOf(prefs.getFloat("remote.dock.orb.v2.y", -1f).let { if (it >= 0f) it.coerceIn(0f, 1f) else -1f }) }
    var dockOrbDragX by remember { mutableFloatStateOf(0f) }
    var dockOrbDragY by remember { mutableFloatStateOf(0f) }
    var dockOrbDragging by remember { mutableStateOf(false) }
    var leftKeyTouch by remember { mutableStateOf<Offset?>(null) }
    var rightKeyTouch by remember { mutableStateOf<Offset?>(null) }
    var rightScrollTouch by remember { mutableStateOf<Offset?>(null) }
    var tutorialCompleted by remember { mutableStateOf(prefs.getBoolean(RemoteTutorialPrefs.KEY_COMPLETED, false)) }
    var showTutorial by remember { mutableStateOf(false) }
    var tutorialLeftClickToken by remember { mutableIntStateOf(0) }
    var tutorialRightClickToken by remember { mutableIntStateOf(0) }
    var tutorialScrollToken by remember { mutableIntStateOf(0) }
    var tutorialMoveToken by remember { mutableIntStateOf(0) }
    var tutorialDragToken by remember { mutableIntStateOf(0) }
    var tutorialFilterToken by remember { mutableIntStateOf(0) }
    var tutorialScrollToFilterToken by remember { mutableIntStateOf(0) }
    var tutorialBannerClearanceDp by remember { mutableFloatStateOf(0f) }
    var tutorialKeyboardToken by remember { mutableIntStateOf(0) }
    var tutorialThreeFingerToken by remember { mutableIntStateOf(0) }
    var tutorialLeftHeld by remember { mutableStateOf(false) }
    var rootCoords by remember { mutableStateOf<LayoutCoordinates?>(null) }
    val tutorialFrames = remember { mutableStateMapOf<String, Rect>() }
    fun recordAnchor(key: String, coords: LayoutCoordinates) {
        val root = rootCoords ?: return
        if (!root.isAttached || !coords.isAttached) return
        val box = root.localBoundingBoxOf(coords, clipBounds = false)
        val d = density.density.coerceAtLeast(0.1f)
        if (box.width > 1f && box.height > 1f) {
            tutorialFrames[key] = Rect(box.left / d, box.top / d, box.right / d, box.bottom / d)
        }
    }
    var showGestureHelp by remember { mutableStateOf(false) }
    var pendingPower by remember { mutableStateOf<PowerAction?>(null) }
    var accessoryHeightPx by remember { mutableIntStateOf(0) }
    var reconnecting by remember { mutableStateOf(false) }
    var reconnectCancelled by remember { mutableStateOf(false) }
    var overview by remember { mutableStateOf<OverviewStage?>(null) }
    var displaySnapshot by remember { mutableStateOf<CoreDisplaysSnapshotResp?>(null) }
    var primaryTexture by remember { mutableStateOf<TextureView?>(null) }
    var switchingDisplay by remember { mutableStateOf(false) }
    var showFiles by remember { mutableStateOf(false) }
    var showClipboard by remember { mutableStateOf(false) }
    var showTerminal by remember { mutableStateOf(false) }
    var showUnlock by remember { mutableStateOf(false) }
    var unlocking by remember { mutableStateOf(false) }
    var unlockError by remember { mutableStateOf<String?>(null) }
    // Asked once per visit. After that the button on the lock screen does it.
    var askedPassword by remember { mutableStateOf(false) }
    var sawDesktop by remember { mutableStateOf(false) }
    // Someone locked the computer during this session, so a reconnect must not unlock it.
    var lockedMeanwhile by remember { mutableStateOf(false) }
    val showInputModal = overview != null || showTerminal || showFiles || showClipboard ||
        showUnlock || showGestureHelp || pendingPower != null
    val windowFocused = LocalWindowInfo.current.isWindowFocused
    /** Where to offer Copy after a selection, from the top left of the picture in pixels. */
    var copyAt by remember { mutableStateOf<Offset?>(null) }
    val selection = remember { SelectionGuess() }
    val lastFinger = remember { floatArrayOf(0f, 0f) }
    var stripInUse by remember { mutableStateOf(false) }
    val fingers = remember { intArrayOf(0) }
    val clipboard = remember { context.getSystemService(android.content.ClipboardManager::class.java) }
    /** The clipboard as this device last exchanged it with the computer. */
    var sharedClip by remember { mutableLongStateOf(-1L) }
    var toastMsg by remember { mutableStateOf<String?>(null) }
    var toastWarning by remember { mutableStateOf(false) }
    fun localizeMicMessage(raw: String): String = when {
        raw.contains("电脑端版本较旧") -> words(
            "电脑端版本较旧，请先更新电脑端 FastDesk 后再使用麦克风",
            "The computer’s FastDesk is out of date. Update it to use the microphone."
        )
        raw.contains("电脑端未响应麦克风切换") -> words(
            "电脑端未响应麦克风切换",
            "The computer did not respond to the microphone switch."
        )
        else -> raw
    }
    fun showToast(msg: String, warning: Boolean? = null) {
        val isWarn = warning ?: (
            msg.contains("版本较旧") || msg.contains("out of date")
                || msg.contains("未就绪") || msg.contains("not ready")
                || msg.contains("未检测到") || msg.contains("未响应")
                || msg.contains("没有") || msg.contains("Could not")
                || msg.contains("did not") || msg.contains("允许 FastDesk")
                || msg.contains("Allow FastDesk")
            )
        toastWarning = isWarn
        toastMsg = msg
    }
    var streamStatus by remember { mutableStateOf<StreamStatusResp?>(null) }
    var usingCompatibleVideo by remember { mutableStateOf(false) }
    var compatibleFps by remember { mutableIntStateOf(60) }
    var pictureReady by remember { mutableStateOf(false) }
    var streamGeneration by remember { mutableLongStateOf(0L) }
    var retryToken by remember { mutableIntStateOf(0) }

    var rootSizePx by remember { mutableStateOf(IntSize.Zero) }

    var touchOverlayView by remember { mutableStateOf<android.view.View?>(null) }
    var resetTouchOverlayState by remember { mutableStateOf<(() -> Unit)?>(null) }
    val interceptedHardwareKeys = remember { HashMap<Int, Pair<Int, Int>>() }

    val lifecycleOwner = LocalLifecycleOwner.current
    val inputDispatcher = remember { MoonlightInputDispatcher() }
    val nativeSession = remember { nativeStreamSessions.Session() }
    val audioPlayer = remember {
        StreamAudioPlayer(
            initiallyMuted = options.localAudioMuted,
            initiallyBackgrounded = !lifecycleOwner.lifecycle.currentState.isAtLeast(Lifecycle.State.RESUMED)
        )
    }
    LaunchedEffect(audioPlayer, options.localAudioMuted) {
        audioPlayer.setMuted(options.localAudioMuted)
    }
    var micActive by remember { mutableStateOf(false) }
    var micBusy by remember { mutableStateOf(false) }
    var micResumeOnResume by remember { mutableStateOf(false) }
    var micDevice by remember { mutableStateOf("") }
    var micLevel by remember { mutableFloatStateOf(0f) }
    var micLandscapeYFraction by remember {
        mutableFloatStateOf(prefs.getFloat("remote.mic.landscape_v2_y", 0.04f).coerceIn(0f, 1f))
    }
    var micDragDeltaPx by remember { mutableFloatStateOf(0f) }
    val micCapture = remember {
        StreamMicCapture { lvl -> scope.launch { micLevel = lvl } }
    }
    fun turnOffMicrophone(notifyHost: Boolean, clearResume: Boolean = true) {
        if (clearResume) micResumeOnResume = false
        micCapture.stop()
        audioPlayer.setVoiceMode(false)
        micActive = false
        micDevice = ""
        micLevel = 0f
        if (!notifyHost) return
        micBusy = true
        scope.launch {
            withContext(Dispatchers.IO) { runCatching { NativeCore.coreSetMicrophone(false) } }
            micBusy = false
        }
    }
    fun enableMicrophoneAfterPermission(resuming: Boolean = false) {
        if (micBusy || micActive) return
        micBusy = true
        scope.launch {
            val res = withContext(Dispatchers.IO) {
                runCatching {
                    NativeCore.json.decodeFromString(CoreMicResp.serializer(), NativeCore.coreSetMicrophone(true))
                }.getOrNull()
            }
            micBusy = false
            if (res?.ok == true && res.active) {
                micActive = true
                micResumeOnResume = true
                micDevice = res.device_name
                audioPlayer.setVoiceMode(true)
                micCapture.start()
                showToast(
                    if (resuming) words("已恢复电脑麦克风", "Computer microphone resumed")
                    else if (res.device_name.isBlank()) words("已接管电脑麦克风", "Computer microphone active")
                    else words("已接管电脑麦克风（${res.device_name}）", "Using ${res.device_name}"),
                    warning = false
                )
            } else {
                micResumeOnResume = false
                if (!resuming) {
                    val raw = res?.message?.ifBlank { null }
                        ?: res?.error?.ifBlank { null }
                        ?: words("电脑端未就绪，无法接管麦克风", "Computer virtual microphone is not ready")
                    showToast(localizeMicMessage(raw), warning = true)
                }
            }
        }
    }
    fun tryResumeMicrophone() {
        if (!micResumeOnResume || micActive || micBusy) return
        if (!pictureReady || streamStatus?.isCoreEngine() != true) return
        if (!lifecycleOwner.lifecycle.currentState.isAtLeast(Lifecycle.State.RESUMED)) return
        val granted = ContextCompat.checkSelfPermission(context, Manifest.permission.RECORD_AUDIO) ==
            PackageManager.PERMISSION_GRANTED
        if (granted) enableMicrophoneAfterPermission(resuming = true)
    }
    LaunchedEffect(pictureReady, micResumeOnResume) {
        tryResumeMicrophone()
    }
    val micPermissionLauncher = rememberLauncherForActivityResult(
        ActivityResultContracts.RequestPermission()
    ) { granted ->
        if (granted) {
            enableMicrophoneAfterPermission()
        } else {
            showToast(words("请在系统设置中允许 FastDesk 使用麦克风", "Allow FastDesk to use the microphone in Settings"), warning = true)
        }
    }
    fun toggleMicrophone() {
        if (micBusy) return
        if (micActive) {
            turnOffMicrophone(notifyHost = true)
            return
        }
        val granted = ContextCompat.checkSelfPermission(context, Manifest.permission.RECORD_AUDIO) ==
            PackageManager.PERMISSION_GRANTED
        if (granted) {
            enableMicrophoneAfterPermission()
        } else {
            micPermissionLauncher.launch(Manifest.permission.RECORD_AUDIO)
        }
    }
    val videoDecoder = remember {
        MediaCodecVideoDecoder { NativeCore.streamRequestIdr() }
    }
    LaunchedEffect(options.fps) {
        videoDecoder.updateTargetFps(options.fps)
    }
    val momentum = remember(inputDispatcher) {
        ScrollMomentum(context) { v, h ->
            if (inputDispatcher.enabled) inputDispatcher.sendEvents(listOf(
                MoonlightInputEventDto(kind = "high_res_scroll", delta_v = v, delta_h = h)
            ))
        }.also { it.speed = ScrollSpeed.get(prefs, options.touchMode) }
    }
    DisposableEffect(momentum) { onDispose { momentum.stop() } }
    val touchHandle = remember {
        NativeCore.touchCreate(
            options.touchMode.code,
            1080f,
            1920f,
            options.width,
            options.height,
            density.density,
            android.view.ViewConfiguration.getLongPressTimeout(),
            momentum.metrics.scaledTouchSlop,
            momentum.metrics.scaledEdgeSlop,
            android.view.ViewConfiguration.getDoubleTapTimeout(),
            momentum.metrics.scaledDoubleTapSlop,
            momentum.wheelPerPixel
        )
    }

    fun activeStickyMask(): Int = StickyKey.entries.sumOf { if (sticky[it] ?: StickyState.OFF != StickyState.OFF) it.flag else 0 }

    fun lockedStickyMask(): Int = StickyKey.entries.sumOf { if (sticky[it] == StickyState.LOCKED) it.flag else 0 }

    fun consumeOneShotStickyModifiers() {
        StickyKey.entries.forEach { if (sticky[it] == StickyState.ONE_SHOT) sticky.remove(it) }
    }

    fun releaseAllStickyModifiers() {
        inputDispatcher.sendReleaseEvents(StickyKey.entries.reversed().filter { sticky[it] == StickyState.LOCKED }.map {
            MoonlightInputEventDto(kind = "keyboard", vk = it.vk.toShort(), down = false, modifiers = 0)
        })
        sticky.clear()
    }

    fun releaseHardwareKeys(stoppingStream: Boolean = false) {
        if (interceptedHardwareKeys.isEmpty()) return
        val releases = interceptedHardwareKeys.values.map { (vk, ext) ->
            MoonlightInputEventDto(kind = "keyboard", vk = vk.toShort(), down = false, modifiers = ext)
        }
        interceptedHardwareKeys.clear()
        if (stoppingStream) {
            inputDispatcher.sendReleaseEvents(releases)
        } else {
            // Enter and Backspace may still have a pending key-down behind Unicode input.
            val (textOrdered, immediate) = releases.partition { event ->
                event.vk.toInt() == 0x0D || event.vk.toInt() == 0x08
            }
            inputDispatcher.sendReleaseEvents(immediate)
            inputDispatcher.sendTextOrderedEvents(textOrdered)
        }
    }

    fun releaseKeyboard(stoppingStream: Boolean = false) {
        releaseAllStickyModifiers()
        releaseHardwareKeys(stoppingStream)
    }

    var surfaceSize by remember { mutableStateOf(1080f to 1920f) }

    // The mouse keys and the strip in use, with the bits of [NativeCore.touchState].
    var padLight by remember { mutableIntStateOf(0) }
    var dragEngaged by remember { mutableStateOf(false) }
    var stripY by remember { mutableFloatStateOf(-1f) }

    fun syncTouchState(): Int {
        val code = NativeCore.touchState(touchHandle)
        val nextLight = code and 7
        if (nextLight != padLight) padLight = nextLight
        val nextDragging = (code and 8) != 0
        if (nextDragging && !dragEngaged && options.touchMode != TouchControlMode.DIRECT_TOUCH) {
            touchOverlayView?.performHapticFeedback(HapticFeedbackConstants.LONG_PRESS)
        }
        dragEngaged = nextDragging
        return code
    }

    fun offerCopyAfter(events: List<MoonlightInputEventDto>) {
        if (!selection.ended(events, android.os.SystemClock.uptimeMillis())) return
        val (width, height) = surfaceSize
        // A pad does not show where the pointer is, so the button stays near the picture's lower edge.
        val onPicture = options.touchMode != TouchControlMode.FULL_TRACKPAD && lastFinger[0] < width && lastFinger[1] < height
        copyAt = if (onPicture) Offset(lastFinger[0], lastFinger[1]) else Offset(width / 2, height)
    }

    /** A screen reader has no finger to rest on a mouse key. */
    fun clickKey(button: Int) {
        momentum.stop()
        copyAt = null
        fun send(action: Int) = inputDispatcher.sendEvents(listOf(MoonlightInputEventDto(kind = "mouse_button", action = action, button = button)))
        send(BUTTON_ACTION_PRESS)
        scope.launch {
            // Some programs look at the button only once per picture.
            delay(50)
            send(BUTTON_ACTION_RELEASE)
        }
    }

    fun applyTouch(events: List<MoonlightInputEventDto>) {
        events.lastOrNull { it.kind == "viewport_changed" }?.let {
            if (zoom != it.zoom || panX != it.pan_x || panY != it.pan_y) glide.hold()
            zoom = it.zoom
            panX = it.pan_x
            panY = it.pan_y
        }
        inputDispatcher.sendEvents(events.filter { it.kind != "viewport_changed" })
        if (showTutorial && !showTerminal) {
            for (ev in events) {
                when (ev.kind) {
                    "mouse_button" -> {
                        if (ev.button == BUTTON_LEFT) {
                            val down = ev.action == BUTTON_ACTION_PRESS
                            tutorialLeftHeld = down
                            if (down) tutorialLeftClickToken += 1
                        } else if (ev.button == BUTTON_RIGHT && ev.action == BUTTON_ACTION_PRESS) {
                            tutorialRightClickToken += 1
                        }
                    }
                    "mouse_move_rel", "mouse_move_abs" -> {
                        tutorialMoveToken += 1
                        if (tutorialLeftHeld) tutorialDragToken += 1
                    }
                    "scroll", "high_res_scroll", "hscroll" -> tutorialScrollToken += 1
                    "keyboard" -> if (ev.down && !systemKeyboardActive) tutorialThreeFingerToken += 1
                }
            }
        }
        offerCopyAfter(events)
    }

    /** Glass has no button to feel, so a finger that clicks gets a light tap back, and so do the swipes
     * that arrive as keys. A real mouse has its own click. */
    fun applyFingers(events: List<MoonlightInputEventDto>) {
        if (events.any { (it.kind == "mouse_button" && it.action == BUTTON_ACTION_PRESS && it.button in BUTTON_LEFT..BUTTON_RIGHT)
                || (it.kind == "keyboard" && it.down) }) {
            touchOverlayView?.performHapticFeedback(HapticFeedbackConstants.VIRTUAL_KEY)
        }
        syncTouchState()
        applyTouch(events)
    }

    /** What the fingers of [event] do. [dx] and [dy] lead from its origin to that of the pad. */
    fun readFingers(event: MotionEvent, dx: Float = 0f, dy: Float = 0f, brake: Boolean = false,
                    place: (Float, Float) -> PadPlace?): List<MoonlightInputEventDto> {
        val action = event.actionMasked
        val out = mutableListOf<MoonlightInputEventDto>()
        if (!brake && action == MotionEvent.ACTION_MOVE && event.pointerCount == 1 && event.historySize > 0) {
            val pid = event.getPointerId(0)
            for (h in 0 until event.historySize) {
                val sample = listOf(
                    TouchPointDto(
                        id = pid,
                        x = event.getHistoricalX(0, h) + dx,
                        y = event.getHistoricalY(0, h) + dy,
                        phase = "Moved"
                    )
                )
                val rawH = NativeCore.touchProcessJson(
                    touchHandle,
                    NativeCore.json.encodeToString(ListSerializer(TouchPointDto.serializer()), sample),
                    event.getHistoricalEventTime(h)
                )
                out.addAll(runCatching { NativeCore.json.decodeFromString<List<MoonlightInputEventDto>>(rawH) }.getOrDefault(emptyList()))
            }
        }
        val points = List(event.pointerCount) { i ->
            val changed = i == event.actionIndex
            val phase = when {
                brake -> "Cancelled"
                action == MotionEvent.ACTION_DOWN || (action == MotionEvent.ACTION_POINTER_DOWN && changed) -> "Began"
                action == MotionEvent.ACTION_UP || (action == MotionEvent.ACTION_POINTER_UP && changed) -> "Ended"
                action == MotionEvent.ACTION_CANCEL -> "Cancelled"
                else -> "Moved"
            }
            val (x, y) = event.getX(i) + dx to event.getY(i) + dy
            if (phase == "Began") place(x, y)?.let { NativeCore.touchLand(touchHandle, event.getPointerId(i), it.code) }
            TouchPointDto(id = event.getPointerId(i), x = x, y = y, phase = phase)
        }
        val raw = NativeCore.touchProcessJson(touchHandle,
            NativeCore.json.encodeToString(ListSerializer(TouchPointDto.serializer()), points), event.eventTime)
        out.addAll(runCatching { NativeCore.json.decodeFromString<List<MoonlightInputEventDto>>(raw) }.getOrDefault(emptyList()))
        return out
    }
    SideEffect {
        momentum.pan = { dx, dy ->
            applyTouch(runCatching {
                NativeCore.json.decodeFromString<List<MoonlightInputEventDto>>(NativeCore.touchCoastPictureJson(touchHandle, dx, dy))
            }.getOrDefault(emptyList()))
        }
        momentum.slide = { dx, dy ->
            applyTouch(runCatching {
                NativeCore.json.decodeFromString<List<MoonlightInputEventDto>>(NativeCore.touchSlidePictureJson(touchHandle, dx, dy))
            }.getOrDefault(emptyList()))
        }
    }

    fun releaseTouches() {
        momentum.stop()
        padLight = 0
        resetTouchOverlayState?.invoke()
        val raw = NativeCore.touchSetModeReleasingJson(touchHandle, options.touchMode.code)
        if (raw != "[]") {
            val events = runCatching {
                NativeCore.json.decodeFromString<List<MoonlightInputEventDto>>(raw)
            }.getOrDefault(emptyList())
            inputDispatcher.sendReleaseEvents(events)
        }
        selection.reset()
        copyAt = null
    }

    DisposableEffect(lifecycleOwner, audioPlayer) {
        audioPlayer.setBackgrounded(!lifecycleOwner.lifecycle.currentState.isAtLeast(Lifecycle.State.RESUMED))
        val observer = LifecycleEventObserver { _, event ->
            when (event) {
                Lifecycle.Event.ON_RESUME -> {
                    audioPlayer.setBackgrounded(false)
                    NetworkChangeNotifications.nudges.incrementAndGet()
                    tryResumeMicrophone()
                }
                Lifecycle.Event.ON_PAUSE,
                Lifecycle.Event.ON_STOP -> {
                    overview = null
                    trace.backdrop = null
                    if (micActive) {
                        micResumeOnResume = true
                        turnOffMicrophone(notifyHost = true, clearResume = false)
                    }
                    audioPlayer.setBackgrounded(true)
                    releaseTouches()
                    releaseKeyboard()
                }
                else -> Unit
            }
        }
        lifecycleOwner.lifecycle.addObserver(observer)
        onDispose {
            lifecycleOwner.lifecycle.removeObserver(observer)
        }
    }

    fun setSticky(key: StickyKey, next: StickyState) {
        val locked = sticky[key] == StickyState.LOCKED
        if (next == StickyState.OFF) sticky.remove(key) else sticky[key] = next
        if (locked == (next == StickyState.LOCKED)) return
        inputDispatcher.sendEvents(listOf(MoonlightInputEventDto(kind = "keyboard", vk = key.vk.toShort(),
            down = !locked, modifiers = lockedStickyMask())))
    }

    fun tapSticky(key: StickyKey) {
        val now = android.os.SystemClock.uptimeMillis()
        val quick = now - (stickyLastTapMs.put(key, now) ?: -1_000L) <= 450L
        setSticky(key, when (sticky[key] ?: StickyState.OFF) {
            StickyState.OFF -> StickyState.ONE_SHOT
            StickyState.ONE_SHOT -> if (quick) StickyState.LOCKED else StickyState.OFF
            StickyState.LOCKED -> StickyState.OFF
        })
    }

    DisposableEffect(touchHandle) {
        onDispose {
            NativeCore.touchDestroy(touchHandle)
        }
    }

    DisposableEffect(inputDispatcher, videoDecoder, audioPlayer, nativeSession) {
        audioPlayer.start()
        onDispose {
            nativeSession.close(
                releaseInput = {
                    releaseKeyboard(stoppingStream = true)
                    resetTouchOverlayState?.invoke()
                    resetTouchOverlayState = null
                    touchOverlayView = null
                    micCapture.stop()
                    audioPlayer.setVoiceMode(false)
                    audioPlayer.close()
                    inputDispatcher.invalidate()
                },
                cleanup = {
                    // Flush queued key-up events briefly before stopping the native stream.
                    inputDispatcher.flushAndClose(timeoutMs = 150L)
                    videoDecoder.release()
                }
            )
        }
    }

    // Keep the video, native touch overlay and external pointer in one coordinate space.
    // Let the picture extend below the gesture indicator. Keep three-button
    // navigation, portrait camera and status bar outside the touch coordinates.
    val nav = WindowInsets.navigationBars
    val navBottom = nav.getBottom(density)
    val navSpace = if (navBottom > with(density) { 32.dp.roundToPx() }) navBottom else 0
    val activity = remember(context) {
        generateSequence<Context>(context) { (it as? ContextWrapper)?.baseContext }
            .filterIsInstance<Activity>().firstOrNull()
    }
    // Before Android 11 a hidden status bar still reports its height. In a split window it stays.
    val statusBar = if (android.os.Build.VERSION.SDK_INT >= 30 || activity?.isInMultiWindowMode == true) WindowInsets.statusBars
        else WindowInsets(0)
    val cfg = LocalConfiguration.current
    val navHorizDp = with(density) { (nav.getLeft(density, LayoutDirection.Ltr) + nav.getRight(density, LayoutDirection.Ltr)).toDp().value }
    // On API 35+ edge-to-edge, Configuration screenWidthDp/screenHeightDp include system bars;
    // on API < 35 they already exclude navigation and visible status bars.
    val effWindowWDp = if (Build.VERSION.SDK_INT >= 35) cfg.screenWidthDp - navHorizDp else cfg.screenWidthDp.toFloat()
    val effWindowHDp = if (Build.VERSION.SDK_INT >= 35) {
        cfg.screenHeightDp - with(density) { (statusBar.getTop(density) + navSpace).toDp().value }
    } else {
        cfg.screenHeightDp.toFloat()
    }
    // Keep horizontal cutouts unconsumed only when DockLayout enters its side-bezel landscape mode.
    val useBezelCutouts = effWindowWDp > effWindowHDp && effWindowWDp >= 480f
    val safeCutout = if (useBezelCutouts) WindowInsets.displayCutout.only(WindowInsetsSides.Vertical) else WindowInsets.displayCutout
    val safeInsets = statusBar.only(WindowInsetsSides.Top)
        .union(safeCutout)
        .union(nav.only(WindowInsetsSides.Horizontal))
        .union(WindowInsets(bottom = navSpace))
    val landscape = rootSizePx.width > rootSizePx.height && (rootSizePx.width / density.density) >= 480f
    val separate = options.touchMode == TouchControlMode.TRACKPAD_RELATIVE
    val excludedCutout = WindowInsets.displayCutout.exclude(safeInsets)
    val housingLeft = with(density) { excludedCutout.getLeft(density, LayoutDirection.Ltr).toDp().value }
    val housingRight = with(density) { excludedCutout.getRight(density, LayoutDirection.Ltr).toDp().value }
    val rootView = LocalView.current
    val safeTopPx = safeInsets.getTop(density)
    val safeLeftPx = safeInsets.getLeft(density, LayoutDirection.Ltr)
    val (cutoutTopDp, cutoutBottomDp) = remember(rootSizePx, density.density, safeTopPx, safeLeftPx, housingLeft, housingRight, rootView) {
        if (Build.VERSION.SDK_INT >= 28 && (housingLeft > 0f || housingRight > 0f)) {
            val rects = rootView.rootWindowInsets?.displayCutout?.boundingRects.orEmpty()
            val loc = IntArray(2)
            rootView.getLocationInWindow(loc)
            val originX = loc[0] + safeLeftPx
            val originY = loc[1] + safeTopPx
            val band = rects.firstOrNull { r ->
                val relLeft = r.left - originX
                val relRight = r.right - originX
                (housingLeft > 0f && relLeft <= (housingLeft * density.density + 4f)) ||
                    (housingRight > 0f && relRight >= (rootSizePx.width - housingRight * density.density - 4f))
            }
            if (band != null) {
                ((band.top - originY).toFloat() / density.density) to ((band.bottom - originY).toFloat() / density.density)
            } else null to null
        } else null to null
    }
    val indicator = with(density) { (navBottom - navSpace).toDp().value }
    fun dockFor(
        folded: Boolean,
        typing: Boolean = false,
        showAllDisplays: Boolean = false,
        avoidTopTrailing: Boolean = false
    ) = DockLayout(
        width = rootSizePx.width / density.density,
        height = rootSizePx.height / density.density,
        landscape = landscape,
        housingLeft = housingLeft,
        bottom = indicator,
        mouseKey = options.touchMode != TouchControlMode.DIRECT_TOUCH,
        folded = folded,
        typing = typing,
        housingRight = housingRight,
        cutoutTop = cutoutTopDp,
        cutoutBottom = cutoutBottomDp,
        rightScrollBezel = true,
        orbXFraction = dockOrbXFraction.takeIf { it >= 0f },
        orbYFraction = dockOrbYFraction.takeIf { it >= 0f },
        showAllDisplays = showAllDisplays,
        avoidTopTrailing = avoidTopTrailing
    )

    // The size to ask for uses the unfolded bar, so that folding it never changes the resolution of the computer.
    val fittedSize = dockFor(folded = false).canvas.let {
        if (rootSizePx == IntSize.Zero) null
        else DesktopSize.matching(it.width, it.height, landscape, separate, maxOf(options.width, options.height))
    }
    val autoFit = fitWindow && options.displayMode.isVirtualMode()
    val launchFit by rememberUpdatedState(if (autoFit) fittedSize else null)
    var requestedFit by remember { mutableStateOf<DesktopSize?>(null) }

    // The phone may leave the Wi-Fi while it is connected.
    val limit = if (usingCompatibleVideo) null else options.effectiveBitrateKbps(NetworkChangeNotifications.mobileData)
    LaunchedEffect(limit) {
        if (limit != null) withContext(Dispatchers.IO) { NativeCore.coreSetBitrate(limit) }
    }

    // Connect via Native FastDesk Core (fastdesk-core/1) first; keep live FPS/Bitrate/Custom changes session-preserving.
    LaunchedEffect(
        options.width,
        options.height,
        options.chroma444,
        retryToken,
        reconnectCancelled
    ) {
        suspend fun clearRemoteInput(flushBeforeStop: Boolean = false) {
            momentum.stop()
            pictureReady = false
            streamGeneration = 0L
            showClipboard = false
            val wasEnabled = inputDispatcher.enabled
            releaseKeyboard(stoppingStream = true)
            padLight = 0
            dragEngaged = false
            val touchReleases = buildList {
                val modeRaw = NativeCore.touchSetModeReleasingJson(touchHandle, options.touchMode.code)
                if (modeRaw != "[]") {
                    runCatching {
                        NativeCore.json.decodeFromString<List<MoonlightInputEventDto>>(modeRaw)
                    }.getOrNull()?.let(::addAll)
                }
            }
            if (touchReleases.isNotEmpty()) {
                inputDispatcher.sendReleaseEvents(touchReleases)
            }
            resetTouchOverlayState?.invoke()
            inputDispatcher.invalidate()
            if (flushBeforeStop && wasEnabled) {
                withContext(Dispatchers.IO) {
                    inputDispatcher.flush(timeoutMs = 150L)
                }
            }
            systemKeyboardActive = false
            kbdFieldValue = TextFieldValue(" ", TextRange(1))
        }

        clearRemoteInput(flushBeforeStop = true)
        reconnecting = false
        if (reconnectCancelled) {
            nativeSession.stop()
            streamStatus = StreamStatusResp(stage = "stopped", status_text = words("已取消重连", "Reconnecting was stopped"))
            return@LaunchedEffect
        }
        streamStatus = null
        val useVirtualDisplay = options.displayMode == DisplayModeOption.SUPER_SCREEN ||
            options.displayMode == DisplayModeOption.VIRTUAL_EXTENDED
        val size = launchFit
        requestedFit = size
        val requested = if (size != null) options.copy(width = size.width, height = size.height) else options
        val plan = withContext(Dispatchers.Default) { deviceVideoPlan(requested) }
        val video = if (plan.startInCompatibility) {
            requested.withPreset(StreamPreset.SMOOTH_LOW_BANDWIDTH).copy(fps = plan.compatibleFps)
        } else requested
        compatibleFps = plan.compatibleFps
        fun savedPassword() = if (tunnel.link_mode == "guest" || !peer.isWindows()) null
            else SecurePasswordStore.getPassword(context, peerKey)?.ifEmpty { null }
        val effectiveRelay = peer.relay_url.trim().ifEmpty {
            config.relayUrl.trim().ifEmpty { null }
        }
        val coreReq = CoreStreamStartRequestDto(
            passphrase = config.passphrase,
            peer_endpoint_id = peer.endpoint_id,
            direct_addrs = peer.direct_addrs,
            relay_url = effectiveRelay,
            invite_code = config.inviteCode.trim().ifEmpty { null },
            client_name = Build.MODEL.ifBlank { "FastDesk Android" },
            client_os = "android",
            width = video.width,
            height = video.height,
            fps = video.fps,
            bitrate_kbps = video.effectiveBitrateKbps(NetworkChangeNotifications.mobileData),
            codec = video.videoCodec(),
            chroma444 = video.chroma444,
            ten_bit = video.chroma444,
            color_full_range = true,
            display_mode = options.displayMode.wireValue,
            virtual_display = useVirtualDisplay,
            privacy_screen = options.privacyScreen,
            dpi_percent = options.dpiPercent,
            target_display_id = if (size != null) null else options.activeDisplayId.ifBlank { null },
            vfr_enabled = true,
            fec_group_size = 4,
            unlock_password = if (lockedMeanwhile) null else savedPassword(),
            wire_format = 1,
            network = NetworkChangeNotifications.kind,
            line = StreamLine.saved(prefs, peerKey).wire,
            fallback_moonlight = null
        )
        // Each attempt owns its decoder reader. Never silently switch protocols after an
        // established Core session drops.
        var established = false
        val reconnect = ReconnectPlan()
        usingCompatibleVideo = plan.startInCompatibility
        var compatibility = false
        while (isActive) {
            val request = if (compatibility) coreReq.compatibleVideo().copy(fps = plan.compatibleFps, automatic = established) else if (established) coreReq.copy(
                // A wrong password must not go out with every retry: too many lock the account.
                unlock_password = if (lockedMeanwhile || !sawDesktop) null else savedPassword(), fallback_moonlight = null, automatic = true,
                network = NetworkChangeNotifications.kind, line = StreamLine.saved(prefs, peerKey).wire,
                bitrate_kbps = video.effectiveBitrateKbps(NetworkChangeNotifications.mobileData)
            ) else coreReq
            trace.beginStream()
            val launchResult = nativeSession.start(
                prepare = {
                    videoDecoder.resetSession()
                    NativeCore.json.encodeToString(CoreStreamStartRequestDto.serializer(), request)
                },
                onStarted = { startJson ->
                    val parsed = runCatching {
                        NativeCore.json.decodeFromString(StreamStartResp.serializer(), startJson)
                    }.getOrNull()
                    if (parsed?.ok == true && parsed.session_gen > 0L) {
                        videoDecoder.beginSession(parsed.session_gen)
                    }
                    parsed
                }
            )
            val sessionGen = launchResult?.session_gen ?: 0L
            if (launchResult?.ok != true || sessionGen <= 0L) {
                // A rejected request has no new session generation to poll.
                nativeSession.stop()
                reconnecting = false
                trace.failed()
                streamStatus = StreamStatusResp(
                    stage = "error",
                    status_text = launchResult?.error ?: words("画面没有启动，请检查连接后重试", "Could not start the picture. Check the connection and try again.")
                )
                break
            }
            streamGeneration = sessionGen
            val readiness = VideoReadiness()
            var retryVideo = false
            val decoder = launch(Dispatchers.IO) {
                while (isActive) {
                    val packet = NativeCore.streamNextFrame(sessionGen, 12L)
                    if (isActive) videoDecoder.pump(packet, sessionGen)
                }
            }
            var healthySince = 0L
            var retryIn: Long? = null
            try {
                while (isActive) {
                    val st = withContext(Dispatchers.IO) {
                        val raw = NativeCore.streamStatusJson()
                        runCatching {
                            NativeCore.json.decodeFromString(StreamStatusResp.serializer(), raw)
                        }.getOrNull()
                    }
                    if (st != null) {
                        trace.observe(st)
                        // The line this computer was last reached on is the first choice next time.
                        st.line?.takeIf { !it.switching }?.let { line -> StreamLine.of(line.chosen)?.let { StreamLine.save(prefs, peerKey, it) } }
                        if (st.clipboardWaiting) {
                            // Text copied on the computer is ready to paste on this device.
                            val copied = withContext(Dispatchers.IO) {
                                runCatching {
                                    NativeCore.json.decodeFromString(
                                        ClipboardGetResp.serializer(), NativeCore.streamTakeClipboard(sessionGen)
                                    ).payload?.text
                                }.getOrNull()
                            }
                            if (copied != null && runCatching {
                                clipboard.setPrimaryClip(android.content.ClipData.newPlainText("FastDesk", copied))
                                sharedClip = clipboard.primaryClipDescription?.timestamp ?: -1L
                            }.isSuccess) toastMsg = words("已复制到这台设备", "Copied to this device")
                        }
                        // Keep the complete sample for readiness and reconnect decisions.
                        // Publish counts only as a first-frame flag and the delay only while it shows.
                        val route = panel == StreamPanel.CONTROLS || showTerminal || st.frames_received == 0L
                        streamStatus = st.copy(
                            connection_events = emptyList(), clipboardWaiting = false,
                            frames_received = if (st.frames_received > 0) 1L else 0L, idr_frames = 0L,
                            live_fps = 0f, bitrate_mbps = 0f,
                            rtt_ms = if (route) st.rtt_ms else 0, line = st.line.takeIf { route },
                            status_text = if (st.connected && st.stage !in listOf("error", "stopped")) "" else st.status_text
                        )
                        // A short-lived stream can receive its first frame and stop
                        // between two polls. Rust keeps that frame count until restart.
                        if (st.isCoreEngine() && st.frames_received > 0L) established = true
                        if (st.stage == "error" || st.stage == "stopped") {
                            trace.failed()
                            clearRemoteInput(flushBeforeStop = true)
                            val retry = st.isCoreEngine() && !st.hostRefused && st.takenOverBy == null && tunnel.link_mode != "guest"
                            retryIn = if (retry) reconnect.next(established) else null
                            // Until the first picture, keep showing the connection steps.
                            reconnecting = retryIn != null && established
                            if (retryIn != null && !established) streamStatus = null
                            nativeSession.stop()
                            break
                        }
                        val action = readiness.sample(
                            android.os.SystemClock.elapsedRealtime(), st.connected, videoDecoder.attached,
                            st.frames_received > 0, videoDecoder.presented, videoDecoder.failed,
                            !compatibility && st.isCoreEngine() &&
                                (coreReq.width > 1280 || coreReq.codec != "h264" || coreReq.fps > plan.compatibleFps)
                        )
                        if (action == VideoReadiness.Action.KEYFRAME) NativeCore.streamRequestIdr()
                        if (action == VideoReadiness.Action.COMPATIBLE ||
                            action == VideoReadiness.Action.NO_VIDEO || action == VideoReadiness.Action.NO_RENDER
                        ) {
                            clearRemoteInput(flushBeforeStop = true)
                            nativeSession.stop()
                            retryVideo = action == VideoReadiness.Action.COMPATIBLE
                            val message = when (action) {
                                VideoReadiness.Action.COMPATIBLE -> R.string.video_fallback
                                VideoReadiness.Action.NO_VIDEO -> R.string.video_no_data
                                else -> R.string.video_no_picture
                            }
                            trace.failed()
                            streamStatus = StreamStatusResp(
                                stage = if (retryVideo) "starting" else "error",
                                status_text = context.getString(message)
                            )
                            break
                        }
                        pictureReady = action == VideoReadiness.Action.READY
                        if (pictureReady) {
                            if (!inputDispatcher.enabled && usingCompatibleVideo) toastMsg = context.getString(R.string.video_compatible)
                            inputDispatcher.enable()
                            established = st.isCoreEngine()
                            reconnecting = false
                            val now = android.os.SystemClock.elapsedRealtime()
                            if (healthySince == 0L) healthySince = now
                            if (now - healthySince >= 5_000L) reconnect.reset()
                        } else {
                            if (inputDispatcher.enabled) {
                                releaseKeyboard(stoppingStream = true)
                                inputDispatcher.invalidate()
                            }
                            healthySince = 0L
                        }
                    }
                    delay(if (pictureReady) 500 else 150)
                }
            } finally {
                withContext(NonCancellable) {
                    decoder.cancelAndJoin()
                }
            }
            if (tunnel.link_mode == "guest") break
            if (retryVideo) {
                compatibility = true
                usingCompatibleVideo = true
                continue
            }
            val wait = retryIn ?: break
            if (waitToReconnect(wait) { lifecycleOwner.lifecycle.currentState.isAtLeast(Lifecycle.State.STARTED) }) {
                reconnect.reset()
            }
        }
    }

    LaunchedEffect(panel) {
        if (panel != StreamPanel.DISPLAY) {
            tutorialFrames.remove("display.filter")
            tutorialScrollToFilterToken = 0
        }
        if (panel == null) tutorialFrames.remove("panel.open")
    }

    LaunchedEffect(options.touchMode) {
        if (options.touchMode != TouchControlMode.TRACKPAD_RELATIVE) {
            tutorialFrames.remove("pad.surface")
            tutorialFrames.remove("pad.scrollStrip")
        }
        releaseKeyboard()
        releaseTouches()
        prefs.edit().putInt("remote.touch.layout", options.touchMode.code).apply()
        NativeCore.touchResetZoomJson(touchHandle)
        momentum.speed = ScrollSpeed.get(prefs, options.touchMode)
        momentum.pageOnly = options.touchMode == TouchControlMode.FULL_TRACKPAD
        NativeCore.touchSetScrollSpeed(touchHandle, momentum.wheelPerPixel)
        NativeCore.touchSetPointerSpeed(touchHandle, PointerSpeed.get(prefs))
        NativeCore.touchSetRemoteMac(touchHandle, peer.isMacOs())
        glide.release()
        zoom = 1f
        panX = 0f
        panY = 0f
    }

    val effectiveStreamW = streamStatus?.width?.takeIf { it > 0 } ?: if (usingCompatibleVideo) 1280 else options.width
    val effectiveStreamH = streamStatus?.height?.takeIf { it > 0 } ?: if (usingCompatibleVideo) 720 else options.height
    val latestStreamSize by rememberUpdatedState(effectiveStreamW to effectiveStreamH)
    val latestZoom by rememberUpdatedState(zoom)
    val latestPanX by rememberUpdatedState(panX)
    val latestPanY by rememberUpdatedState(panY)

    LaunchedEffect(effectiveStreamW, effectiveStreamH, surfaceSize) {
        NativeCore.touchSetViewport(
            touchHandle,
            surfaceSize.first.coerceAtLeast(1f),
            surfaceSize.second.coerceAtLeast(1f),
            effectiveStreamW,
            effectiveStreamH,
            surfaceSize.first,
            surfaceSize.second
        )
        // Mirror TouchInputTranslator::clamp_viewport after rotation or an IME resize.
        val (w, h) = surfaceSize
        val fit = minOf(w / effectiveStreamW, h / effectiveStreamH)
        fun limit(picture: Float, view: Float) = when {
            zoom <= 1f -> 0f
            options.touchMode == TouchControlMode.FULL_TRACKPAD -> (picture * zoom - view).coerceAtLeast(0f) / 2f
            else -> picture * zoom / 2f
        }
        val limitX = limit(effectiveStreamW * fit, w)
        val limitY = limit(effectiveStreamH * fit, h)
        panX = panX.coerceIn(-limitX, limitX)
        panY = panY.coerceIn(-limitY, limitY)
    }

    // Ticks let go of the button after a tap, press resting keys, and step edge strokes.
    LaunchedEffect(touchHandle) {
        while (true) {
            delay(16)
            val jsonStr = NativeCore.touchTickLongPressJson(touchHandle, android.os.SystemClock.uptimeMillis())
            syncTouchState()
            if (jsonStr != "[]") {
                val evs = runCatching {
                    NativeCore.json.decodeFromString<List<MoonlightInputEventDto>>(jsonStr)
                }.getOrDefault(emptyList())
                if (evs.isNotEmpty()) applyFingers(evs)
            }
        }
    }

    // Detect when user closes the native soft keyboard via Android's own keyboard-dismiss / Back button
    val imeBottomPx = WindowInsets.ime.getBottom(density)
    LaunchedEffect(systemKeyboardActive, imeBottomPx) {
        if (systemKeyboardActive) {
            if (imeBottomPx > 0) {
                imeWasVisibleDuringSession = true
            } else if (imeWasVisibleDuringSession) {
                // Rotation can briefly report a zero inset before the IME reappears.
                delay(250)
                systemKeyboardActive = false
            }
        } else {
            imeWasVisibleDuringSession = false
        }
    }

    // Keep hardware keyboard focus active on canvas whenever no modal/terminal/IME is open
    LaunchedEffect(windowFocused) {
        if (!windowFocused) releaseKeyboard()
    }
    LaunchedEffect(systemKeyboardActive, showInputModal) {
        if (showInputModal) {
            releaseKeyboard()
            systemKeyboardActive = false
            kbdFieldValue = TextFieldValue(" ", TextRange(1))
            softwareKeyboard?.hide()
            return@LaunchedEffect
        }
        if (systemKeyboardActive) {
            panel = null
            runCatching { kbdFocusRequester.requestFocus() }
            softwareKeyboard?.show()
            delay(60)
            if (systemKeyboardActive) {
                runCatching { kbdFocusRequester.requestFocus() }
                softwareKeyboard?.show()
            }
        } else {
            kbdFieldValue = TextFieldValue(" ", TextRange(1))
            releaseAllStickyModifiers()
            softwareKeyboard?.hide()
            runCatching { canvasFocusRequester.requestFocus() }
        }
    }

    LaunchedEffect(copyAt) {
        if (copyAt == null) return@LaunchedEffect
        delay(4_000)
        copyAt = null
    }

    // An edge swipe is easy to do by accident. It opens the control center, where Disconnect is.
    BackHandler(enabled = !showTerminal && overview == null) {
        when {
            systemKeyboardActive -> systemKeyboardActive = false
            panel != null -> panel = null
            else -> {
                releaseTouches()
                panel = StreamPanel.CONTROLS
            }
        }
    }

    fun sendKeyTap(vk: Int, extraMods: Int = 0) {
        val sticky = activeStickyMask()
        val locked = lockedStickyMask()
        val totalMods = extraMods or sticky
        val transientMods = (totalMods and (MOD_CTRL or MOD_ALT or MOD_META or MOD_SHIFT)) and locked.inv()
        val events = mutableListOf<MoonlightInputEventDto>()
        var held = locked
        val modOrder = listOf(
            MOD_CTRL to VK_LCONTROL,
            MOD_ALT to VK_LMENU,
            MOD_META to VK_LWIN,
            MOD_SHIFT to VK_LSHIFT
        )
        for ((flag, modVk) in modOrder) {
            if ((transientMods and flag) != 0) {
                held = held or flag
                events.add(
                    MoonlightInputEventDto(
                        kind = "keyboard",
                        vk = modVk.toShort(),
                        down = true,
                        modifiers = held
                    )
                )
            }
        }
        events.add(
            MoonlightInputEventDto(
                kind = "keyboard",
                vk = vk.toShort(),
                down = true,
                modifiers = totalMods
            )
        )
        events.add(
            MoonlightInputEventDto(
                kind = "keyboard",
                vk = vk.toShort(),
                down = false,
                modifiers = totalMods
            )
        )
        for ((flag, modVk) in modOrder.reversed()) {
            if ((transientMods and flag) != 0) {
                held = held and flag.inv()
                events.add(
                    MoonlightInputEventDto(
                        kind = "keyboard",
                        vk = modVk.toShort(),
                        down = false,
                        modifiers = held
                    )
                )
            }
        }
        inputDispatcher.sendTextOrderedEvents(events)
        consumeOneShotStickyModifiers()
    }

    /** Ctrl+C would stop the running program in a terminal without a selection. Ctrl+Insert only copies. */
    fun copySelection() {
        if (!inputDispatcher.enabled) return
        // Paste now means this copy, also when it is a file that never reaches this device.
        sharedClip = clipboard.primaryClipDescription?.timestamp ?: -1L
        if (peer.isMacOs()) sendKeyTap(0x43, MOD_META) else sendKeyTap(0x2D, MOD_CTRL or MOD_EXTENDED)
    }

    fun pressPaste() = sendKeyTap(0x56, if (peer.isMacOs()) MOD_META else MOD_CTRL)

    /** Bring over what was copied on this device, then paste it on the computer. Nothing is read
     * again while both already hold the same content, so Android reports a paste less often. */
    fun paste() {
        if (!inputDispatcher.enabled) return
        val stamp = clipboard.primaryClipDescription?.timestamp ?: return pressPaste()
        if (stamp == sharedClip) return pressPaste()
        val text = runCatching { clipboard.primaryClip?.takeIf { it.itemCount > 0 }?.getItemAt(0)?.text?.toString() }.getOrNull()
        if (text.isNullOrEmpty() || '\u0000' in text) return pressPaste()
        val generation = streamGeneration
        val core = streamStatus?.isCoreEngine() ?: true
        scope.launch {
            val result = withContext(Dispatchers.IO) {
                val raw = if (core) NativeCore.streamPushClipboardText(generation, tunnel.sidecarBaseUrl(), config.trustToken, text)
                    else NativeCore.sidecarPushClipboardText(tunnel.sidecarBaseUrl(), config.trustToken, text)
                runCatching { NativeCore.json.decodeFromString(GenericOkResp.serializer(), raw) }.getOrNull()
            }
            if (generation != streamGeneration) return@launch
            if (result?.ok == true) {
                sharedClip = stamp
                pressPaste()
            } else toastMsg = result?.error ?: words("没有粘贴，请重试", "Could not paste. Try again.")
        }
    }

    fun sendUnicodeTextViaSidecar(text: String) {
        if (text.isEmpty()) return
        inputDispatcher.enqueueText {
            val raw = NativeCore.sidecarInputText(tunnel.sidecarBaseUrl(), config.trustToken, text)
            val res = runCatching {
                NativeCore.json.decodeFromString(GenericOkResp.serializer(), raw)
            }.getOrNull()
            if (res?.ok == false && !res.error.isNullOrBlank()) {
                scope.launch { toastMsg = notTyped(text, res.error) }
            }
        }
    }

    fun sendTypedChar(ch: Char) {
        val pair: Pair<Int, Int>? = when (ch) {
            in 'A'..'Z' -> ch.code to MOD_SHIFT
            in 'a'..'z' -> (ch.code - 32) to 0
            in '0'..'9' -> ch.code to 0
            ' ' -> 0x20 to 0
            '\n', '\r' -> 0x0D to 0
            '\t' -> 0x09 to 0
            '-' -> 0xBD to 0
            '_' -> 0xBD to MOD_SHIFT
            '=' -> 0xBB to 0
            '+' -> 0xBB to MOD_SHIFT
            '[' -> 0xDB to 0
            '{' -> 0xDB to MOD_SHIFT
            ']' -> 0xDD to 0
            '}' -> 0xDD to MOD_SHIFT
            '\\' -> 0xDC to 0
            '|' -> 0xDC to MOD_SHIFT
            ';' -> 0xBA to 0
            ':' -> 0xBA to MOD_SHIFT
            '\'' -> 0xDE to 0
            '"' -> 0xDE to MOD_SHIFT
            ',' -> 0xBC to 0
            '<' -> 0xBC to MOD_SHIFT
            '.' -> 0xBE to 0
            '>' -> 0xBE to MOD_SHIFT
            '/' -> 0xBF to 0
            '?' -> 0xBF to MOD_SHIFT
            '`' -> 0xC0 to 0
            '~' -> 0xC0 to MOD_SHIFT
            '!' -> '1'.code to MOD_SHIFT
            '@' -> '2'.code to MOD_SHIFT
            '#' -> '3'.code to MOD_SHIFT
            '$' -> '4'.code to MOD_SHIFT
            '%' -> '5'.code to MOD_SHIFT
            '^' -> '6'.code to MOD_SHIFT
            '&' -> '7'.code to MOD_SHIFT
            '*' -> '8'.code to MOD_SHIFT
            '(' -> '9'.code to MOD_SHIFT
            ')' -> '0'.code to MOD_SHIFT
            else -> null
        }
        if (pair == null) {
            consumeOneShotStickyModifiers()
            sendUnicodeTextViaSidecar(ch.toString())
            return
        }
        val (vk, shift) = pair
        sendKeyTap(vk, shift)
    }

    val isCoreEngine = streamStatus?.isCoreEngine() ?: true
    val liveLinkMode = streamStatus?.linkMode?.takeIf { it.isNotBlank() } ?: peer.link_mode
    val liveRtt = streamStatus?.rtt_ms?.takeIf { it > 0 } ?: tunnel.rtt_ms.takeIf { it > 0 }
    val liveLinkBadge = mobileRouteLabel(liveLinkMode, liveRtt)
    fun togglePrivacyScreen() {
        val prev = options.privacyScreen
        val next = !prev
        options = options.copy(privacyScreen = next)
        scope.launch {
            val res = withContext(Dispatchers.IO) {
                val coreRes = if (isCoreEngine) {
                    runCatching {
                        NativeCore.json.decodeFromString(
                            GenericOkResp.serializer(),
                            NativeCore.coreSetPrivacy(next)
                        )
                    }.getOrNull()
                } else {
                    null
                }
                if (coreRes?.ok == true) {
                    coreRes
                } else {
                    runCatching {
                        NativeCore.json.decodeFromString(
                            GenericOkResp.serializer(),
                            NativeCore.sidecarSetPrivacy(tunnel.sidecarBaseUrl(), config.trustToken, next)
                        )
                    }.getOrNull()
                }
            }
            if (res?.ok == true) {
                toastMsg = if (next) words("防窥已开启", "Privacy on") else words("防窥已关闭", "Privacy off")
            } else {
                options = options.copy(privacyScreen = prev)
                toastMsg = res?.error ?: words("防窥没有切换", "Could not change privacy")
            }
        }
    }

    fun systemAction(action: String, value: Int = -1, failed: () -> Unit = {}, done: String) {
        scope.launch {
            val result = withContext(Dispatchers.IO) {
                runCatching {
                    NativeCore.json.decodeFromString(GenericOkResp.serializer(),
                        NativeCore.sidecarSystemAction(tunnel.sidecarBaseUrl(), config.trustToken, action, value))
                }.getOrNull()
            }
            if (result?.ok == true) toastMsg = done else {
                failed()
                toastMsg = result?.error ?: words("没有成功，请重试", "That did not work. Try again.")
            }
        }
    }

    fun toggleComputerSound() {
        val muted = !options.hostAudioMuted
        options = options.copy(hostAudioMuted = muted)
        systemAction("mute_host", if (muted) 1 else 0, failed = { options = options.copy(hostAudioMuted = !muted) },
            done = if (muted) words("电脑已静音", "Computer muted") else words("电脑已恢复声音", "Computer sound on"))
    }


    fun sendUnlock(password: String, save: Boolean) {
        if (unlocking) return
        unlocking = true
        unlockError = null
        askedPassword = true
        scope.launch {
            try {
                val res = withContext(Dispatchers.IO) {
                    fun answer(request: () -> String) = runCatching {
                        NativeCore.json.decodeFromString(UnlockDesktopResp.serializer(), request())
                    }.getOrNull()
                    // A second try with the same wrong password could lock the account, so there is
                    // only one. The helper service is for sessions without the core connection.
                    if (isCoreEngine) answer { NativeCore.coreUnlockDesktop(password) }
                    else answer { NativeCore.sidecarUnlockDesktop(tunnel.sidecarBaseUrl(), config.trustToken, password) }
                }
                if (res?.ok == true) {
                    if (save) SecurePasswordStore.savePassword(context, peerKey, password)
                    showUnlock = false
                    toastMsg = res.message?.ifBlank { null } ?: words("已解锁", "Unlocked")
                } else {
                    unlockError = res?.error ?: res?.message ?: context.getString(R.string.unlock_failed)
                    showUnlock = true
                }
            } finally {
                unlocking = false
            }
        }
    }

    fun unlock(askAgain: Boolean) {
        panel = null
        val saved = if (askAgain || tunnel.link_mode == "guest") null else SecurePasswordStore.getPassword(context, peerKey)
        unlockError = null
        if (saved.isNullOrEmpty()) showUnlock = true else sendUnlock(saved, save = false)
    }

    LaunchedEffect(streamStatus?.desktopState) {
        val state = streamStatus?.desktopState
        if (state.isNullOrEmpty()) return@LaunchedEffect
        if (state == "lock_screen") lockedMeanwhile = sawDesktop
        else {
            sawDesktop = true
            lockedMeanwhile = false
        }
    }
    // The computer is still locked after connecting: ask for the password instead of leaving the
    // user to find out how. A saved one was already sent and needs a moment to work.
    LaunchedEffect(pictureReady && streamStatus?.desktopState == "lock_screen") {
        if (!pictureReady || streamStatus?.desktopState != "lock_screen" || !peer.isWindows() || tunnel.link_mode == "guest") return@LaunchedEffect
        val saved = !SecurePasswordStore.getPassword(context, peerKey).isNullOrEmpty()
        delay(if (saved) 10_000L else 800L)
        if (askedPassword || lockedMeanwhile || showInputModal || panel != null || systemKeyboardActive) return@LaunchedEffect
        askedPassword = true
        unlockError = if (saved) words("用保存的密码没能解锁，请重新输入。", "The saved password did not unlock the computer. Enter it again.") else null
        showUnlock = true
    }

    /** Keeps the recovery stream alive when a change does not concern the picture. */
    fun changeOptions(change: (StreamSessionOptions) -> StreamSessionOptions) {
        if (!usingCompatibleVideo) {
            options = change(options)
            return
        }
        val shown = options.withPreset(StreamPreset.SMOOTH_LOW_BANDWIDTH).copy(fps = compatibleFps)
        val next = change(shown)
        if (next.preset == shown.preset && next.fps == shown.fps && next.width == shown.width && next.height == shown.height &&
            next.chroma444 == shown.chroma444) {
            options = next.copy(preset = options.preset, width = options.width, height = options.height,
                fps = options.fps, chroma444 = options.chroma444)
        } else {
            retryToken++
            options = next
        }
    }

    fun applyViewport(scale: Float, dx: Float, dy: Float) {
        momentum.stop()
        val change = runCatching {
            NativeCore.json.decodeFromString(MoonlightInputEventDto.serializer(),
                NativeCore.touchApplyPinchPanJson(touchHandle, scale, dx, dy))
        }.getOrNull() ?: return
        glide.release()
        zoom = change.zoom
        panX = change.pan_x
        panY = change.pan_y
    }

    fun resetViewportZoom() {
        val raw = NativeCore.touchResetZoomJson(touchHandle)
        val ev = runCatching {
            NativeCore.json.decodeFromString(MoonlightInputEventDto.serializer(), raw)
        }.getOrNull()
        if (ev != null) {
            glide.release()
            zoom = ev.zoom
            panX = ev.pan_x
            panY = ev.pan_y
        }
    }

    /** Keeps the middle of the picture in place. */
    fun setZoom(next: Float) {
        if (next <= 1.01f) return resetViewportZoom()
        val ratio = next / zoom
        applyViewport(ratio, panX * (ratio - 1), panY * (ratio - 1))
    }

    suspend fun switchDisplay(display: RemoteDisplayInfo): Boolean {
        if (switchingDisplay || !pictureReady || !isCoreEngine || !display.enabled || display.id.isEmpty()) return false
        val generation = streamGeneration
        switchingDisplay = true
        try {
            releaseTouches()
            val result = withContext(Dispatchers.IO) {
                val raw = NativeCore.coreSwitchDisplay(generation, display.id)
                runCatching { NativeCore.json.decodeFromString(GenericOkResp.serializer(), raw) }.getOrNull()
            }
            if (streamGeneration != generation || result?.ok != true) return false
            val (freshStatus, freshDisplays) = withContext(Dispatchers.IO) {
                val st = runCatching {
                    NativeCore.json.decodeFromString(StreamStatusResp.serializer(), NativeCore.streamStatusJson())
                }.getOrNull()
                val ds = runCatching {
                    NativeCore.json.decodeFromString(CoreDisplaysSnapshotResp.serializer(), NativeCore.coreGetDisplays())
                }.getOrNull()?.takeIf { it.ok }
                st to ds
            }
            if (streamGeneration != generation) return false
            if (freshStatus != null) streamStatus = freshStatus
            if (freshDisplays != null) displaySnapshot = freshDisplays
            options = options.copy(activeDisplayId = display.id)
            resetViewportZoom()
            return true
        } finally {
            switchingDisplay = false
        }
    }

    fun closeOverview() {
        val stage = overview ?: return
        scope.launch {
            stage.close()
            if (overview === stage) overview = null
        }
    }

    fun selectDisplay(display: RemoteDisplayInfo) {
        val stage = overview
        if (stage != null && (stage.leaving || display.id == stage.snapshot.active_display_id)) return closeOverview()
        scope.launch {
            suspend fun keyframes() = withContext(Dispatchers.IO) {
                runCatching { NativeCore.json.decodeFromString(StreamStatusResp.serializer(), NativeCore.streamStatusJson()).idr_frames }.getOrDefault(0L)
            }
            // The chosen picture grows to full size and stays there until the computer sends that
            // display as the main picture.
            val before = if (stage != null) keyframes() else 0L
            val grown = stage?.let { launch { it.close(display.id) } }
            val switched = switchDisplay(display)
            grown?.join()
            if (stage != null) {
                var waits = 0
                while (switched && waits++ < 60 && keyframes() == before) delay(25)
                stage.finish()
                if (overview === stage) overview = null
            }
            if (!switched) toastMsg = context.getString(R.string.mobile_switch_failed)
        }
    }

    val latestToggleSystemKeyboard by rememberUpdatedState(newValue = {
        panel = null
        copyAt = null
        systemKeyboardActive = !systemKeyboardActive
    })

    val safeIme = WindowInsets.ime.exclude(safeInsets).getBottom(density)
    val keyboardVisible = systemKeyboardActive && !showTerminal
    val typing = keyboardVisible && safeIme > 0
    val canShowAllDisplays = pictureReady && streamGeneration != 0L && isCoreEngine && liveLinkMode != "guest" &&
        (displaySnapshot?.visibleDisplays?.size ?: 0) > 1
    SideEffect {
        onDarkBarsChanged(backdrop == StreamBackdrop.BLACK || showTerminal)
    }
    val dock = dockFor(
        folded = dockFolded,
        typing = keyboardVisible,
        showAllDisplays = canShowAllDisplays && panel == null && !keyboardVisible,
        avoidTopTrailing = !landscape && micActive
    )
    // A landscape keyboard can leave a small phone little more than the height of the keys.
    // They then stand beside the picture instead of under it.
    val aboveIme = (rootSizePx.height - safeIme).coerceAtLeast(1)
    val keysBeside = typing && landscape && aboveIme / density.density <= 190f
    val keysWidth = with(density) { if (keysBeside) minOf(rootSizePx.width * 0.5f, 360.dp.toPx()).roundToInt() else rootSizePx.width }
    val hlPx = with(density) { housingLeft.dp.roundToPx() }
    val hrPx = with(density) { housingRight.dp.roundToPx() }
    val barLift = (navBottom - navSpace - safeIme).coerceAtLeast(0)
    val canvas = if (keyboardVisible) {
        if (keysBeside) android.graphics.Rect(hlPx, 0, (rootSizePx.width - hrPx - keysWidth).coerceAtLeast(hlPx + 1), aboveIme)
        else android.graphics.Rect(hlPx, 0, (rootSizePx.width - hrPx).coerceAtLeast(hlPx + 1), (aboveIme - accessoryHeightPx - barLift).coerceAtLeast(1))
    } else dock.canvas.toPixels(density.density)
    val inputWidth = canvas.width()
    val inputHeight = canvas.height()
    val pad = TrackpadLayout(inputWidth / density.density, inputHeight / density.density,
        effectiveStreamW, effectiveStreamH, zoom, separate && !keysBeside, landscape, typing)

    var savedView by remember(streamGeneration) { mutableStateOf<TypingViewport?>(null) }
    // Where to look while typing: the caret, or the pointer where there is none.
    val typingAnchor = remember { floatArrayOf(0.5f, 0.5f) }
    LaunchedEffect(typing, inputWidth, inputHeight, effectiveStreamW, effectiveStreamH, streamGeneration) {
        val saved = savedView
        if ((!typing && saved == null) || inputHeight <= 1 || inputWidth <= 1) return@LaunchedEffect
        val before = saved ?: TypingViewport(zoom, panX, panY)
        val target = if (typing) {
            if (saved == null) {
                typingAnchor[0] = cursor.x
                typingAnchor[1] = cursor.y
            }
            savedView = before
            // The picture had this much room before the keyboard came up.
            val area = dockFor(dockFolded).canvas
            val oldPad = TrackpadLayout(area.width, area.height, effectiveStreamW, effectiveStreamH,
                before.zoom, separate, landscape)
            val originalFit = minOf((area.width - oldPad.right) / effectiveStreamW,
                (area.height - oldPad.bottom) / effectiveStreamH)
            before.focused(pad.maxVideoWidth, pad.maxVideoHeight, effectiveStreamW, effectiveStreamH,
                originalFit, typingAnchor[0], typingAnchor[1])
                .let { it.copy(x = it.x * density.density, y = it.y * density.density) }
        } else {
            savedView = null
            before
        }
        val w = (inputWidth - pad.right * density.density).coerceAtLeast(1f)
        val h = (inputHeight - pad.bottom * density.density).coerceAtLeast(1f)
        NativeCore.touchSetViewport(touchHandle, w, h, effectiveStreamW, effectiveStreamH,
            inputWidth.toFloat(), inputHeight.toFloat())
        val raw = NativeCore.touchApplyPinchPanJson(touchHandle, target.zoom / zoom,
            target.x - panX, target.y - panY)
        val next = runCatching {
            NativeCore.json.decodeFromString(MoonlightInputEventDto.serializer(), raw)
        }.getOrNull() ?: return@LaunchedEffect
        glide.release()
        zoom = next.zoom
        panX = next.pan_x
        panY = next.pan_y
    }

    val typingArea by rememberUpdatedState((inputWidth - pad.right * density.density).coerceAtLeast(1f) to
        (inputHeight - pad.bottom * density.density).coerceAtLeast(1f))
    var follow by remember { mutableStateOf(FollowStyle.saved(prefs)) }
    // On a pad the picture follows whenever it is enlarged.
    val enlargedPad = zoom > 1.01f && options.touchMode != TouchControlMode.DIRECT_TOUCH
    val anchor = remember { TypingAnchor() }
    // Two fingers are placing the picture themselves. A finger on the picture must not have it move
    // away underneath, so there it waits until the finger lifts.
    fun fingersHoldPicture() = if (options.touchMode == TouchControlMode.DIRECT_TOUCH) fingers[0] > 0
        else NativeCore.touchState(touchHandle) shr 8 > 1
    fun pictureSize(): Size {
        val (w, h) = typingArea
        val (streamW, streamH) = latestStreamSize
        val scale = minOf(w / streamW, h / streamH) * zoom
        return Size(streamW * scale, streamH * scale)
    }
    fun movePicture(x: Float, y: Float, quick: Boolean) {
        val next = runCatching {
            NativeCore.json.decodeFromString(MoonlightInputEventDto.serializer(), NativeCore.touchFollowJson(touchHandle, x, y))
        }.getOrNull() ?: return
        glide.release(quick)
        panX = next.pan_x
        panY = next.pan_y
    }

    // Whether the computer said where its mouse is since it was asked. Before that it is a guess.
    val reported = remember { booleanArrayOf(false) }
    // The finger, someone at the computer or an app moved the mouse.
    fun cursorChanged() {
        val before = cursor
        val now = NativeCore.cursor()?.takeIf { it.size == 3 }?.let { Offset(it[0].toFloat(), it[1].toFloat()) } ?: return
        if (now == before) return
        cursor = now
        typingAnchor[0] = now.x
        typingAnchor[1] = now.y
        anchor.caret = false
        val mine = android.os.SystemClock.uptimeMillis() - inputDispatcher.movedAt < 300
        // Learning where the mouse is must not move a picture that someone just placed.
        val learned = !reported[0] && !mine && !typing
        reported[0] = true
        if (mine && inputDispatcher.movedToPlace) {
            anchor.moved = typing
            return
        }
        val style = follow
        if (learned || style == null || !(typing || enlargedPad) || fingersHoldPicture() || (typing && savedView == null)) return
        val (w, h) = typingArea
        val picture = pictureSize()
        val (x, y) = (if (style == FollowStyle.ALWAYS) {
            TypingViewport.carried(before.x, before.y, now.x, now.y, w, h, picture.width, picture.height, panX, panY, density.density)
        } else {
            TypingViewport.following(now.x, now.y, w, h, picture.width, picture.height, panX, panY, density.density)
        }) ?: return
        // The mouse arrives in leaps with the picture, a round trip after the finger.
        movePicture(x, y, quick = true)
    }
    // Not `::cursorChanged`: two references to a local function are equal, so the first one, with the
    // zoom of its time, would stay.
    val latestCursorChanged by rememberUpdatedState { cursorChanged() }
    LaunchedEffect(Unit) {
        var seen = 0L
        while (isActive) {
            val now = withContext(Dispatchers.IO) { NativeCore.cursorWait(seen, 1000) }
            if (now != seen) latestCursorChanged()
            seen = now
        }
    }

    // The computer reports the mouse, and the text caret while someone types.
    val watching = typing || (enlargedPad && follow != null)
    LaunchedEffect(watching, typing, streamGeneration) {
        if (!watching) return@LaunchedEffect
        reported[0] = false
        NativeCore.coreWatchPointer(true)
        try {
            var caret: Pair<Float, Float>? = null
            while (isActive) {
                delay(50)
                NativeCore.corePointer()?.takeIf { it.size == 4 && it[2] >= 0 }?.let { now ->
                    val next = now[2] to now[3]
                    if (next != caret && typing) {
                        typingAnchor[0] = next.first
                        typingAnchor[1] = next.second
                        anchor.caret = true
                        anchor.moved = true
                    }
                    caret = next
                }
                // Keep the caret in view, or the place of the last tap. That leaves time for a second one.
                if (!anchor.moved || !typing || savedView == null || follow == null || fingersHoldPicture()) continue
                if (!anchor.caret && android.os.SystemClock.uptimeMillis() - inputDispatcher.movedAt < 350) continue
                anchor.moved = false
                val (w, h) = typingArea
                val picture = pictureSize()
                // Only at the edge: a line of text would slide with every letter.
                val (x, y) = TypingViewport.following(typingAnchor[0], typingAnchor[1], w, h, picture.width, picture.height, panX, panY) ?: continue
                movePicture(x, y, quick = !anchor.caret)
            }
        } finally {
            NativeCore.coreWatchPointer(false)
        }
    }

    val fitTarget = if (autoFit) fittedSize else null
    LaunchedEffect(fitTarget, pictureReady, streamGeneration, streamStatus?.activeDisplayId,
        options.displayMode, usingCompatibleVideo, isCoreEngine) {
        if (!fitWindow || !options.displayMode.isVirtualMode() || fitTarget == null) {
            if (!fitWindow || !options.displayMode.isVirtualMode()) requestedFit = null
            return@LaunchedEffect
        }
        if (!pictureReady || !isCoreEngine || usingCompatibleVideo || streamGeneration == 0L) return@LaunchedEffect
        delay(350)
        val target = fitTarget
        val generation = streamGeneration
        val snapshot = withContext(Dispatchers.IO) {
            runCatching { NativeCore.json.decodeFromString(CoreDisplaysSnapshotResp.serializer(), NativeCore.coreGetDisplays()) }.getOrNull()
        } ?: return@LaunchedEffect
        if (!snapshot.active || snapshot.displays.firstOrNull { it.id == snapshot.active_display_id }?.is_virtual == false)
            return@LaunchedEffect
        requestedFit = fitTarget
        if (snapshot.width == target.width && snapshot.height == target.height) return@LaunchedEffect
        val supported = withContext(Dispatchers.Default) {
            !deviceVideoPlan(options.copy(width = target.width, height = target.height)).startInCompatibility
        }
        val ok = supported && withContext(Dispatchers.IO) {
            val raw = NativeCore.resizeVirtualDisplay(generation, target.width, target.height)
            runCatching { NativeCore.json.decodeFromString(GenericOkResp.serializer(), raw).ok }.getOrDefault(false)
        }
        if (generation != streamGeneration) return@LaunchedEffect
        if (ok) resetViewportZoom() else toastMsg = context.getString(R.string.mobile_fit_unchanged)
    }
    val padInsetPx by rememberUpdatedState(with(density) { pad.bottom.dp.roundToPx() })
    val rightInsetPx by rememberUpdatedState(with(density) { pad.right.dp.roundToPx() })
    // The mouse keys below the pad end its surface early.
    val padEndPx by rememberUpdatedState(with(density) { if (pad.bottom > 0f) pad.keys.dp.roundToPx() else 0 })
    val latestPad by rememberUpdatedState(pad)

    var pendingOrientation by remember { mutableStateOf<Int?>(null) }
    val originalOrientation = remember(activity) { activity?.requestedOrientation }
    DisposableEffect(activity) {
        onDispose {
            if (activity != null && originalOrientation != null && pendingOrientation != null &&
                activity.requestedOrientation == pendingOrientation) {
                activity.requestedOrientation = originalOrientation
            }
        }
    }
    // The picture gets the room of the status bar. A swipe from the top shows it for a moment.
    DisposableEffect(activity) {
        val bars = activity?.window?.let { androidx.core.view.WindowCompat.getInsetsController(it, it.decorView) }
        val status = androidx.core.view.WindowInsetsCompat.Type.statusBars()
        bars?.systemBarsBehavior = androidx.core.view.WindowInsetsControllerCompat.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE
        bars?.hide(status)
        onDispose { bars?.show(status) }
    }
    val rotate: () -> Unit = {
        releaseTouches()
        systemKeyboardActive = false
        panel = null
        val target = if (landscape) ActivityInfo.SCREEN_ORIENTATION_PORTRAIT
            else ActivityInfo.SCREEN_ORIENTATION_SENSOR_LANDSCAPE
        if (activity == null || activity.isInMultiWindowMode) {
            toastMsg = context.getString(R.string.mobile_rotation_unavailable)
        } else {
            runCatching {
                activity.requestedOrientation = target
                pendingOrientation = target
            }.onFailure { toastMsg = context.getString(R.string.mobile_rotation_unavailable) }
        }
    }
    LaunchedEffect(landscape) { releaseTouches() }

    val controlsReady = pictureReady && streamGeneration != 0L
    LaunchedEffect(controlsReady) {
        if (!controlsReady) {
            copyAt = null
            if (panel != StreamPanel.CONTROLS) panel = null
        }
    }

    pendingPower?.let { action ->
        PowerQuestion(action, dismiss = { pendingPower = null }) {
            pendingPower = null
            systemAction(action.wire, done = action.done)
        }
    }

    if (showGestureHelp) GestureGuide { showGestureHelp = false }

    Box(
        modifier = Modifier
            .fillMaxSize()
            .background(if (backdrop == StreamBackdrop.BLACK) Color.Black else MaterialTheme.colorScheme.surface)
            .windowInsetsPadding(safeInsets)
            .onGloballyPositioned { rootCoords = it }
            .onSizeChanged { rootSizePx = it }
            .focusRequester(canvasFocusRequester)
            .onFocusChanged { if (!it.hasFocus) releaseKeyboard() }
            .focusable()
            .onPreviewKeyEvent { keyEvent ->
                if (!inputDispatcher.enabled) return@onPreviewKeyEvent false
                val native = keyEvent.nativeKeyEvent
                val action = native.action
                if (action != AndroidKeyEvent.ACTION_DOWN && action != AndroidKeyEvent.ACTION_UP) {
                    return@onPreviewKeyEvent false
                }
                val keyCode = native.keyCode
                // Never hijack Android system / volume / navigation hardware keys
                when (keyCode) {
                    AndroidKeyEvent.KEYCODE_BACK,
                    AndroidKeyEvent.KEYCODE_HOME,
                    AndroidKeyEvent.KEYCODE_VOLUME_UP,
                    AndroidKeyEvent.KEYCODE_VOLUME_DOWN,
                    AndroidKeyEvent.KEYCODE_VOLUME_MUTE,
                    AndroidKeyEvent.KEYCODE_POWER,
                    AndroidKeyEvent.KEYCODE_APP_SWITCH,
                    AndroidKeyEvent.KEYCODE_BRIGHTNESS_UP,
                    AndroidKeyEvent.KEYCODE_BRIGHTNESS_DOWN -> return@onPreviewKeyEvent false
                }

                val isDown = action == AndroidKeyEvent.ACTION_DOWN
                val swapMetaToCtrl = !peer.isMacOs() && swapMeta
                val isVirtualImeKey = native.deviceId == KeyCharacterMap.VIRTUAL_KEYBOARD ||
                    (InputDevice.getDevice(native.deviceId)?.isVirtual == true)

                // Always release a key that we intercepted on ACTION_DOWN so host keys never stick
                if (!isDown) {
                    val prevMapped = interceptedHardwareKeys.remove(keyCode)
                    if (prevMapped != null) {
                        val (vk, extBit) = prevMapped
                        val mods = buildHardwareKeyMods(
                            native = native,
                            vk = vk,
                            extBit = extBit,
                            isDown = false,
                            swapMetaToCtrl = swapMetaToCtrl,
                            stickyMask = activeStickyMask()
                        )
                        val releaseEv = listOf(
                            MoonlightInputEventDto(
                                kind = "keyboard",
                                vk = vk.toShort(),
                                down = false,
                                modifiers = mods
                            )
                        )
                        if (vk == 0x0D || vk == 0x08) {
                            inputDispatcher.sendTextOrderedEvents(releaseEv)
                        } else {
                            inputDispatcher.sendEvents(releaseEv)
                        }
                        if (!isModifierVk(vk)) {
                            consumeOneShotStickyModifiers()
                        }
                        return@onPreviewKeyEvent true
                    }
                    return@onPreviewKeyEvent false
                }

                if (showInputModal || !windowFocused) return@onPreviewKeyEvent false

                val mapped = mapAndroidKeyCodeToVk(
                    keyCode = keyCode,
                    capsLockAsEsc = capsAsEsc,
                    swapMetaToCtrl = swapMetaToCtrl
                ) ?: return@onPreviewKeyEvent false

                val (vk, extBit) = mapped
                val isModKey = isModifierVk(vk)
                val isSpecialPcKey = isSpecialPcKeyCode(keyCode, capsAsEsc)
                val nonShiftSticky = activeStickyMask() and MOD_SHIFT.inv()
                val hasChordModifier = native.isCtrlPressed ||
                    native.isAltPressed ||
                    native.isMetaPressed ||
                    nonShiftSticky != 0

                if (systemKeyboardActive) {
                    if (isVirtualImeKey) {
                        // Let soft IME BasicTextField handle normal text, Enter, and Backspace
                        if (!isSpecialPcKey && !hasChordModifier) {
                            return@onPreviewKeyEvent false
                        }
                        if ((keyCode == AndroidKeyEvent.KEYCODE_DEL || keyCode == AndroidKeyEvent.KEYCODE_ENTER) && !hasChordModifier) {
                            return@onPreviewKeyEvent false
                        }
                    } else {
                        // Physical keyboard while IME strip is open: let plain typing go through Android IME
                        // while cleanly intercepting special PC keys, modifiers, and Ctrl/Alt/Meta chords
                        if (!isSpecialPcKey && !isModKey && !hasChordModifier) {
                            return@onPreviewKeyEvent false
                        }
                    }
                } else {
                    if (isVirtualImeKey) {
                        return@onPreviewKeyEvent false
                    }
                }

                val sticky = activeStickyMask()
                val locked = lockedStickyMask()
                val mods = buildHardwareKeyMods(
                    native = native,
                    vk = vk,
                    extBit = extBit,
                    isDown = true,
                    swapMetaToCtrl = swapMetaToCtrl,
                    stickyMask = sticky
                )

                // If a one-shot virtual sticky modifier is latched when a hardware key is pressed, send full wrapped tap
                val oneShotOnly = (sticky and locked.inv())
                if (!isModKey && oneShotOnly != 0) {
                    sendKeyTap(vk, mods and sticky.inv())
                    return@onPreviewKeyEvent true
                }

                interceptedHardwareKeys[keyCode] = mapped
                val pressEv = listOf(
                    MoonlightInputEventDto(
                        kind = "keyboard",
                        vk = vk.toShort(),
                        down = true,
                        modifiers = mods
                    )
                )
                if (vk == 0x0D || vk == 0x08) {
                    inputDispatcher.sendTextOrderedEvents(pressEv)
                } else {
                    inputDispatcher.sendEvents(pressEv)
                }
                true
            }
    ) {
        // Composition-aware hidden native Android IME bridge (Gboard / Sogou / WeType / Baidu / Samsung / Voice / Emoji)
        BasicTextField(
            value = kbdFieldValue,
            onValueChange = { next ->
                val committed = when {
                    next.text.startsWith(" ") -> next.text.substring(1)
                    next.text.endsWith(" ") && next.text.length > 1 -> next.text.dropLast(1)
                    else -> next.text
                }

                // When a sticky modifier (e.g. Ctrl) is active, intercept a single ASCII key immediately
                // even if a Chinese Pinyin IME puts it into pre-edit composition (e.g. Ctrl+C in Pinyin mode)
                if (activeStickyMask() != 0 && committed.length == 1 && committed[0].code in 0x20..0x7E) {
                    sendTypedChar(committed[0])
                    kbdFieldValue = TextFieldValue(" ", TextRange(1))
                    return@BasicTextField
                }

                // Preserve IME Pinyin / CJK composing session until the user commits a candidate
                if (next.composition != null) {
                    kbdFieldValue = next
                    return@BasicTextField
                }

                if (next.text.isEmpty()) {
                    sendKeyTap(0x08)
                } else if (committed.isNotEmpty()) {
                    val hasNonAscii = committed.any { it.code > 0x7E }
                    if (hasNonAscii || (committed.length > 1 && activeStickyMask() == 0)) {
                        consumeOneShotStickyModifiers()
                        sendUnicodeTextViaSidecar(committed)
                    } else {
                        committed.forEach { sendTypedChar(it) }
                    }
                }
                kbdFieldValue = TextFieldValue(" ", TextRange(1))
            },
            singleLine = true,
            keyboardOptions = KeyboardOptions(
                capitalization = KeyboardCapitalization.None,
                autoCorrectEnabled = false,
                keyboardType = KeyboardType.Text,
                imeAction = ImeAction.Send
            ),
            keyboardActions = KeyboardActions(
                onSend = {
                    val pending = kbdFieldValue.text.removePrefix(" ")
                    kbdFieldValue = TextFieldValue(" ", TextRange(1))
                    if (pending.isNotEmpty()) {
                        val hasNonAscii = pending.any { it.code > 0x7E }
                        if (hasNonAscii) {
                            sendUnicodeTextViaSidecar(pending)
                        } else {
                            pending.forEach { sendTypedChar(it) }
                        }
                    }
                    sendKeyTap(0x0D)
                }
            ),
            modifier = Modifier
                .size(1.dp)
                .alpha(0f)
                .focusRequester(kbdFocusRequester)
        )

        // A split window keeps its status bar, whose symbols need the color of the app.
        val above = if (activity?.isInMultiWindowMode == true) 0 else safeInsets.getTop(density)
        if (pictureReady && above > 0) PictureTopStrip(primaryTexture, above.toFloat()) {
            val viewW = canvas.width() - pad.right * density.density
            val viewH = canvas.height() - pad.bottom * density.density
            val scale = zoom * minOf(viewW / effectiveStreamW, viewH / effectiveStreamH)
            val size = Size(effectiveStreamW * scale, effectiveStreamH * scale)
            PictureTop.place(Rect(Offset(canvas.left + (viewW - size.width) / 2f + panX, canvas.top + (viewH - size.height) / 2f + panY), size),
                canvas.left + viewW, near = density.density).takeIf { overview == null }
        }

        // Where the whole desktop lies in a view of this size right now. The keyboard, the pad and a
        // zoom move it over. Fingers and the mouse move it at once.
        fun shownPicture(view: Size): Rect {
            val scale = zoom * minOf(view.width / effectiveStreamW, view.height / effectiveStreamH)
            val halfW = effectiveStreamW * scale / 2f
            val halfH = effectiveStreamH * scale / 2f
            val middleX = canvas.left + view.width / 2f
            val middleY = canvas.top + view.height / 2f
            val (left, top, right, bottom) = glide.place(
                floatArrayOf(middleX + panX - halfW, middleY + panY - halfH, middleX + panX + halfW, middleY + panY + halfH),
                on = listOf(effectiveStreamW, effectiveStreamH, rootSizePx))
            return Rect(left, top, right, bottom).translate(-canvas.left.toFloat(), -canvas.top.toFloat())
        }

        AndroidView(
            factory = { ctx ->
                TextureView(ctx).apply {
                    isOpaque = true
                    primaryTexture = this
                    surfaceTextureListener = object : TextureView.SurfaceTextureListener {
                        private var activeSurface: Surface? = null

                        override fun onSurfaceTextureAvailable(
                            surfaceTexture: SurfaceTexture,
                            width: Int,
                            height: Int
                        ) {
                            surfaceSize = width.toFloat().coerceAtLeast(1f) to height.toFloat().coerceAtLeast(1f)
                            NativeCore.touchSetViewport(
                                touchHandle,
                                surfaceSize.first,
                                surfaceSize.second,
                                latestStreamSize.first,
                                latestStreamSize.second,
                                surfaceSize.first,
                                surfaceSize.second
                            )
                            val surface = Surface(surfaceTexture)
                            activeSurface = surface
                            videoDecoder.attachSurface(surface)
                        }

                        override fun onSurfaceTextureSizeChanged(
                            surfaceTexture: SurfaceTexture,
                            width: Int,
                            height: Int
                        ) {
                            surfaceSize = width.toFloat().coerceAtLeast(1f) to height.toFloat().coerceAtLeast(1f)
                            NativeCore.touchSetViewport(
                                touchHandle,
                                surfaceSize.first,
                                surfaceSize.second,
                                latestStreamSize.first,
                                latestStreamSize.second,
                                surfaceSize.first,
                                surfaceSize.second
                            )
                        }

                        override fun onSurfaceTextureDestroyed(surfaceTexture: SurfaceTexture): Boolean {
                            videoDecoder.detachSurface()
                            activeSurface?.release()
                            activeSurface = null
                            return true
                        }

                        override fun onSurfaceTextureUpdated(surfaceTexture: SurfaceTexture) = videoDecoder.textureUpdated()
                    }
                }
            },
            modifier = placed(canvas).absolutePadding(right = pad.right.dp, bottom = pad.bottom.dp).pictureFilter()
                .graphicsLayer {
                    val at = shownPicture(size)
                    scaleX = at.width / size.width.coerceAtLeast(1f)
                    scaleY = at.height / size.height.coerceAtLeast(1f)
                    translationX = at.center.x - size.width / 2f
                    translationY = at.center.y - size.height / 2f
                }
        )

        // Untransformed raw touch, 3-finger quick-tap & external mouse/trackpad overlay
        val externalScrollBezelPx by rememberUpdatedState(
            if (options.touchMode == TouchControlMode.FULL_TRACKPAD) {
                with(density) { (dock.rightScroll?.width ?: 0f).dp.toPx() }
            } else {
                0f
            }
        )
        AndroidView(
            factory = { ctx ->
                TouchSurface(ctx, android.view.View(ctx).apply {
                    touchOverlayView = this
                    var heldMouseButtons = 0
                    var swallowingPanelDismiss = false

                    var gestureStartMs = 0L
                    var maxPointersInGesture = 0
                    var threeFingerCandidate = false
                    var threeFingerMoved = false
                    val threeFingerDownPos = HashMap<Int, Pair<Float, Float>>()
                    val threeFingerSlopPx = ctx.resources.displayMetrics.density * 24f

                    fun mapAndroidMouseButton(androidButton: Int): Int? = when (androidButton) {
                        MotionEvent.BUTTON_PRIMARY -> BUTTON_LEFT
                        MotionEvent.BUTTON_SECONDARY -> BUTTON_RIGHT
                        MotionEvent.BUTTON_TERTIARY -> BUTTON_MIDDLE
                        MotionEvent.BUTTON_BACK -> 4
                        MotionEvent.BUTTON_FORWARD -> 5
                        else -> null
                    }

                    fun resetLocalTouchState(sendMouseReleases: Boolean) {
                        fingers[0] = 0
                        if (sendMouseReleases && heldMouseButtons != 0) {
                            val trackedButtons = intArrayOf(
                                MotionEvent.BUTTON_PRIMARY,
                                MotionEvent.BUTTON_SECONDARY,
                                MotionEvent.BUTTON_TERTIARY,
                                MotionEvent.BUTTON_BACK,
                                MotionEvent.BUTTON_FORWARD
                            )
                            val relEvs = mutableListOf<MoonlightInputEventDto>()
                            for (androidBtn in trackedButtons) {
                                if ((heldMouseButtons and androidBtn) != 0) {
                                    val mlBtn = mapAndroidMouseButton(androidBtn) ?: continue
                                    relEvs.add(
                                        MoonlightInputEventDto(
                                            kind = "mouse_button",
                                            action = BUTTON_ACTION_RELEASE,
                                            button = mlBtn
                                        )
                                    )
                                }
                            }
                            if (relEvs.isNotEmpty()) {
                                inputDispatcher.sendReleaseEvents(relEvs)
                            }
                        }
                        heldMouseButtons = 0
                        swallowingPanelDismiss = false
                        gestureStartMs = 0L
                        maxPointersInGesture = 0
                        threeFingerCandidate = false
                        threeFingerMoved = false
                        threeFingerDownPos.clear()
                    }
                    resetTouchOverlayState = { resetLocalTouchState(sendMouseReleases = true) }

                    fun buildMouseAbsEvent(v: android.view.View, x: Float, y: Float): MoonlightInputEventDto {
                        val vw = (v.width - rightInsetPx).toFloat().coerceAtLeast(1f)
                        val vh = (v.height - padInsetPx).toFloat().coerceAtLeast(1f)
                        val (sw, sh) = latestStreamSize
                        val (sx, sy) = viewToStreamCoords(
                            viewX = x,
                            viewY = y,
                            viewW = vw,
                            viewH = vh,
                            streamW = sw,
                            streamH = sh,
                            curZoom = latestZoom,
                            curPanX = latestPanX,
                            curPanY = latestPanY
                        )
                        return MoonlightInputEventDto(
                            kind = "mouse_move_abs",
                            x = sx,
                            y = sy,
                            ref_w = sw.toShort(),
                            ref_h = sh.toShort()
                        )
                    }

                    setOnGenericMotionListener { v, event ->
                        if (!inputDispatcher.enabled) {
                            resetLocalTouchState(sendMouseReleases = false)
                            if (event.actionMasked == MotionEvent.ACTION_BUTTON_PRESS && panel != null) {
                                panel = null
                                return@setOnGenericMotionListener true
                            }
                            return@setOnGenericMotionListener false
                        }
                        val isPointerSource = event.isFromSource(InputDevice.SOURCE_MOUSE) ||
                            event.isFromSource(InputDevice.SOURCE_TOUCHPAD) ||
                            event.isFromSource(InputDevice.SOURCE_CLASS_POINTER)
                        if (!isPointerSource) return@setOnGenericMotionListener false

                        when (event.actionMasked) {
                            MotionEvent.ACTION_HOVER_MOVE,
                            MotionEvent.ACTION_HOVER_ENTER -> {
                                inputDispatcher.sendEvents(listOf(buildMouseAbsEvent(v, event.x, event.y)))
                                true
                            }
                            MotionEvent.ACTION_SCROLL -> {
                                val vScroll = event.getAxisValue(MotionEvent.AXIS_VSCROLL)
                                val hScroll = event.getAxisValue(MotionEvent.AXIS_HSCROLL)
                                val dv = round(vScroll * 120f).toInt()
                                    .coerceIn(Short.MIN_VALUE.toInt(), Short.MAX_VALUE.toInt())
                                    .toShort()
                                val dh = round(hScroll * 120f).toInt()
                                    .coerceIn(Short.MIN_VALUE.toInt(), Short.MAX_VALUE.toInt())
                                    .toShort()
                                if (dv.toInt() != 0 || dh.toInt() != 0) {
                                    inputDispatcher.sendEvents(
                                        listOf(
                                            MoonlightInputEventDto(
                                                kind = "high_res_scroll",
                                                delta_v = dv,
                                                delta_h = dh
                                            )
                                        )
                                    )
                                }
                                true
                            }
                            MotionEvent.ACTION_BUTTON_PRESS -> {
                                if (panel != null) {
                                    panel = null
                                    return@setOnGenericMotionListener true
                                }
                                val actBtn = event.actionButton
                                val mlBtn = mapAndroidMouseButton(actBtn)
                                if (mlBtn != null) {
                                    val evs = mutableListOf(buildMouseAbsEvent(v, event.x, event.y))
                                    if ((heldMouseButtons and actBtn) == 0) {
                                        heldMouseButtons = heldMouseButtons or actBtn
                                        evs.add(
                                            MoonlightInputEventDto(
                                                kind = "mouse_button",
                                                action = BUTTON_ACTION_PRESS,
                                                button = mlBtn
                                            )
                                        )
                                    }
                                    inputDispatcher.sendEvents(evs)
                                    true
                                } else {
                                    false
                                }
                            }
                            MotionEvent.ACTION_BUTTON_RELEASE -> {
                                val actBtn = event.actionButton
                                val mlBtn = mapAndroidMouseButton(actBtn)
                                if (mlBtn != null) {
                                    if ((heldMouseButtons and actBtn) != 0) {
                                        heldMouseButtons = heldMouseButtons and actBtn.inv()
                                        inputDispatcher.sendEvents(
                                            listOf(
                                                MoonlightInputEventDto(
                                                    kind = "mouse_button",
                                                    action = BUTTON_ACTION_RELEASE,
                                                    button = mlBtn
                                                )
                                            )
                                        )
                                    }
                                    true
                                } else {
                                    false
                                }
                            }
                            else -> false
                        }
                    }

                    setOnTouchListener { v, event ->
                        if (!inputDispatcher.enabled) {
                            resetLocalTouchState(sendMouseReleases = false)
                            if (event.actionMasked == MotionEvent.ACTION_DOWN && panel != null) {
                                panel = null
                            }
                            return@setOnTouchListener false
                        }
                        val touchAction = event.actionMasked
                        fingers[0] = if (touchAction == MotionEvent.ACTION_UP || touchAction == MotionEvent.ACTION_CANCEL) 0 else event.pointerCount
                        if (touchAction == MotionEvent.ACTION_DOWN) momentum.beginTouch()
                        if (touchAction == MotionEvent.ACTION_DOWN) {
                            copyAt = null
                            if (panel != null) {
                                swallowingPanelDismiss = true
                                panel = null
                                return@setOnTouchListener true
                            }
                            swallowingPanelDismiss = false
                        }
                        if (swallowingPanelDismiss) {
                            if (touchAction == MotionEvent.ACTION_UP || touchAction == MotionEvent.ACTION_CANCEL) {
                                swallowingPanelDismiss = false
                            }
                            return@setOnTouchListener true
                        }
                        val vw = (v.width - rightInsetPx).toFloat().coerceAtLeast(1f)
                        val vh = (v.height - padInsetPx).toFloat().coerceAtLeast(1f)
                        if (surfaceSize.first != vw || surfaceSize.second != vh) {
                            surfaceSize = vw to vh
                        }

                        // External Bluetooth / USB mouse clicks & drags bypass finger gesture translator
                        val isExternalMouse = event.isFromSource(InputDevice.SOURCE_MOUSE) ||
                            event.isFromSource(InputDevice.SOURCE_MOUSE_RELATIVE) ||
                            (event.pointerCount > 0 && event.getToolType(0) == MotionEvent.TOOL_TYPE_MOUSE)
                        if (isExternalMouse) {
                            val evs = mutableListOf(buildMouseAbsEvent(v, event.x, event.y))
                            val actionMasked = event.actionMasked
                            val isEnding = actionMasked == MotionEvent.ACTION_UP ||
                                actionMasked == MotionEvent.ACTION_CANCEL
                            val desiredButtons = when {
                                isEnding -> 0
                                actionMasked == MotionEvent.ACTION_MOVE ->
                                    if (event.buttonState != 0) event.buttonState else heldMouseButtons
                                event.buttonState != 0 -> event.buttonState
                                actionMasked == MotionEvent.ACTION_DOWN -> MotionEvent.BUTTON_PRIMARY
                                else -> heldMouseButtons
                            }
                            val trackedButtons = intArrayOf(
                                MotionEvent.BUTTON_PRIMARY,
                                MotionEvent.BUTTON_SECONDARY,
                                MotionEvent.BUTTON_TERTIARY,
                                MotionEvent.BUTTON_BACK,
                                MotionEvent.BUTTON_FORWARD
                            )
                            for (androidBtn in trackedButtons) {
                                val mlBtn = mapAndroidMouseButton(androidBtn) ?: continue
                                val wasDown = (heldMouseButtons and androidBtn) != 0
                                val nowDown = (desiredButtons and androidBtn) != 0
                                if (nowDown && !wasDown) {
                                    heldMouseButtons = heldMouseButtons or androidBtn
                                    evs.add(
                                        MoonlightInputEventDto(
                                            kind = "mouse_button",
                                            action = BUTTON_ACTION_PRESS,
                                            button = mlBtn
                                        )
                                    )
                                } else if (!nowDown && wasDown) {
                                    heldMouseButtons = heldMouseButtons and androidBtn.inv()
                                    evs.add(
                                        MoonlightInputEventDto(
                                            kind = "mouse_button",
                                            action = BUTTON_ACTION_RELEASE,
                                            button = mlBtn
                                        )
                                    )
                                }
                            }
                            inputDispatcher.sendEvents(evs)
                            return@setOnTouchListener true
                        }

                        NativeCore.touchSetViewport(
                            touchHandle,
                            vw,
                            vh,
                            latestStreamSize.first,
                            latestStreamSize.second,
                            v.width.toFloat() + externalScrollBezelPx,
                            (v.height - padEndPx).toFloat()
                        )

                        val actionMasked = event.actionMasked
                        val actionIndex = event.actionIndex

                        // 3-finger quick tap (within 300ms, minimal movement) toggles native Android keyboard
                        when (actionMasked) {
                            MotionEvent.ACTION_DOWN -> {
                                gestureStartMs = event.eventTime
                                maxPointersInGesture = 1
                                threeFingerCandidate = false
                                threeFingerMoved = false
                                threeFingerDownPos.clear()
                                threeFingerDownPos[event.getPointerId(0)] = event.getX(0) to event.getY(0)
                            }
                            MotionEvent.ACTION_POINTER_DOWN -> {
                                val pid = event.getPointerId(actionIndex)
                                threeFingerDownPos[pid] = event.getX(actionIndex) to event.getY(actionIndex)
                                if (event.pointerCount > maxPointersInGesture) {
                                    maxPointersInGesture = event.pointerCount
                                }
                                if (event.pointerCount == 3 && maxPointersInGesture == 3) {
                                    threeFingerCandidate = !inputDispatcher.leftHeld
                                    for (i in 0 until event.pointerCount) {
                                        threeFingerDownPos[event.getPointerId(i)] = event.getX(i) to event.getY(i)
                                    }
                                    // Preserve all three contacts. Rust freezes the drag
                                    // owner and transforms the viewport with the other two.
                                } else if (event.pointerCount > 3) {
                                    threeFingerCandidate = false
                                }
                            }
                            MotionEvent.ACTION_MOVE -> {
                                if (maxPointersInGesture >= 3) {
                                    if (threeFingerCandidate && !threeFingerMoved) {
                                        for (i in 0 until event.pointerCount) {
                                            val start = threeFingerDownPos[event.getPointerId(i)] ?: continue
                                            val dist = hypot(
                                                event.getX(i) - start.first,
                                                event.getY(i) - start.second
                                            )
                                            if (dist > threeFingerSlopPx) {
                                                threeFingerMoved = true
                                                break
                                            }
                                        }
                                    }
                                }
                            }
                            MotionEvent.ACTION_UP -> {
                                if (maxPointersInGesture >= 3) {
                                    val elapsed = event.eventTime - gestureStartMs
                                    if (threeFingerCandidate && !threeFingerMoved && elapsed <= 300L) {
                                        v.performHapticFeedback(HapticFeedbackConstants.KEYBOARD_TAP)
                                        latestToggleSystemKeyboard()
                                    }
                                    maxPointersInGesture = 0
                                    threeFingerCandidate = false
                                    threeFingerMoved = false
                                    threeFingerDownPos.clear()
                                }
                            }
                            MotionEvent.ACTION_CANCEL -> {
                                maxPointersInGesture = 0
                                threeFingerCandidate = false
                                threeFingerMoved = false
                                threeFingerDownPos.clear()
                            }
                        }

                        val scale = density.density
                        val decoded = readFingers(event, brake = momentum.brakeOnly(event)) { x, y ->
                            latestPad.place(x / scale, y / scale, v.width / scale, v.height / scale)
                        }
                        val light = NativeCore.touchState(touchHandle)
                        momentum.observe(event, decoded, holding = light and 1 != 0, strip = light and 4 != 0)
                        val lifted = event.actionMasked == MotionEvent.ACTION_UP || event.actionMasked == MotionEvent.ACTION_CANCEL
                        stripInUse = momentum.pageOnly && !lifted && event.pointerCount == 1 &&
                            (stripInUse || decoded.any { it.kind == "high_res_scroll" })
                        if (light and 4 != 0 || stripInUse) {
                            stripY = event.getY(0)
                        }
                        lastFinger[0] = event.getX(0)
                        lastFinger[1] = event.getY(0)
                        applyFingers(decoded)
                        true
                    }
                }).apply {
                    onKey = { event, dx, dy ->
                        if (inputDispatcher.enabled) {
                            when (event.actionMasked) {
                                MotionEvent.ACTION_DOWN -> {
                                    copyAt = null
                                    leftKeyTouch = Offset(event.x, event.y)
                                    tutorialLeftClickToken += 1
                                }
                                MotionEvent.ACTION_MOVE -> leftKeyTouch = Offset(event.x, event.y)
                            }
                            applyFingers(readFingers(event, dx, dy) { _, _ -> PadPlace.SIDE_LEFT_KEY })
                        }
                    }
                    onRightKey = { event, dx, dy ->
                        if (inputDispatcher.enabled) {
                            when (event.actionMasked) {
                                MotionEvent.ACTION_DOWN -> {
                                    copyAt = null
                                    rightKeyTouch = Offset(event.x, event.y)
                                    tutorialRightClickToken += 1
                                }
                                MotionEvent.ACTION_MOVE -> rightKeyTouch = Offset(event.x, event.y)
                            }
                            applyFingers(readFingers(event, dx, dy) { _, _ -> PadPlace.SIDE_RIGHT_KEY })
                        }
                    }
                    onScrollStrip = { event, dx, dy ->
                        if (inputDispatcher.enabled) {
                            if (event.actionMasked == MotionEvent.ACTION_DOWN) {
                                copyAt = null
                                momentum.beginTouch()
                            }
                            val lifted = event.actionMasked == MotionEvent.ACTION_UP || event.actionMasked == MotionEvent.ACTION_CANCEL
                            if (!lifted) {
                                stripY = event.y
                                rightScrollTouch = Offset(event.x, event.y)
                                if (event.actionMasked == MotionEvent.ACTION_MOVE) tutorialScrollToken += 1
                            }
                            val decoded = readFingers(event, dx, dy, brake = momentum.brakeOnly(event)) { _, _ -> PadPlace.STRIP }
                            val light = NativeCore.touchState(touchHandle)
                            momentum.observe(event, decoded, holding = light and 1 != 0, strip = true)
                            stripInUse = !lifted && (light and 4 != 0 || decoded.any { it.kind == "high_res_scroll" })
                            applyFingers(decoded)
                        }
                    }
                }
            },
            update = { surface ->
                val ready = pictureReady && streamGeneration != 0L
                val keyRect = dock.leftKey?.takeIf { controlsReady }?.toPixels(density.density) ?: android.graphics.Rect()
                val rightKeyRect = dock.rightKey?.takeIf { controlsReady }?.toPixels(density.density) ?: android.graphics.Rect()
                val scrollRect = dock.rightScroll?.takeIf { controlsReady }?.toPixels(density.density) ?: android.graphics.Rect()
                surface.place(canvas, keyRect, rightKeyRect, scrollRect)
            },
            modifier = Modifier.fillMaxSize()
        )

        if (controlsReady) {
            val cardLight = if (options.touchMode == TouchControlMode.TRACKPAD_RELATIVE && stripInUse) (padLight or 4) else padLight
            TrackpadControls(
                pad, landscape, cardLight, stripY, ::clickKey,
                backdrop = backdrop,
                onAnchor = { key, coords -> recordAnchor(key, coords) },
                modifier = placed(canvas)
            )
            if (options.touchMode == TouchControlMode.FULL_TRACKPAD && dock.rightScroll == null) {
                ScrollHint(stripInUse, stripY, placed(canvas))
            }
            dock.leftKey?.let {
                SideMouseKeyGlow(
                    down = padLight and 1 != 0,
                    touchPoint = leftKeyTouch,
                    isUpperHalf = true,
                    button = BUTTON_LEFT,
                    label = stringResource(R.string.mobile_key_left),
                    backdrop = backdrop,
                    click = ::clickKey,
                    modifier = placed(it)
                )
            }
            dock.rightKey?.let {
                SideMouseKeyGlow(
                    down = padLight and 2 != 0,
                    touchPoint = rightKeyTouch,
                    isUpperHalf = false,
                    button = BUTTON_RIGHT,
                    label = words("右键", "Right"),
                    backdrop = backdrop,
                    click = ::clickKey,
                    modifier = placed(it)
                )
            }
            val bezelScrollInUse = (padLight and 4 != 0 || stripInUse) &&
                options.touchMode != TouchControlMode.TRACKPAD_RELATIVE
            dock.rightScroll?.let { RightScrollBezelGlow(bezelScrollInUse, rightScrollTouch, stripY, backdrop, placed(it)) }
        }

        val failed = streamStatus?.stage == "error" || streamStatus?.stage == "stopped"
        LaunchedEffect(pictureReady, trace) {
            if (pictureReady && trace.backdrop != null) {
                delay(240)
                trace.backdrop = null
            }
        }
        AnimatedVisibility(
            visible = !failed && !reconnecting && !pictureReady,
            enter = androidx.compose.animation.EnterTransition.None,
            exit = if (pictureReady) fadeOut(tween(240)) else androidx.compose.animation.ExitTransition.None
        ) {
            ConnectionTimeline(trace, if (liveLinkMode == "guest") "" else liveLinkBadge)
        }
        if (reconnecting) ReconnectingBar(cancel = { reconnectCancelled = true })
        else if (failed) StreamEnded(streamStatus, retry = { reconnectCancelled = false; retryToken++ },
            terminal = { showTerminal = true }, back = onDisconnect)

        if (controlsReady && peer.isWindows() && streamStatus?.desktopState == "lock_screen") {
            val clearSpanDp = with(density) { rootSizePx.width.toDp().value } - 212f
            val estUnlockDp = 162f * density.fontScale.coerceAtLeast(1f)
            val topShift = if (!landscape && (canShowAllDisplays || micActive) && clearSpanDp < estUnlockDp) 62.dp else 8.dp
            Box(Modifier.align(AbsoluteAlignment.TopLeft).absolutePadding(left = with(density) { canvas.left.toDp() }, right = with(density) { (rootSizePx.width.toFloat() - canvas.right).coerceAtLeast(0f).toDp() }).fillMaxWidth().padding(top = topShift),
                contentAlignment = Alignment.TopCenter) {
                Row(Modifier.remoteSurface(CircleShape).clickable(role = Role.Button) { unlock(askAgain = false) }
                    .heightIn(min = 48.dp).padding(horizontal = 18.dp),
                    verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    Icon(Icons.Outlined.LockOpen, null, Modifier.size(18.dp), tint = MaterialTheme.colorScheme.onSurface)
                    Text(words("解锁电脑", "Unlock computer"), style = MaterialTheme.typography.labelLarge, color = MaterialTheme.colorScheme.onSurface)
                }
            }
        }
        copyAt?.takeIf { controlsReady && panel == null }?.let { finger ->
            CopyButton(finger, canvas, Modifier.align(AbsoluteAlignment.TopLeft)) { copyAt = null; copySelection() }
        }

        AnimatedVisibility(
            visible = keyboardVisible,
            enter = fadeIn(tween(140)) + slideInVertically(tween(160)) { it / 2 },
            exit = fadeOut(tween(120)) + slideOutVertically(tween(140)) { it / 2 },
            modifier = Modifier
                .align(AbsoluteAlignment.BottomRight)
                .windowInsetsPadding(WindowInsets.displayCutout.only(if (keysBeside) WindowInsetsSides.Right else WindowInsetsSides.Horizontal))
                .width(with(density) { keysWidth.toDp() })
                .navigationBarsPadding()
                .imePadding()
        ) {
            KeyboardBar(
                mac = peer.isMacOs(), sticky = sticky,
                composing = kbdFieldValue.takeIf { it.composition != null }?.text?.removePrefix(" ")?.ifEmpty { null },
                press = { vk, modifiers -> sendKeyTap(vk, modifiers) }, copy = { copySelection() }, paste = { paste() },
                hide = { systemKeyboardActive = false }, tapSticky = { tapSticky(it) },
                holdSticky = { setSticky(it, if (sticky[it] == StickyState.LOCKED) StickyState.OFF else StickyState.LOCKED) },
                maxHeightDp = run {
                    val aboveImeDp = aboveIme / density.density
                    if (keysBeside) aboveImeDp.coerceAtLeast(40f)
                    else (aboveImeDp - 58f).coerceAtLeast(52f).coerceAtMost(aboveImeDp.coerceAtLeast(40f))
                },
                modifier = Modifier.onSizeChanged { accessoryHeightPx = it.height }
            )
        }

        if (!showTerminal && rootSizePx != IntSize.Zero) {
            if (micActive && panel == null) {
                val red = Color(0xFFDB3630)
                val micDesc = words("关闭远程麦克风", "Stop remote microphone")
                val micBadgeModifier = if (landscape) {
                    val minYPx = with(density) { 26.dp.toPx() }
                    val maxYPx = (rootSizePx.height - minYPx).coerceAtLeast(minYPx)
                    val spanPx = (maxYPx - minYPx).coerceAtLeast(1f)
                    val baseYPx = minYPx + spanPx * micLandscapeYFraction
                    val clampedDeltaPx = (baseYPx + micDragDeltaPx).coerceIn(minYPx, maxYPx) - baseYPx
                    val yDp = (baseYPx + clampedDeltaPx) / density.density
                    val micHitDp = 44f
                    val cutout = dock.cutoutRect
                    val nearLeftHousing = cutout != null && cutout.left < (rootSizePx.width / density.density) * 0.5f &&
                        (yDp + micHitDp * 0.5f) >= cutout.top && (yDp - micHitDp * 0.5f) <= cutout.bottom
                    val leftInsetDp = when {
                        nearLeftHousing && cutout != null -> cutout.right + 4f
                        dock.leftBezel >= 44f -> maxOf(4f, (dock.leftBezel - micHitDp) / 2f)
                        else -> 8f
                    }
                    val micSizeDp = 36f
                    val micHalfDp = micSizeDp * 0.5f
                    val rootWDp = rootSizePx.width / density.density
                    val minYDp = minYPx / density.density
                    val maxYDp = maxYPx / density.density
                    val allObstacles = listOfNotNull(dock.rotateKey, dock.keyboardKey, dock.bar, dock.fold, dock.allDisplays, dock.cutoutRect)
                    fun micClearAt(lx: Float, cy: Float): Boolean {
                        if (lx < 4f || lx + micSizeDp > rootWDp - 4f) return false
                        val r = Rect(lx, cy - micHalfDp, lx + micSizeDp, cy + micHalfDp)
                        return allObstacles.none { it.overlaps(r) }
                    }
                    fun bestYForColumn(lx: Float): Float? {
                        if (micClearAt(lx, yDp)) return yDp
                        val colObs = allObstacles.filter { it.left < lx + micSizeDp + 2f && it.right > lx - 2f }
                        val edgeCandidates = colObs.flatMap { obs ->
                            listOf(
                                obs.bottom + 4f + micHalfDp,
                                obs.top - 4f - micHalfDp,
                                obs.bottom + 0.5f + micHalfDp,
                                obs.top - 0.5f - micHalfDp
                            )
                        }.filter { it in minYDp..maxYDp && micClearAt(lx, it) }
                        if (edgeCandidates.isNotEmpty()) return edgeCandidates.minByOrNull { abs(it - yDp) }
                        val grid = generateSequence(minYDp) { it + 4f }.takeWhile { it <= maxYDp }.toList()
                        return grid.filter { micClearAt(lx, it) }.minByOrNull { abs(it - yDp) }
                    }
                    val innerLeftDp = maxOf(
                        dock.leftBezel,
                        allObstacles.filter { it.left < dock.leftBezel + 4f }.maxOfOrNull { it.right } ?: dock.leftBezel
                    ) + 4f
                    val pastKeyboardDp = dock.keyboardKey?.takeIf { it.left < rootWDp * 0.5f }?.right?.plus(4f) ?: innerLeftDp
                    val columns = listOf(leftInsetDp, innerLeftDp, pastKeyboardDp, dock.canvas.left + 8f).distinct()
                    val placement = columns.firstNotNullOfOrNull { lx -> bestYForColumn(lx)?.let { lx to it } }
                    val resolvedLeftDp = placement?.first ?: pastKeyboardDp
                    val resolvedYDp = placement?.second ?: yDp
                    Modifier
                        .align(AbsoluteAlignment.TopLeft)
                        .zIndex(25f)
                        .absolutePadding(left = resolvedLeftDp.dp)
                        .offset { IntOffset(0, ((resolvedYDp - micHalfDp) * density.density).toInt()) }
                        .pointerInput(rootSizePx.height) {
                            detectVerticalDragGestures(
                                onDragEnd = {
                                    val finalY = (minYPx + spanPx * micLandscapeYFraction + micDragDeltaPx)
                                        .coerceIn(minYPx, maxYPx)
                                    micLandscapeYFraction = ((finalY - minYPx) / spanPx).coerceIn(0f, 1f)
                                    micDragDeltaPx = 0f
                                    prefs.edit().putFloat("remote.mic.landscape_v2_y", micLandscapeYFraction).apply()
                                },
                                onDragCancel = { micDragDeltaPx = 0f },
                                onVerticalDrag = { change, dragAmount ->
                                    change.consume()
                                    micDragDeltaPx += dragAmount
                                }
                            )
                        }
                } else {
                    Modifier
                        .align(AbsoluteAlignment.TopRight)
                        .statusBarsPadding()
                        .absolutePadding(top = 8.dp, right = 10.dp)
                }
                Box(
                    modifier = micBadgeModifier
                        .size(36.dp)
                        .clickable(enabled = !micBusy, role = Role.Button) { toggleMicrophone() }
                        .semantics { contentDescription = micDesc },
                    contentAlignment = Alignment.Center
                ) {
                    Box(
                        modifier = Modifier
                            .size(28.dp)
                            .remoteSurface(CircleShape),
                        contentAlignment = Alignment.Center
                    ) {
                        Icon(Icons.Outlined.Mic, contentDescription = null, tint = red, modifier = Modifier.size(13.dp))
                        Box(
                            Modifier
                                .align(Alignment.TopEnd)
                                .offset(x = (-1).dp, y = 1.dp)
                                .size(5.dp)
                                .graphicsLayer {
                                    val s = 1f + micLevel * 0.45f
                                    scaleX = s
                                    scaleY = s
                                }
                                .clip(CircleShape)
                                .background(red)
                        )
                    }
                }
            }
            val allDisplaysRect = if (overview == null) dock.allDisplays else null
            allDisplaysRect?.let { all ->
                val label = words("全部显示器", "All displays")
                Box(
                    modifier = Modifier
                        .align(AbsoluteAlignment.TopLeft)
                        .absoluteOffset(x = all.left.dp, y = all.top.dp)
                        .size(all.width.dp, all.height.dp)
                        .zIndex(20f)
                        .onGloballyPositioned { recordAnchor("dock.allDisplays", it) }
                        .remoteSurface(RoundedCornerShape(50))
                        .clickable(role = Role.Button) {
                            rootView.performHapticFeedback(HapticFeedbackConstants.KEYBOARD_TAP)
                            releaseTouches()
                            panel = null
                            scope.launch {
                                val fresh = withContext(Dispatchers.IO) {
                                    runCatching {
                                        NativeCore.json.decodeFromString(
                                            CoreDisplaysSnapshotResp.serializer(),
                                            NativeCore.coreGetDisplays()
                                        )
                                    }.getOrNull()
                                }?.takeIf { it.ok }
                                if (fresh != null) displaySnapshot = fresh
                                val snap = fresh ?: displaySnapshot
                                if (snap != null && snap.visibleDisplays.size > 1) {
                                    overview = OverviewStage(snap)
                                }
                            }
                        }
                        .semantics { contentDescription = label },
                    contentAlignment = Alignment.Center
                ) {
                    Icon(
                        Icons.Outlined.GridView,
                        contentDescription = null,
                        tint = MaterialTheme.colorScheme.onSurface,
                        modifier = Modifier.size(20.dp)
                    )
                }
            }
            if (landscape && pictureReady && panel == null && overview == null) {
                dock.rotateKey?.let { rot ->
                    val label = words("旋转", "Rotate")
                    val rotX by animateDpAsState(
                        targetValue = rot.left.dp,
                        animationSpec = spring(dampingRatio = 0.78f, stiffness = Spring.StiffnessMediumLow),
                        label = "rotateX"
                    )
                    val rotY by animateDpAsState(
                        targetValue = rot.top.dp,
                        animationSpec = spring(dampingRatio = 0.78f, stiffness = Spring.StiffnessMediumLow),
                        label = "rotateY"
                    )
                    Box(
                        modifier = Modifier
                            .align(AbsoluteAlignment.TopLeft)
                            .absoluteOffset(x = rotX, y = rotY)
                            .size(rot.width.dp, rot.height.dp)
                            .zIndex(20f)
                            .onGloballyPositioned { recordAnchor("dock.rotate", it) }
                            .remoteSurface(CircleShape)
                            .clickable(role = Role.Button) {
                                rootView.performHapticFeedback(HapticFeedbackConstants.KEYBOARD_TAP)
                                rotate()
                            }
                            .semantics { contentDescription = label },
                        contentAlignment = Alignment.Center
                    ) {
                        Icon(
                            Icons.AutoMirrored.Outlined.RotateRight,
                            contentDescription = null,
                            tint = MaterialTheme.colorScheme.onSurface,
                            modifier = Modifier.size(20.dp).offset(x = (-0.5).dp, y = (-0.5).dp)
                        )
                    }
                }
                dock.keyboardKey?.let { kb ->
                    val label = words("键盘", "Keyboard")
                    val kbX by animateDpAsState(
                        targetValue = kb.left.dp,
                        animationSpec = spring(dampingRatio = 0.78f, stiffness = Spring.StiffnessMediumLow),
                        label = "keyboardX"
                    )
                    val kbY by animateDpAsState(
                        targetValue = kb.top.dp,
                        animationSpec = spring(dampingRatio = 0.78f, stiffness = Spring.StiffnessMediumLow),
                        label = "keyboardY"
                    )
                    Box(
                        modifier = Modifier
                            .align(AbsoluteAlignment.TopLeft)
                            .absoluteOffset(x = kbX, y = kbY)
                            .size(kb.width.dp, kb.height.dp)
                            .zIndex(20f)
                            .onGloballyPositioned { recordAnchor("dock.keyboard", it) }
                            .remoteSurface(CircleShape)
                            .clickable(role = Role.Button) {
                                rootView.performHapticFeedback(HapticFeedbackConstants.KEYBOARD_TAP)
                                latestToggleSystemKeyboard()
                            }
                            .semantics { contentDescription = label },
                        contentAlignment = Alignment.Center
                    ) {
                        Icon(
                            Icons.Outlined.Keyboard,
                            contentDescription = null,
                            tint = MaterialTheme.colorScheme.onSurface,
                            modifier = Modifier.size(20.dp)
                        )
                    }
                }
            }
            val expandedDock = dockFor(
                folded = false,
                typing = keyboardVisible,
                showAllDisplays = canShowAllDisplays && panel == null && !keyboardVisible,
                avoidTopTrailing = !landscape && micActive
            )
            if (overview == null) StreamControls(
                dock = dock,
                expandedDock = expandedDock,
                avoidRects = listOfNotNull(allDisplaysRect, dock.rotateKey),
                rootSizePx = rootSizePx,
                bottomDp = indicator,
                landscape = landscape,
                ready = controlsReady,
                folded = dockFolded,
                orbDragX = dockOrbDragX,
                orbDragY = dockOrbDragY,
                orbDragging = dockOrbDragging,
                onOrbDragStart = { dockOrbDragging = true },
                onOrbDrag = { dx, dy ->
                    dockOrbDragX += dx
                    dockOrbDragY += dy
                },
                onOrbDragEnd = { fx, fy ->
                    dockOrbXFraction = fx
                    dockOrbYFraction = fy
                    dockOrbDragX = 0f
                    dockOrbDragY = 0f
                    dockOrbDragging = false
                    prefs.edit()
                        .putFloat("remote.dock.orb.v2.x", fx)
                        .putFloat("remote.dock.orb.v2.y", fy)
                        .apply()
                },
                onOrbDragCancel = {
                    dockOrbDragX = 0f
                    dockOrbDragY = 0f
                    dockOrbDragging = false
                },
                panel = panel,
                choose = { next ->
                    releaseTouches()
                    if (next == StreamPanel.CONTROLS) {
                        runCatching {
                            NativeCore.json.decodeFromString(StreamStatusResp.serializer(), NativeCore.streamStatusJson())
                        }.getOrNull()?.let { st ->
                            streamStatus = st.copy(
                                connection_events = emptyList(), clipboardWaiting = false,
                                frames_received = if (st.frames_received > 0) 1L else 0L, idr_frames = 0L,
                                live_fps = 0f, bitrate_mbps = 0f,
                                rtt_ms = st.rtt_ms, line = st.line,
                                status_text = if (st.connected && st.stage !in listOf("error", "stopped")) "" else st.status_text
                            )
                        }
                    }
                    panel = next
                },
                close = { panel = null },
                rotate = rotate,
                keyboard = { latestToggleSystemKeyboard() },
                fold = {
                    panel = null
                    releaseTouches()
                    dockFolded = !dockFolded
                    prefs.edit().putBoolean("remote.dock.folded", dockFolded).apply()
                },
                displayScrollToken = tutorialScrollToFilterToken,
                bottomContentPaddingDp = if (showTutorial && !showTerminal && panel != null) tutorialBannerClearanceDp else 0f,
                onAnchor = { key, coords -> recordAnchor(key, coords) }
            ) { kind ->
                when (kind) {
                    StreamPanel.DISPLAY -> DisplayPanel(
                        peer = peer, core = isCoreEngine, guest = liveLinkMode == "guest",
                        activeDisplay = streamStatus?.activeDisplayId, zoom = zoom, switching = switchingDisplay,
                        baseUrl = tunnel.sidecarBaseUrl(), trustToken = config.trustToken,
                        options = if (usingCompatibleVideo) options.withPreset(StreamPreset.SMOOTH_LOW_BANDWIDTH).copy(fps = compatibleFps) else options,
                        onOptions = { changeOptions(it) },
                        fitWindow = fitWindow, onFitWindow = {
                            fitWindow = it
                            prefs.edit().putBoolean("remote.fitWindow", it).apply()
                        }, backdrop = backdrop, onBackdrop = {
                            backdrop = it
                            prefs.edit().putString(StreamBackdrop.KEY, it.wire).apply()
                        }, fittedSize = fittedSize,
                        setZoom = { setZoom(it) },
                        fill = {
                            val x = pad.maxVideoWidth / effectiveStreamW
                            val y = pad.maxVideoHeight / effectiveStreamH
                            applyViewport(maxOf(x, y) / minOf(x, y).coerceAtLeast(Float.MIN_VALUE) / zoom, -panX, -panY)
                        },
                        showAll = { releaseTouches(); panel = null; overview = OverviewStage(it) },
                        select = { selectDisplay(it) }, notice = { showToast(it) },
                        onAnchor = { key, coords -> recordAnchor(key, coords) })
                    StreamPanel.CONTROLS -> ControlPanel(
                        peer = peer, route = if (liveLinkMode == "guest") "" else liveLinkBadge,
                        line = streamStatus?.line?.takeIf { isCoreEngine && pictureReady && liveLinkMode != "guest" },
                        pickLine = { line ->
                            // Shown at once. The next status tells what the phone core made of it.
                            if (NativeCore.coreSetLine(line.wire)) streamStatus = streamStatus?.let { it.copy(line = it.line?.copy(chosen = line.wire, switching = true)) }
                        }, options = options,
                        locked = streamStatus?.desktopState == "lock_screen",
                        core = isCoreEngine,
                        micActive = micActive,
                        micBusy = micBusy,
                        micDevice = micDevice,
                        micLevel = micLevel,
                        toggleMic = { toggleMicrophone() },
                        togglePrivacy = { togglePrivacyScreen() },
                        togglePhoneSound = { options = options.copy(localAudioMuted = !options.localAudioMuted) },
                        toggleComputerSound = { toggleComputerSound() },
                        lock = { systemAction("lock", done = words("已锁屏", "Locked")) },
                        unlock = { unlock(it) },
                        tasks = {
                            systemAction("taskmgr", done = if (peer.isMacOs()) words("已在电脑上打开活动监视器", "Activity Monitor opened")
                                else words("已在电脑上打开任务管理器", "Task Manager opened"))
                        },
                        open = { tool ->
                            panel = null
                            when (tool) {
                                StreamTool.TERMINAL -> showTerminal = true
                                StreamTool.FILES -> showFiles = true
                                StreamTool.CLIPBOARD -> showClipboard = true
                                StreamTool.GESTURES -> showGestureHelp = true
                            }
                        },
                        power = { panel = null; pendingPower = it },
                        disconnect = onDisconnect)
                    StreamPanel.INPUT -> InputPanel(landscape, options.touchMode, choose = {
                        releaseTouches()
                        options = options.copy(touchMode = it)
                    }, onPointerSpeed = { NativeCore.touchSetPointerSpeed(touchHandle, it) }, onScrollSpeed = {
                        momentum.speed = it
                        NativeCore.touchSetScrollSpeed(touchHandle, momentum.wheelPerPixel)
                    }, follow = follow, lastFollow = FollowStyle.last(prefs), onFollow = {
                        follow = it
                        FollowStyle.save(prefs, it)
                    }, showGestures = { panel = null; showGestureHelp = true }, showTutorial = { panel = null; showTutorial = true })
                }
            }
        }

        LaunchedEffect(pictureReady, streamGeneration, isCoreEngine, streamStatus?.activeDisplayId, options.displayMode) {
        if (!pictureReady || !isCoreEngine || streamGeneration == 0L) {
            displaySnapshot = null
            return@LaunchedEffect
        }
        val next = withContext(Dispatchers.IO) {
            runCatching {
                NativeCore.json.decodeFromString(CoreDisplaysSnapshotResp.serializer(), NativeCore.coreGetDisplays())
            }.getOrNull()
        }
        if (next?.ok == true) displaySnapshot = next
    }
    LaunchedEffect(pictureReady, tutorialCompleted, overview, panel) {
        if (pictureReady && !tutorialCompleted && overview == null && panel == null) {
            delay(350)
            showTutorial = true
        }
    }
    LaunchedEffect(PictureFilter.look, PictureFilter.strength) {
        if (showTutorial) tutorialFilterToken += 1
    }
    LaunchedEffect(systemKeyboardActive) {
        if (showTutorial && systemKeyboardActive) tutorialKeyboardToken += 1
    }
    if (showTutorial && !showTerminal) {
        val showAllForTutorial = controlsReady && isCoreEngine && liveLinkMode != "guest" &&
            (displaySnapshot?.visibleDisplays?.size ?: 0) > 1
        val tutorialDock = dockFor(dockFolded, keyboardVisible, showAllDisplays = showAllForTutorial, avoidTopTrailing = !landscape && micActive)
        val orbKey = "${(dockOrbXFraction * 100f).roundToInt()}_${(dockOrbYFraction * 100f).roundToInt()}"
        Box(Modifier.fillMaxSize().zIndex(250f)) {
            RemoteTutorialOverlay(
                liveDock = tutorialDock,
                landscape = landscape,
                bottomInsetDp = indicator,
                liveContext = TutorialLiveContext(
                    panel = panel,
                    touchMode = options.touchMode,
                    backdrop = backdrop,
                    fps = options.fps,
                    preset = options.preset,
                    bitrateKbps = options.bitrateKbps,
                    fitWindow = fitWindow,
                    dockFolded = dockFolded,
                    orbFractionKey = orbKey,
                    showingOverview = overview != null,
                    zoom = zoom,
                    leftClickToken = tutorialLeftClickToken,
                    rightClickToken = tutorialRightClickToken,
                    scrollToken = tutorialScrollToken,
                    moveToken = tutorialMoveToken,
                    dragToken = tutorialDragToken,
                    filterToken = tutorialFilterToken,
                    keyboardToken = tutorialKeyboardToken,
                    threeFingerToken = tutorialThreeFingerToken,
                    measuredFrames = tutorialFrames.toMap()
                ),
                onClosePanel = { panel = null },
                onRevealFilter = { tutorialScrollToFilterToken += 1 },
                onRotate = rotate,
                onSetTouchMode = { mode ->
                    options = options.copy(touchMode = mode)
                    prefs.edit().putInt("remote.touch.layout", mode.code).apply()
                },
                onBannerBottomClearance = { tutorialBannerClearanceDp = it },
                onFinish = {
                    tutorialCompleted = true
                    tutorialScrollToFilterToken = 0
                    tutorialBannerClearanceDp = 0f
                    showTutorial = false
                    prefs.edit().putBoolean(RemoteTutorialPrefs.KEY_COMPLETED, true).apply()
                }
            )
        }
    }
    LaunchedEffect(streamGeneration, pictureReady) { overview = null }
        LaunchedEffect(streamStatus?.activeDisplayId) { if (overview?.leaving != true) overview = null }
        overview?.let { stage ->
            BackHandler { closeOverview() }
            DisplayOverview(stage, streamGeneration, primaryTexture, picture = { display ->
                val w = (inputWidth - pad.right * density.density).coerceAtLeast(1f)
                val h = (inputHeight - pad.bottom * density.density).coerceAtLeast(1f)
                // The one on screen keeps its zoom. Another one will appear whole.
                val same = display.id == stage.snapshot.active_display_id
                val (videoW, videoH) = if (same) effectiveStreamW to effectiveStreamH else display.width to display.height
                val scale = minOf(w / videoW, h / videoH) * if (same) zoom else 1f
                val x = canvas.left + (w - videoW * scale) / 2 + if (same) panX else 0f
                val y = canvas.top + (h - videoH * scale) / 2 + if (same) panY else 0f
                Rect(x, y, x + videoW * scale, y + videoH * scale)
            }, dismiss = { closeOverview() }, select = { selectDisplay(it) },
                landscape = landscape,
                closeHotspot = if (landscape && controlsReady && isCoreEngine && liveLinkMode != "guest" &&
                    stage.snapshot.visibleDisplays.size > 1 && panel == null && !keyboardVisible) {
                    dockFor(
                        folded = dockFolded,
                        typing = keyboardVisible,
                        showAllDisplays = true,
                        avoidTopTrailing = !landscape && micActive
                    ).allDisplays
                } else {
                    null
                }
            )
        }

        // Full-screen embedded persistent terminal overlay (keeps desktop stream alive underneath)
        if (showTerminal) {
            TerminalScreen(
                peer = peer,
                baseUrl = tunnel.sidecarBaseUrl(),
                trustToken = config.trustToken,
                linkBadge = liveLinkBadge,
                onBack = { showTerminal = false }
            )
        }

        // Centered floating toast / warning banner (above panels, backdrops, and terminal).
        StreamMessages(
            message = toastMsg,
            warning = toastWarning,
            clear = { toastMsg = null; toastWarning = false },
            switching = switchingDisplay,
            modifier = Modifier.align(Alignment.Center).zIndex(200f)
        )
    }

    if (showFiles) {
        FileTransferSheet(
            hostName = peer.hostname,
            baseUrl = tunnel.sidecarBaseUrl(),
            trustToken = config.trustToken,
            onDismiss = { showFiles = false }
        )
    }

    if (showClipboard) {
        ClipboardSyncSheet(
            hostName = peer.hostname,
            baseUrl = tunnel.sidecarBaseUrl(),
            trustToken = config.trustToken,
            coreGeneration = if (isCoreEngine) streamGeneration else null,
            sessionReady = streamGeneration > 0L && streamStatus?.connected == true,
            onDismiss = { showClipboard = false }
        ) {
            SavedText { text ->
                showClipboard = false
                sendUnicodeTextViaSidecar(text)
            }
        }
    }

    if (showUnlock) {
        UnlockDesktopDialog(
            error = unlockError, hostName = peer.hostname, peerKey = peerKey, unlocking = unlocking,
            onDismiss = { if (!unlocking) showUnlock = false }, onUnlock = { password, save -> sendUnlock(password, save) }
        )
    }
}

/** Centered over the last picture while the connection returns. */
@Composable
private fun BoxScope.ReconnectingBar(cancel: () -> Unit) {
    Box(
        Modifier.fillMaxSize().background(Color.Black.copy(alpha = 0.28f)),
        contentAlignment = Alignment.Center
    ) {
        Row(
            Modifier.padding(horizontal = 24.dp).remoteSurface(CircleShape).padding(start = 16.dp),
            verticalAlignment = Alignment.CenterVertically
        ) {
            CircularProgressIndicator(Modifier.size(16.dp), strokeWidth = 2.dp)
            Text(if (NetworkChangeNotifications.online) words("正在重新连接", "Reconnecting") else words("没有网络", "No network"),
                Modifier.weight(1f, fill = false).padding(start = 10.dp, end = 4.dp),
                style = MaterialTheme.typography.labelLarge,
                color = MaterialTheme.colorScheme.onSurface,
                maxLines = 1,
                overflow = androidx.compose.ui.text.style.TextOverflow.Ellipsis)
            IconButton(onClick = { NetworkChangeNotifications.nudges.incrementAndGet() }) {
                Icon(Icons.Outlined.Refresh, words("立即重试", "Try now"), tint = MaterialTheme.colorScheme.onSurface)
            }
            IconButton(onClick = cancel) {
                Icon(Icons.Outlined.Close, words("取消重连", "Stop reconnecting"), tint = MaterialTheme.colorScheme.onSurface)
            }
        }
    }
}

@Composable
private fun BoxScope.StreamEnded(status: StreamStatusResp?, retry: () -> Unit, terminal: () -> Unit, back: () -> Unit) {
    val takenOver = status?.takenOverBy?.let { name ->
        if (name.isEmpty()) words("已被另一台设备接手", "Taken over by another device")
        else words("已被 $name 接手", "Taken over by $name")
    }
    val message = takenOver ?: status?.status_text?.ifBlank { null }?.let(::localizeStreamError) ?: words("没有连上", "Could not connect")
    Box(
        Modifier.fillMaxSize().background(Color.Black.copy(alpha = 0.28f)),
        contentAlignment = Alignment.Center
    ) {
        Column(
            modifier = Modifier.padding(horizontal = 32.dp, vertical = 12.dp).widthIn(max = 420.dp)
                .remoteSurface(Corner.large).verticalScroll(rememberScrollState()).padding(horizontal = 24.dp, vertical = 20.dp),
            horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(12.dp)
        ) {
            Icon(if (takenOver == null) Icons.Outlined.WarningAmber else Icons.Outlined.Devices, null,
                tint = Color(0xFFF59E0B), modifier = Modifier.size(28.dp))
            Text(message,
                color = MaterialTheme.colorScheme.onSurface, style = MaterialTheme.typography.bodyMedium,
                textAlign = androidx.compose.ui.text.style.TextAlign.Center)
            @OptIn(ExperimentalLayoutApi::class)
            FlowRow(
                horizontalArrangement = Arrangement.spacedBy(8.dp, Alignment.CenterHorizontally),
                verticalArrangement = Arrangement.spacedBy(6.dp)
            ) {
                Button(onClick = retry) {
                    Text(if (takenOver != null) words("接回", "Take back") else words("重试连接", "Try again"))
                }
                TextButton(onClick = terminal) { Text(words("打开终端", "Open terminal")) }
                TextButton(onClick = back) { Text(words("返回", "Back")) }
            }
        }
    }
}

internal fun localizeStreamError(raw: String): String {
    val trimmed = raw.trim()
    if (trimmed.isEmpty()) return words("没有连上", "Could not connect")
    val lower = trimmed.lowercase()
    return when {
        trimmed.contains("屏幕录制") -> words(
            "目标 Mac 未授予「屏幕录制」权限，请在系统设置 → 隐私与安全性 → 屏幕录制中重新勾选 FastDesk 并重启",
            "Screen Recording permission is not enabled for FastDesk on this Mac. Re-enable it in System Settings → Privacy & Security → Screen Recording, then restart FastDesk."
        )
        trimmed.contains("工作区鉴权失败") -> words("工作区密钥不匹配或版本不兼容", "Workspace key mismatch or incompatible version.")
        trimmed.contains("设备未获授权") -> words("此设备未获授权，请更新设备列表后重试", "This device is not authorized. Refresh the device list and try again.")
        trimmed.contains("还没核对完设备列表") -> words("电脑正在核对设备列表，请稍后再试", "The computer is still checking the device list. Try again in a moment.")
        trimmed.contains("另一台设备正在控制") -> words("另一台设备正在控制这台电脑", "Another device is controlling this computer.")
        lower.contains("read control") || lower.contains("write control") || lower.contains("connection lost")
            || lower.contains("connection closed") || lower.contains("backend_start_failed") ->
            words("连接已中断，请重试", "Connection lost. Try again.")
        lower.contains("timeout") || lower.contains("timed out") ->
            words("连接超时，请检查网络或电脑端状态", "Connection timed out. Check the network or computer.")
        lower.contains("rejected fastdesk core") ->
            words("电脑拒绝了连接，请重试", "The computer refused the connection. Try again.")
        else -> trimmed
    }
}

/** Top-most warning and status messages, always rendered above open panels and backdrops. */
@Composable
private fun StreamMessages(message: String?, warning: Boolean, clear: () -> Unit, switching: Boolean, modifier: Modifier) {
    Column(modifier.fillMaxWidth().padding(horizontal = 16.dp), horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(6.dp)) {
        val onSurface = MaterialTheme.colorScheme.onSurface
        if (switching) {
            Row(Modifier.remoteSurface(CircleShape).padding(horizontal = 16.dp, vertical = 10.dp),
                verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                CircularProgressIndicator(Modifier.size(16.dp), strokeWidth = 2.dp)
                Text(stringResource(R.string.mobile_switching_display), style = MaterialTheme.typography.labelMedium, color = onSurface)
            }
        } else if (message != null) {
            if (warning) {
                Row(
                    Modifier
                        .shadow(8.dp, RoundedCornerShape(22.dp))
                        .background(Color(0xFFFFF6D1), RoundedCornerShape(22.dp))
                        .border(1.dp, Color(0xFFE5BA3D), RoundedCornerShape(22.dp))
                        .padding(horizontal = 16.dp, vertical = 10.dp)
                        .semantics { liveRegion = androidx.compose.ui.semantics.LiveRegionMode.Polite },
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(8.dp)
                ) {
                    Icon(Icons.Outlined.Warning, null, Modifier.size(16.dp), tint = Color(0xFF945E00))
                    Text(message, style = MaterialTheme.typography.labelMedium.copy(fontWeight = FontWeight.SemiBold), color = Color(0xFF523603))
                }
            } else {
                Text(message, Modifier.padding(horizontal = 24.dp).remoteSurface(CircleShape).padding(horizontal = 14.dp, vertical = 8.dp)
                    .semantics { liveRegion = androidx.compose.ui.semantics.LiveRegionMode.Polite },
                    style = MaterialTheme.typography.labelMedium, color = onSurface)
            }
            LaunchedEffect(message, warning) {
                delay(if (warning) 3_400 else 2_200)
                clear()
            }
        }
    }
}

/** [finger] is where a selection ended, from the top left of [canvas] in pixels. */
@Composable
private fun CopyButton(finger: Offset, canvas: android.graphics.Rect, modifier: Modifier, copy: () -> Unit) {
    // Above the finger, or below it near the top edge.
    val lift = with(LocalDensity.current) { 52.dp.toPx() }
    var size by remember { mutableStateOf(IntSize.Zero) }
    Box(modifier.absoluteOffset {
            val y = if (finger.y > lift * 1.5f) finger.y - lift else finger.y + lift
            val edge = 8.dp.roundToPx()
            IntOffset(
                canvas.left + (finger.x.roundToInt() - size.width / 2).coerceIn(edge, maxOf(edge, canvas.width() - size.width - edge)),
                canvas.top + (y.roundToInt() - size.height / 2).coerceIn(edge, maxOf(edge, canvas.height() - size.height - edge)))
        }.onSizeChanged { size = it }.alpha(if (size == IntSize.Zero) 0f else 1f)
        .remoteSurface(CircleShape).clickable(role = Role.Button) { copy() }
        .heightIn(min = 48.dp).padding(horizontal = 20.dp), contentAlignment = Alignment.Center) {
        Text(words("复制", "Copy"), style = MaterialTheme.typography.labelLarge, color = MaterialTheme.colorScheme.onSurface)
    }
}

/** The bar beside the picture and the panel that belongs to it. */
@Composable
private fun BoxScope.StreamControls(
    dock: DockLayout,
    expandedDock: DockLayout,
    avoidRects: List<Rect> = emptyList(),
    rootSizePx: IntSize,
    bottomDp: Float,
    landscape: Boolean,
    ready: Boolean,
    folded: Boolean,
    orbDragX: Float,
    orbDragY: Float,
    orbDragging: Boolean,
    onOrbDragStart: () -> Unit,
    onOrbDrag: (Float, Float) -> Unit,
    onOrbDragEnd: (Float, Float) -> Unit,
    onOrbDragCancel: () -> Unit,
    panel: StreamPanel?,
    choose: (StreamPanel?) -> Unit,
    close: () -> Unit,
    rotate: () -> Unit,
    keyboard: () -> Unit,
    fold: () -> Unit,
    displayScrollToken: Int = 0,
    bottomContentPaddingDp: Float = 0f,
    onAnchor: (String, LayoutCoordinates) -> Unit = { _, _ -> },
    content: @Composable (StreamPanel) -> Unit
) {
    val density = LocalDensity.current
    val view = LocalView.current
    // Swallows the whole gesture, so that closing a panel never reaches the computer.
    if (panel != null) Box(Modifier.fillMaxSize().pointerInput(Unit) {
        awaitEachGesture {
            awaitFirstDown(requireUnconsumed = false).consume()
            while (true) {
                val event = awaitPointerEvent()
                event.changes.forEach { it.consume() }
                if (event.changes.none { it.pressed }) break
            }
            close()
        }
    })
    if (!landscape) {
        dock.bar?.let { bar ->
            StreamDock(false, ready, panel, toggle = { choose(if (panel == it) null else it) }, rotate = rotate, keyboard = keyboard, onAnchor = onAnchor, modifier = placed(bar))
        }
    } else {
        val foldArea = expandedDock.fold
        val barArea = expandedDock.bar
        val opensBelow = foldArea == null || barArea == null || barArea.top >= foldArea.bottom
        val opensAbove = foldArea != null && barArea != null && barArea.bottom <= foldArea.top
        val opensRight = foldArea != null && barArea != null && barArea.left >= foldArea.right
        val collapseIcon = when {
            opensBelow -> Icons.Outlined.KeyboardArrowUp
            opensAbove -> Icons.Outlined.KeyboardArrowDown
            opensRight -> Icons.AutoMirrored.Outlined.KeyboardArrowLeft
            else -> Icons.AutoMirrored.Outlined.KeyboardArrowRight
        }
        barArea?.let { bar ->
            val barEnter = when {
                opensBelow -> expandVertically(spring(dampingRatio = 0.78f, stiffness = 420f), expandFrom = Alignment.Top) + fadeIn(tween(180))
                opensAbove -> expandVertically(spring(dampingRatio = 0.78f, stiffness = 420f), expandFrom = Alignment.Bottom) + fadeIn(tween(180))
                opensRight -> expandHorizontally(spring(dampingRatio = 0.78f, stiffness = 420f), expandFrom = Alignment.Start) + fadeIn(tween(180))
                else -> expandHorizontally(spring(dampingRatio = 0.78f, stiffness = 420f), expandFrom = Alignment.End) + fadeIn(tween(180))
            }
            val barExit = when {
                opensBelow -> shrinkVertically(spring(dampingRatio = 0.84f, stiffness = 480f), shrinkTowards = Alignment.Top) + fadeOut(tween(140))
                opensAbove -> shrinkVertically(spring(dampingRatio = 0.84f, stiffness = 480f), shrinkTowards = Alignment.Bottom) + fadeOut(tween(140))
                opensRight -> shrinkHorizontally(spring(dampingRatio = 0.84f, stiffness = 480f), shrinkTowards = Alignment.Start) + fadeOut(tween(140))
                else -> shrinkHorizontally(spring(dampingRatio = 0.84f, stiffness = 480f), shrinkTowards = Alignment.End) + fadeOut(tween(140))
            }
            Box(placed(bar)) {
                AnimatedVisibility(visible = !folded, enter = barEnter, exit = barExit) {
                    StreamDock(
                        landscape = true,
                        ready = ready,
                        open = panel,
                        toggle = { choose(if (panel == it) null else it) },
                        rotate = rotate,
                        keyboard = keyboard,
                        onAnchor = onAnchor,
                        modifier = Modifier.fillMaxSize()
                    )
                }
            }
        }
        if (foldArea != null) {
            val wDp = rootSizePx.width / density.density
            val hDp = rootSizePx.height / density.density
            val orbW = foldArea.width
            val orbH = foldArea.height
            val bounds = DockLayout.orbBounds(wDp, hDp, bottomDp, orbH)
            val spanX = (bounds.maxX - bounds.minX).coerceAtLeast(1f)
            val spanY = (bounds.maxY - bounds.minY).coerceAtLeast(1f)
            val baseX = foldArea.left
            val baseY = foldArea.top
            val isDragging = folded && orbDragging
            val rawX = if (isDragging) (baseX + orbDragX / density.density).coerceIn(bounds.minX, bounds.maxX) else baseX
            val rawY = if (isDragging) (baseY + orbDragY / density.density).coerceIn(bounds.minY, bounds.maxY) else baseY
            val animatedX by animateFloatAsState(
                targetValue = rawX,
                animationSpec = spring(dampingRatio = 0.78f, stiffness = 360f),
                label = "orb snap x"
            )
            val animatedY by animateFloatAsState(
                targetValue = rawY,
                animationSpec = spring(dampingRatio = 0.78f, stiffness = 360f),
                label = "orb snap y"
            )
            val displayX = if (isDragging) rawX else animatedX
            val displayY = if (isDragging) rawY else animatedY
            val handleLabel = if (folded) words("展开控制栏", "Show the controls") else words("收起控制栏", "Hide the controls")
            val latestBaseX by rememberUpdatedState(baseX)
            val latestBaseY by rememberUpdatedState(baseY)
            val latestFoldHeight by rememberUpdatedState(orbH)
            val latestAvoidRects by rememberUpdatedState(avoidRects)
            val latestLeftBezel by rememberUpdatedState(expandedDock.leftBezel)
            val latestRightBezel by rememberUpdatedState(expandedDock.rightBezel)
            val latestCutout by rememberUpdatedState(expandedDock.cutoutRect)
            val capsuleShape = RoundedCornerShape(50)
            // Single persistent tall Glacier light-blue capsule serves as both draggable handle and stationary collapse button.
            Box(
                modifier = Modifier
                    .align(AbsoluteAlignment.TopLeft)
                    .absoluteOffset {
                        IntOffset(
                            (displayX * density.density).roundToInt(),
                            (displayY * density.density).roundToInt()
                        )
                    }
                    .graphicsLayer {
                        val s = if (isDragging) 1.08f else 1f
                        scaleX = s
                        scaleY = s
                        shadowElevation = (if (isDragging) 12.dp else 6.dp).toPx()
                        shape = capsuleShape
                    }
                    .size(orbW.dp, orbH.dp)
                    .onGloballyPositioned { onAnchor("dock.orb", it) }
                    .clip(capsuleShape)
                    .background(
                        Brush.verticalGradient(
                            listOf(Color(0x8872C6FF), Color(0x6248A8F8))
                        ),
                        capsuleShape
                    )
                    .border(1.dp, Color(0xCCADE0FF), capsuleShape)
                    .pointerInput(rootSizePx, bottomDp, folded) {
                        if (!folded) return@pointerInput
                        var accumX = 0f
                        var accumY = 0f
                        var velX = 0f
                        var velY = 0f
                        var lastEventNs = 0L
                        detectDragGestures(
                            onDragStart = {
                                accumX = 0f
                                accumY = 0f
                                velX = 0f
                                velY = 0f
                                lastEventNs = System.nanoTime()
                                onOrbDragStart()
                            },
                            onDragEnd = {
                                val projX = latestBaseX + accumX / density.density + velX * 0.12f
                                val projY = latestBaseY + accumY / density.density + velY * 0.12f
                                val snapped = DockLayout.snapOrbOrigin(
                                    projectedX = projX,
                                    projectedY = projY,
                                    width = wDp,
                                    height = hDp,
                                    bottom = bottomDp,
                                    leftBezel = latestLeftBezel,
                                    rightBezel = latestRightBezel,
                                    cutoutRect = latestCutout,
                                    orbHeight = latestFoldHeight,
                                    avoidRects = latestAvoidRects
                                )
                                view.performHapticFeedback(HapticFeedbackConstants.CLOCK_TICK)
                                onOrbDragEnd(
                                    ((snapped.x - bounds.minX) / spanX).coerceIn(0f, 1f),
                                    ((snapped.y - bounds.minY) / spanY).coerceIn(0f, 1f)
                                )
                            },
                            onDragCancel = {
                                accumX = 0f
                                accumY = 0f
                                onOrbDragCancel()
                            },
                            onDrag = { change, dragAmount ->
                                change.consume()
                                val nowNs = System.nanoTime()
                                val dt = ((nowNs - lastEventNs) / 1_000_000_000f).coerceIn(0.004f, 0.08f)
                                lastEventNs = nowNs
                                velX = velX * 0.4f + ((dragAmount.x / density.density) / dt) * 0.6f
                                velY = velY * 0.4f + ((dragAmount.y / density.density) / dt) * 0.6f
                                accumX += dragAmount.x
                                accumY += dragAmount.y
                                onOrbDrag(dragAmount.x, dragAmount.y)
                            }
                        )
                    }
                    .clickable(role = Role.Button) {
                        if (!folded || !orbDragging) {
                            view.performHapticFeedback(HapticFeedbackConstants.KEYBOARD_TAP)
                            fold()
                        }
                    }
                    .semantics { contentDescription = handleLabel },
                contentAlignment = Alignment.Center
            ) {
                Crossfade(targetState = folded, animationSpec = tween(160), label = "orb icon") { isFolded ->
                    Icon(
                        if (isFolded) Icons.Outlined.Tune else collapseIcon,
                        contentDescription = null,
                        modifier = Modifier.size(if (isFolded) 20.dp else 24.dp),
                        tint = Color.White
                    )
                }
            }
        }
    }
    var shown by remember { mutableStateOf(StreamPanel.CONTROLS) }
    SideEffect { panel?.let { shown = it } }
    Box(placed(dock.panel), contentAlignment = if (landscape) AbsoluteAlignment.TopLeft else Alignment.BottomCenter) {
        val density = LocalDensity.current
        AnimatedVisibility(panel != null,
            enter = fadeIn(tween(180)), exit = fadeOut(tween(180))) {
            val kind = panel ?: shown
            val rootHeightDp = rootSizePx.height / density.density.coerceAtLeast(0.1f)
            val displayMaxHeightDp = minOf(
                dock.panel.height,
                if (landscape) 440f else minOf(460f, maxOf(320f, rootHeightDp * 0.54f))
            )
            key(kind) {
                PanelSurface(
                    kind.title,
                    scrollToEndToken = if (kind == StreamPanel.DISPLAY) displayScrollToken else 0,
                    bottomClearanceDp = bottomContentPaddingDp,
                    modifier = (if (kind == StreamPanel.DISPLAY) Modifier.heightIn(max = displayMaxHeightDp.dp) else Modifier)
                        .onGloballyPositioned { onAnchor("panel.open", it) }
                ) {
                    content(kind)
                }
            }
        }
    }
}

private fun Rect.toPixels(density: Float) = android.graphics.Rect((left * density).roundToInt(), (top * density).roundToInt(),
    (right * density).roundToInt(), (bottom * density).roundToInt())

/** Puts a child at a fixed place of the stream. */
@Composable
private fun BoxScope.placed(area: android.graphics.Rect): Modifier = with(LocalDensity.current) {
    Modifier.align(AbsoluteAlignment.TopLeft).absoluteOffset { IntOffset(area.left, area.top) }
        .requiredSize(area.width().toDp(), area.height().toDp())
}

@Composable
private fun BoxScope.placed(area: Rect) = placed(area.toPixels(LocalDensity.current.density))

private fun viewToStreamCoords(
    viewX: Float,
    viewY: Float,
    viewW: Float,
    viewH: Float,
    streamW: Int,
    streamH: Int,
    curZoom: Float,
    curPanX: Float,
    curPanY: Float
): Pair<Short, Short> {
    val sw = streamW.coerceAtLeast(1).toFloat()
    val sh = streamH.coerceAtLeast(1).toFloat()
    val vw = viewW.coerceAtLeast(1f)
    val vh = viewH.coerceAtLeast(1f)
    val scale = minOf(vw / sw, vh / sh)
    val fitW = (sw * scale).coerceAtLeast(1f)
    val fitH = (sh * scale).coerceAtLeast(1f)
    val fitX = (vw - fitW) * 0.5f
    val fitY = (vh - fitH) * 0.5f
    val cx = vw * 0.5f
    val cy = vh * 0.5f
    val safeZoom = curZoom.coerceAtLeast(1f)
    val ux = cx + (viewX - curPanX - cx) / safeZoom
    val uy = cy + (viewY - curPanY - cy) / safeZoom
    val u = ((ux - fitX) / fitW).coerceIn(0f, 1f)
    val v = ((uy - fitY) / fitH).coerceIn(0f, 1f)
    val rx = round(u * sw).toInt().coerceIn(0, streamW.coerceAtLeast(1)).toShort()
    val ry = round(v * sh).toInt().coerceIn(0, streamH.coerceAtLeast(1)).toShort()
    return rx to ry
}

private fun isModifierVk(vk: Int): Boolean =
    vk == 0xA0 || vk == 0xA1 || vk == 0xA2 || vk == 0xA3 ||
        vk == 0xA4 || vk == 0xA5 || vk == 0x5B || vk == 0x5C

private fun isSpecialPcKeyCode(keyCode: Int, capsLockAsEsc: Boolean): Boolean = when (keyCode) {
    AndroidKeyEvent.KEYCODE_ESCAPE,
    AndroidKeyEvent.KEYCODE_TAB,
    AndroidKeyEvent.KEYCODE_DPAD_LEFT,
    AndroidKeyEvent.KEYCODE_DPAD_UP,
    AndroidKeyEvent.KEYCODE_DPAD_RIGHT,
    AndroidKeyEvent.KEYCODE_DPAD_DOWN,
    AndroidKeyEvent.KEYCODE_FORWARD_DEL,
    AndroidKeyEvent.KEYCODE_MOVE_HOME,
    AndroidKeyEvent.KEYCODE_MOVE_END,
    AndroidKeyEvent.KEYCODE_PAGE_UP,
    AndroidKeyEvent.KEYCODE_PAGE_DOWN,
    AndroidKeyEvent.KEYCODE_INSERT -> true
    AndroidKeyEvent.KEYCODE_CAPS_LOCK -> capsLockAsEsc
    in AndroidKeyEvent.KEYCODE_F1..AndroidKeyEvent.KEYCODE_F12 -> true
    else -> false
}

private fun mapAndroidKeyCodeToVk(
    keyCode: Int,
    capsLockAsEsc: Boolean,
    swapMetaToCtrl: Boolean
): Pair<Int, Int>? = when (keyCode) {
    in AndroidKeyEvent.KEYCODE_A..AndroidKeyEvent.KEYCODE_Z ->
        (0x41 + (keyCode - AndroidKeyEvent.KEYCODE_A)) to 0
    in AndroidKeyEvent.KEYCODE_0..AndroidKeyEvent.KEYCODE_9 ->
        (0x30 + (keyCode - AndroidKeyEvent.KEYCODE_0)) to 0
    in AndroidKeyEvent.KEYCODE_F1..AndroidKeyEvent.KEYCODE_F12 ->
        (0x70 + (keyCode - AndroidKeyEvent.KEYCODE_F1)) to 0
    in AndroidKeyEvent.KEYCODE_NUMPAD_0..AndroidKeyEvent.KEYCODE_NUMPAD_9 ->
        (0x60 + (keyCode - AndroidKeyEvent.KEYCODE_NUMPAD_0)) to 0
    AndroidKeyEvent.KEYCODE_SPACE -> 0x20 to 0
    AndroidKeyEvent.KEYCODE_ENTER -> 0x0D to 0
    AndroidKeyEvent.KEYCODE_NUMPAD_ENTER -> 0x0D to MOD_EXTENDED
    AndroidKeyEvent.KEYCODE_ESCAPE -> 0x1B to 0
    AndroidKeyEvent.KEYCODE_DEL -> 0x08 to 0
    AndroidKeyEvent.KEYCODE_FORWARD_DEL -> 0x2E to MOD_EXTENDED
    AndroidKeyEvent.KEYCODE_TAB -> 0x09 to 0
    AndroidKeyEvent.KEYCODE_DPAD_LEFT -> 0x25 to MOD_EXTENDED
    AndroidKeyEvent.KEYCODE_DPAD_UP -> 0x26 to MOD_EXTENDED
    AndroidKeyEvent.KEYCODE_DPAD_RIGHT -> 0x27 to MOD_EXTENDED
    AndroidKeyEvent.KEYCODE_DPAD_DOWN -> 0x28 to MOD_EXTENDED
    AndroidKeyEvent.KEYCODE_MOVE_HOME -> 0x24 to MOD_EXTENDED
    AndroidKeyEvent.KEYCODE_MOVE_END -> 0x23 to MOD_EXTENDED
    AndroidKeyEvent.KEYCODE_PAGE_UP -> 0x21 to MOD_EXTENDED
    AndroidKeyEvent.KEYCODE_PAGE_DOWN -> 0x22 to MOD_EXTENDED
    AndroidKeyEvent.KEYCODE_INSERT -> 0x2D to MOD_EXTENDED
    AndroidKeyEvent.KEYCODE_MINUS -> 0xBD to 0
    AndroidKeyEvent.KEYCODE_EQUALS -> 0xBB to 0
    AndroidKeyEvent.KEYCODE_LEFT_BRACKET -> 0xDB to 0
    AndroidKeyEvent.KEYCODE_RIGHT_BRACKET -> 0xDD to 0
    AndroidKeyEvent.KEYCODE_BACKSLASH -> 0xDC to 0
    AndroidKeyEvent.KEYCODE_SEMICOLON -> 0xBA to 0
    AndroidKeyEvent.KEYCODE_APOSTROPHE -> 0xDE to 0
    AndroidKeyEvent.KEYCODE_GRAVE -> 0xC0 to 0
    AndroidKeyEvent.KEYCODE_COMMA -> 0xBC to 0
    AndroidKeyEvent.KEYCODE_PERIOD -> 0xBE to 0
    AndroidKeyEvent.KEYCODE_SLASH -> 0xBF to 0
    AndroidKeyEvent.KEYCODE_NUMPAD_MULTIPLY -> 0x6A to 0
    AndroidKeyEvent.KEYCODE_NUMPAD_ADD -> 0x6B to 0
    AndroidKeyEvent.KEYCODE_NUMPAD_SUBTRACT -> 0x6D to 0
    AndroidKeyEvent.KEYCODE_NUMPAD_DOT -> 0x6E to 0
    AndroidKeyEvent.KEYCODE_NUMPAD_DIVIDE -> 0x6F to MOD_EXTENDED
    AndroidKeyEvent.KEYCODE_SHIFT_LEFT -> 0xA0 to 0
    AndroidKeyEvent.KEYCODE_SHIFT_RIGHT -> 0xA1 to 0
    AndroidKeyEvent.KEYCODE_CTRL_LEFT -> 0xA2 to 0
    AndroidKeyEvent.KEYCODE_CTRL_RIGHT -> 0xA3 to MOD_EXTENDED
    AndroidKeyEvent.KEYCODE_ALT_LEFT -> 0xA4 to 0
    AndroidKeyEvent.KEYCODE_ALT_RIGHT -> 0xA5 to MOD_EXTENDED
    AndroidKeyEvent.KEYCODE_META_LEFT ->
        if (swapMetaToCtrl) 0xA2 to 0 else 0x5B to MOD_EXTENDED
    AndroidKeyEvent.KEYCODE_META_RIGHT ->
        if (swapMetaToCtrl) 0xA3 to MOD_EXTENDED else 0x5C to MOD_EXTENDED
    AndroidKeyEvent.KEYCODE_CAPS_LOCK ->
        if (capsLockAsEsc) 0x1B to 0 else 0x14 to 0
    else -> null
}

private fun buildHardwareKeyMods(
    native: AndroidKeyEvent,
    vk: Int,
    extBit: Int,
    isDown: Boolean,
    swapMetaToCtrl: Boolean,
    stickyMask: Int
): Int {
    var mods = extBit or stickyMask
    if (native.isShiftPressed) mods = mods or MOD_SHIFT
    if (native.isCtrlPressed) mods = mods or MOD_CTRL
    if (native.isAltPressed) mods = mods or MOD_ALT
    if (native.isMetaPressed) {
        mods = mods or (if (swapMetaToCtrl) MOD_CTRL else MOD_META)
    }
    val selfFlag = when (vk) {
        0xA0, 0xA1 -> MOD_SHIFT
        0xA2, 0xA3 -> MOD_CTRL
        0xA4, 0xA5 -> MOD_ALT
        0x5B, 0x5C -> MOD_META
        else -> 0
    }
    if (selfFlag != 0) {
        mods = if (isDown) (mods or selfFlag) else (mods and selfFlag.inv())
    }
    return mods
}
