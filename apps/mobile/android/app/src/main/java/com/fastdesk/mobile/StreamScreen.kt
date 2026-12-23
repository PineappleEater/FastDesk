package com.fastdesk.mobile

import android.app.Activity
import android.content.Context
import android.content.ContextWrapper
import android.content.pm.ActivityInfo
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
import androidx.compose.ui.geometry.Offset
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.VectorConverter
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.snap
import androidx.compose.animation.core.spring
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.slideInVertically
import androidx.compose.animation.slideOutVertically
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.focusable
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.detectDragGestures
import androidx.compose.ui.input.pointer.pointerInteropFilter
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.verticalScroll
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.key.onPreviewKeyEvent
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.input.pointer.util.VelocityTracker
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalSoftwareKeyboardController
import androidx.compose.ui.platform.LocalWindowInfo
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.TextFieldValue
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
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
import kotlin.math.hypot
import kotlin.math.round
import kotlin.math.roundToInt


private const val BUTTON_ACTION_PRESS = 0x07
private const val BUTTON_ACTION_RELEASE = 0x08
internal const val BUTTON_LEFT = 0x01
private const val BUTTON_MIDDLE = 0x02
internal const val BUTTON_RIGHT = 0x03

private const val MOD_SHIFT = 0x01
private const val MOD_CTRL = 0x02
private const val MOD_ALT = 0x04
private const val MOD_META = 0x08
private const val MOD_EXTENDED = 0x10

private const val VK_LSHIFT = 0xA0
private const val VK_LCONTROL = 0xA2
private const val VK_LMENU = 0xA4
private const val VK_LWIN = 0x5B

private const val PREF_STREAM_CUSTOM_MACROS = "stream_custom_macros_json"

private enum class StickyModState {
    OFF,
    ONE_SHOT,
    LOCKED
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

    // The host protocol does not send a caret. Follow the same events we
    // send to it, using normalized desktop coordinates across orientation changes.
    var leftHeld = false
        private set
    var pictureWidth = 1
    var pictureHeight = 1
    var pointerX = 0.5f
    var pointerY = 0.5f

    fun sendEvents(events: List<MoonlightInputEventDto>) {
        if (events.isEmpty() || !enabled) return
        for (event in events) {
            when (event.kind) {
                "mouse_button" -> if (event.button == 1) leftHeld = event.action == 7
                "mouse_move_abs" -> if (event.ref_w > 0 && event.ref_h > 0) {
                    pointerX = (event.x.toFloat() / event.ref_w).coerceIn(0f, 1f)
                    pointerY = (event.y.toFloat() / event.ref_h).coerceIn(0f, 1f)
                }
                "mouse_move_rel" -> {
                    pointerX = (pointerX + event.dx.toFloat() / pictureWidth).coerceIn(0f, 1f)
                    pointerY = (pointerY + event.dy.toFloat() / pictureHeight).coerceIn(0f, 1f)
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

private val nativeStreamSessions =
    NativeStreamSessionCoordinator(NativeCore::coreStartStream, NativeCore::streamStop)

@OptIn(ExperimentalFoundationApi::class, androidx.compose.ui.ExperimentalComposeUiApi::class)
@Composable
fun StreamScreen(
    config: WorkspaceConfig,
    peer: PeerDevice,
    tunnel: TunnelConnectResp,
    trace: ConnectionTrace,
    onDisconnect: () -> Unit
) = key(tunnel.session_id) {
    val context = LocalContext.current
    val density = LocalDensity.current
    val scope = rememberCoroutineScope()
    val prefs = remember { context.getSharedPreferences("fastdesk_mobile", Context.MODE_PRIVATE) }

    var fitWindow by remember { mutableStateOf(prefs.getBoolean("remote.fitWindow", false)) }
    var options by remember {
        val saved = prefs.getInt("remote.touch.layout", TouchControlMode.DIRECT_TOUCH.code)
        val preset = StreamPreset.entries.firstOrNull { it.name == prefs.getString("remote.quality", null) }
            ?: StreamPreset.BALANCED
        mutableStateOf(StreamSessionOptions(touchMode = TouchControlMode.values()
            .firstOrNull { it.code == saved } ?: TouchControlMode.DIRECT_TOUCH)
            .withPreset(preset, phone = context.resources.configuration.smallestScreenWidthDp < 600))
    }
    var zoom by remember { mutableFloatStateOf(1f) }
    var panX by remember { mutableFloatStateOf(0f) }
    var panY by remember { mutableFloatStateOf(0f) }
    var systemKeyboardActive by remember { mutableStateOf(false) }
    var imeWasVisibleDuringSession by remember { mutableStateOf(false) }
    var showFnRow by remember { mutableStateOf(false) }
    var showMacroRow by remember { mutableStateOf(false) }
    var kbdFieldValue by remember { mutableStateOf(TextFieldValue(" ", TextRange(1))) }
    val kbdFocusRequester = remember { FocusRequester() }
    val canvasFocusRequester = remember { FocusRequester() }
    val softwareKeyboard = LocalSoftwareKeyboardController.current

    var stickyCtrl by remember { mutableStateOf(StickyModState.OFF) }
    var stickyAlt by remember { mutableStateOf(StickyModState.OFF) }
    var stickyMeta by remember { mutableStateOf(StickyModState.OFF) }
    var stickyShift by remember { mutableStateOf(StickyModState.OFF) }
    val stickyLastTapMs = remember { HashMap<Int, Long>() }

    var showQuickMenu by remember { mutableStateOf(false) }
    var showGestureHelp by remember { mutableStateOf(false) }
    var confirmDisconnect by remember { mutableStateOf(false) }
    var accessoryHeightPx by remember { mutableIntStateOf(0) }
    var reconnecting by remember { mutableStateOf(false) }
    var reconnectCancelled by remember { mutableStateOf(false) }
    var showControlCenter by remember { mutableStateOf(false) }
    var overview by remember { mutableStateOf<CoreDisplaysSnapshotResp?>(null) }
    var primaryTexture by remember { mutableStateOf<TextureView?>(null) }
    var openDisplays by remember { mutableStateOf(false) }
    var switchingDisplay by remember { mutableStateOf(false) }
    val panelPosition = remember { mutableStateOf(Offset(.5f, .5f)) }
    var showFiles by remember { mutableStateOf(false) }
    var showClipboard by remember { mutableStateOf(false) }
    var showTerminal by remember { mutableStateOf(false) }
    var showQuickUnlock by remember { mutableStateOf(false) }
    var quickUnlocking by remember { mutableStateOf(false) }
    var showAddMacroDialog by remember { mutableStateOf(false) }
    val showInputModal = overview != null || showTerminal || showControlCenter || showFiles || showClipboard ||
        showQuickUnlock || showAddMacroDialog || showGestureHelp || confirmDisconnect
    val windowFocused = LocalWindowInfo.current.isWindowFocused
    var toastMsg by remember { mutableStateOf<String?>(null) }
    var streamStatus by remember { mutableStateOf<StreamStatusResp?>(null) }
    var usingCompatibleVideo by remember { mutableStateOf(false) }
    var compatibleFps by remember { mutableIntStateOf(60) }
    var pictureReady by remember { mutableStateOf(false) }
    var streamGeneration by remember { mutableLongStateOf(0L) }
    var retryToken by remember { mutableIntStateOf(0) }

    // The shortcut stays where the user leaves it, including after rotation.
    var rootSizePx by remember { mutableStateOf(IntSize.Zero) }
    var ballXFraction by remember { mutableFloatStateOf(1f) }
    var movedShortcut by remember { mutableStateOf(false) }
    var ballYFraction by remember { mutableFloatStateOf(0.56f) }
    var isDraggingBall by remember { mutableStateOf(false) }
    var dragBallX by remember { mutableFloatStateOf(0f) }
    var dragBallY by remember { mutableFloatStateOf(0f) }
    var lastDragEndMs by remember { mutableLongStateOf(0L) }
    var ballInteractionNonce by remember { mutableIntStateOf(0) }
    var ballDimmed by remember { mutableStateOf(false) }

    var touchOverlayView by remember { mutableStateOf<android.view.View?>(null) }
    var resetTouchOverlayState by remember { mutableStateOf<(() -> Unit)?>(null) }
    val interceptedHardwareKeys = remember { HashMap<Int, Pair<Int, Int>>() }

    var customMacros by remember {
        val raw = prefs.getString(PREF_STREAM_CUSTOM_MACROS, null)
        val decoded = if (raw.isNullOrBlank()) {
            emptyList()
        } else {
            runCatching {
                NativeCore.json.decodeFromString(ListSerializer(CustomMacro.serializer()), raw)
            }.getOrDefault(emptyList())
        }
        mutableStateOf(decoded)
    }

    fun persistCustomMacros(next: List<CustomMacro>) {
        customMacros = next
        runCatching {
            val encoded = NativeCore.json.encodeToString(ListSerializer(CustomMacro.serializer()), next)
            prefs.edit().putString(PREF_STREAM_CUSTOM_MACROS, encoded).apply()
        }
    }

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
    val videoDecoder = remember {
        MediaCodecVideoDecoder { NativeCore.streamRequestIdr() }
    }
    val momentum = remember(inputDispatcher) {
        ScrollMomentum(context) { v, h ->
            if (inputDispatcher.enabled) inputDispatcher.sendEvents(listOf(
                MoonlightInputEventDto(kind = "high_res_scroll", delta_v = v, delta_h = h)
            ))
        }.also { it.speed = prefs.getFloat(ScrollMomentum.PREFERENCE, 1f) }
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

    fun activeStickyMask(): Int =
        (if (stickyCtrl != StickyModState.OFF) MOD_CTRL else 0) or
            (if (stickyAlt != StickyModState.OFF) MOD_ALT else 0) or
            (if (stickyMeta != StickyModState.OFF) MOD_META else 0) or
            (if (stickyShift != StickyModState.OFF) MOD_SHIFT else 0)

    fun lockedStickyMask(): Int =
        (if (stickyCtrl == StickyModState.LOCKED) MOD_CTRL else 0) or
            (if (stickyAlt == StickyModState.LOCKED) MOD_ALT else 0) or
            (if (stickyMeta == StickyModState.LOCKED) MOD_META else 0) or
            (if (stickyShift == StickyModState.LOCKED) MOD_SHIFT else 0)

    fun consumeOneShotStickyModifiers() {
        if (stickyCtrl == StickyModState.ONE_SHOT) stickyCtrl = StickyModState.OFF
        if (stickyAlt == StickyModState.ONE_SHOT) stickyAlt = StickyModState.OFF
        if (stickyMeta == StickyModState.ONE_SHOT) stickyMeta = StickyModState.OFF
        if (stickyShift == StickyModState.ONE_SHOT) stickyShift = StickyModState.OFF
    }

    fun releaseAllStickyModifiers() {
        val toRelease = mutableListOf<MoonlightInputEventDto>()
        if (stickyShift == StickyModState.LOCKED) {
            toRelease.add(MoonlightInputEventDto(kind = "keyboard", vk = VK_LSHIFT.toShort(), down = false, modifiers = 0))
        }
        if (stickyMeta == StickyModState.LOCKED) {
            toRelease.add(MoonlightInputEventDto(kind = "keyboard", vk = VK_LWIN.toShort(), down = false, modifiers = 0))
        }
        if (stickyAlt == StickyModState.LOCKED) {
            toRelease.add(MoonlightInputEventDto(kind = "keyboard", vk = VK_LMENU.toShort(), down = false, modifiers = 0))
        }
        if (stickyCtrl == StickyModState.LOCKED) {
            toRelease.add(MoonlightInputEventDto(kind = "keyboard", vk = VK_LCONTROL.toShort(), down = false, modifiers = 0))
        }
        if (toRelease.isNotEmpty()) {
            inputDispatcher.sendReleaseEvents(toRelease)
        }
        stickyCtrl = StickyModState.OFF
        stickyAlt = StickyModState.OFF
        stickyMeta = StickyModState.OFF
        stickyShift = StickyModState.OFF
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

    // The mouse keys beside the pad stay down for as long as the finger does.
    var keysDown by remember { mutableStateOf(emptySet<Int>()) }

    fun mouseKey(button: Int, held: Boolean) {
        momentum.stop()
        if (held == (button in keysDown) || (held && !inputDispatcher.enabled)) return
        keysDown = if (held) keysDown + button else keysDown - button
        if (button != BUTTON_LEFT) {
            val event = listOf(MoonlightInputEventDto(kind = "mouse_button",
                action = if (held) BUTTON_ACTION_PRESS else BUTTON_ACTION_RELEASE, button = button))
            if (held) inputDispatcher.sendEvents(event) else inputDispatcher.sendReleaseEvents(event)
            return
        }
        val raw = NativeCore.touchSetDragLockJson(touchHandle, held)
        val events = runCatching {
            NativeCore.json.decodeFromString<List<MoonlightInputEventDto>>(raw)
        }.getOrDefault(emptyList())
        if (held) inputDispatcher.sendEvents(events) else inputDispatcher.sendReleaseEvents(events)
    }

    fun applyTouch(events: List<MoonlightInputEventDto>) {
        events.lastOrNull { it.kind == "viewport_changed" }?.let {
            zoom = it.zoom
            panX = it.pan_x
            panY = it.pan_y
        }
        inputDispatcher.sendEvents(events.filter { it.kind != "viewport_changed" })
    }
    SideEffect {
        momentum.slide = { dx, dy ->
            applyTouch(runCatching {
                NativeCore.json.decodeFromString<List<MoonlightInputEventDto>>(NativeCore.touchSlidePictureJson(touchHandle, dx, dy))
            }.getOrDefault(emptyList()))
        }
    }

    fun releaseTouches() {
        momentum.stop()
        keysDown.forEach { mouseKey(it, false) }
        resetTouchOverlayState?.invoke()
        val raw = NativeCore.touchSetModeReleasingJson(touchHandle, options.touchMode.code)
        if (raw != "[]") {
            val events = runCatching {
                NativeCore.json.decodeFromString<List<MoonlightInputEventDto>>(raw)
            }.getOrDefault(emptyList())
            inputDispatcher.sendReleaseEvents(events)
        }
    }

    DisposableEffect(lifecycleOwner, audioPlayer) {
        audioPlayer.setBackgrounded(!lifecycleOwner.lifecycle.currentState.isAtLeast(Lifecycle.State.RESUMED))
        val observer = LifecycleEventObserver { _, event ->
            when (event) {
                Lifecycle.Event.ON_RESUME -> {
                    audioPlayer.setBackgrounded(false)
                    NetworkChangeNotifications.nudges.incrementAndGet()
                }
                Lifecycle.Event.ON_PAUSE,
                Lifecycle.Event.ON_STOP -> {
                    overview = null
                    trace.backdrop = null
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

    fun setStickyModifierState(
        modFlag: Int,
        modVk: Int,
        current: StickyModState,
        next: StickyModState,
        setter: (StickyModState) -> Unit
    ) {
        if (current == next) return
        setter(next)
        if (current != StickyModState.LOCKED && next == StickyModState.LOCKED) {
            val mods = lockedStickyMask() or modFlag
            inputDispatcher.sendEvents(
                listOf(
                    MoonlightInputEventDto(
                        kind = "keyboard",
                        vk = modVk.toShort(),
                        down = true,
                        modifiers = mods
                    )
                )
            )
        } else if (current == StickyModState.LOCKED && next != StickyModState.LOCKED) {
            val mods = lockedStickyMask() and modFlag.inv()
            inputDispatcher.sendEvents(
                listOf(
                    MoonlightInputEventDto(
                        kind = "keyboard",
                        vk = modVk.toShort(),
                        down = false,
                        modifiers = mods
                    )
                )
            )
        }
    }

    fun handleStickyTap(
        modFlag: Int,
        modVk: Int,
        current: StickyModState,
        setter: (StickyModState) -> Unit
    ) {
        val now = System.currentTimeMillis()
        val prevTap = stickyLastTapMs[modFlag] ?: 0L
        stickyLastTapMs[modFlag] = now
        val next = when (current) {
            StickyModState.OFF -> StickyModState.ONE_SHOT
            StickyModState.ONE_SHOT -> if (now - prevTap <= 450L) StickyModState.LOCKED else StickyModState.OFF
            StickyModState.LOCKED -> StickyModState.OFF
        }
        setStickyModifierState(modFlag, modVk, current, next, setter)
    }

    fun handleStickyLongPress(
        modFlag: Int,
        modVk: Int,
        current: StickyModState,
        setter: (StickyModState) -> Unit
    ) {
        val next = if (current == StickyModState.LOCKED) StickyModState.OFF else StickyModState.LOCKED
        touchOverlayView?.performHapticFeedback(HapticFeedbackConstants.LONG_PRESS)
        setStickyModifierState(modFlag, modVk, current, next, setter)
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

    var surfaceSize by remember { mutableStateOf(1080f to 1920f) }

    val fittedSize = DesktopSize.matching(rootSizePx.width / density.density, rootSizePx.height / density.density,
        options.touchMode == TouchControlMode.TRACKPAD_RELATIVE, maxOf(options.width, options.height))
    val autoFit = fitWindow && options.displayMode.isVirtualMode()
    val launchFit by rememberUpdatedState(if (autoFit) fittedSize else null)
    var requestedFit by remember { mutableStateOf<DesktopSize?>(null) }

    // Connect via Native FastDesk Core (fastdesk-core/1) first with automatic transparent Apollo/Moonlight fallback
    LaunchedEffect(
        options.width,
        options.height,
        options.fps,
        options.chroma444,
        options.preset,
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
            val rightDown = BUTTON_RIGHT in keysDown
            keysDown = emptySet()
            val touchReleases = buildList {
                if (rightDown) add(MoonlightInputEventDto(kind = "mouse_button", action = BUTTON_ACTION_RELEASE, button = BUTTON_RIGHT))
                val dragRaw = NativeCore.touchSetDragLockJson(touchHandle, false)
                if (dragRaw != "[]") {
                    runCatching {
                        NativeCore.json.decodeFromString<List<MoonlightInputEventDto>>(dragRaw)
                    }.getOrNull()?.let(::addAll)
                }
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
        val moonlightFallback = StreamStartRequestDto(
            host_ip = "127.0.0.1",
            media_http_port = tunnel.local_media_http_port,
            media_https_port = tunnel.local_media_https_port,
            rtsp_port = tunnel.local_rtsp_port,
            sidecar_base_url = tunnel.sidecarBaseUrl(),
            trust_token = config.trustToken,
            device_name = Build.MODEL.ifBlank { "FastDesk Android" },
            storage_dir = context.filesDir.absolutePath,
            width = video.width,
            height = video.height,
            fps = video.fps,
            bitrate_kbps = video.bitrateKbps(),
            chroma444 = video.chroma444,
            virtual_display = useVirtualDisplay,
            wire_format = 1
        )
        val savedUnlockPw = if (tunnel.link_mode == "guest") null else SecurePasswordStore.getPassword(
            context,
            peer.endpoint_id.ifBlank { peer.device_id }
        )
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
            bitrate_kbps = video.bitrateKbps(),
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
            unlock_password = savedUnlockPw?.ifEmpty { null },
            wire_format = 1,
            fallback_moonlight = if (tunnel.link_mode == "guest") null else moonlightFallback
        )
        // Each attempt owns its decoder reader. Never replay an unlock password
        // or silently switch protocols after an established Core session drops.
        var established = false
        val reconnect = ReconnectPlan()
        usingCompatibleVideo = plan.startInCompatibility
        var compatibility = false
        while (isActive) {
            val request = if (compatibility) coreReq.compatibleVideo().copy(fps = plan.compatibleFps, automatic = established) else if (established) coreReq.copy(
                unlock_password = null, fallback_moonlight = null, automatic = true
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
                    status_text = launchResult?.error ?: words("无法启动视频流，请检查连接配置后重试", "Could not start the picture. Check the connection and try again.")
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
                                context.getSystemService(android.content.ClipboardManager::class.java)
                                    .setPrimaryClip(android.content.ClipData.newPlainText("FastDesk", copied))
                            }.isSuccess) toastMsg = words("已复制到这台设备", "Copied to this device")
                        }
                        // Keep the complete sample for readiness and reconnect decisions.
                        // Publish counts only as a first-frame flag and stats only to visible UI.
                        val hud = options.showTopHud && !showControlCenter
                        val route = hud || showQuickMenu || showTerminal || st.frames_received == 0L
                        streamStatus = st.copy(
                            connection_events = emptyList(), clipboardWaiting = false,
                            frames_received = if (st.frames_received > 0) 1L else 0L, idr_frames = 0L,
                            live_fps = if (hud) st.live_fps else 0f,
                            bitrate_mbps = if (hud) st.bitrate_mbps else 0f,
                            rtt_ms = if (route) st.rtt_ms else 0,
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

    LaunchedEffect(options.touchMode) {
        releaseKeyboard()
        releaseTouches()
        prefs.edit().putInt("remote.touch.layout", options.touchMode.code).apply()
        NativeCore.touchResetZoomJson(touchHandle)
        zoom = 1f
        panX = 0f
        panY = 0f
    }

    val effectiveStreamW = streamStatus?.width?.takeIf { it > 0 } ?: if (usingCompatibleVideo) 1280 else options.width
    val effectiveStreamH = streamStatus?.height?.takeIf { it > 0 } ?: if (usingCompatibleVideo) 720 else options.height
    SideEffect {
        inputDispatcher.pictureWidth = effectiveStreamW
        inputDispatcher.pictureHeight = effectiveStreamH
    }
    val latestStreamSize by rememberUpdatedState(effectiveStreamW to effectiveStreamH)
    val latestZoom by rememberUpdatedState(zoom)
    val latestPanX by rememberUpdatedState(panX)
    val latestPanY by rememberUpdatedState(panY)
    val latestShowQuickMenu by rememberUpdatedState(showQuickMenu)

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
        val limitX = if (zoom > 1f) effectiveStreamW * fit * zoom / 2f else 0f
        val limitY = if (zoom > 1f) effectiveStreamH * fit * zoom / 2f else 0f
        panX = panX.coerceIn(-limitX, limitX)
        panY = panY.coerceIn(-limitY, limitY)
    }

    // Ticks let go of the button after a tap and between edge strokes.
    LaunchedEffect(touchHandle) {
        while (true) {
            delay(40)
            val jsonStr = NativeCore.touchTickLongPressJson(touchHandle, android.os.SystemClock.uptimeMillis())
            if (jsonStr != "[]") {
                val evs = runCatching {
                    NativeCore.json.decodeFromString<List<MoonlightInputEventDto>>(jsonStr)
                }.getOrDefault(emptyList())
                if (evs.isNotEmpty()) applyTouch(evs)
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
            showFnRow = false
            showMacroRow = false
            softwareKeyboard?.hide()
            return@LaunchedEffect
        }
        if (systemKeyboardActive) {
            showQuickMenu = false
            runCatching { kbdFocusRequester.requestFocus() }
            softwareKeyboard?.show()
            delay(60)
            if (systemKeyboardActive) {
                runCatching { kbdFocusRequester.requestFocus() }
                softwareKeyboard?.show()
            }
        } else {
            kbdFieldValue = TextFieldValue(" ", TextRange(1))
            showFnRow = false
            showMacroRow = false
            releaseAllStickyModifiers()
            softwareKeyboard?.hide()
            runCatching { canvasFocusRequester.requestFocus() }
        }
    }

    // Auto-dim the floating ball after 3s idle so the remote canvas stays unobstructed
    LaunchedEffect(ballInteractionNonce, showQuickMenu, isDraggingBall, systemKeyboardActive) {
        if (showQuickMenu || isDraggingBall || systemKeyboardActive) {
            ballDimmed = false
        } else {
            ballDimmed = false
            delay(3_000L)
            ballDimmed = true
        }
    }

    // Back dismisses native keyboard strip or quick-action bar before leaving stream
    BackHandler(enabled = !showTerminal && (systemKeyboardActive || showQuickMenu)) {
        if (systemKeyboardActive) {
            systemKeyboardActive = false
        } else if (showQuickMenu) {
            showQuickMenu = false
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
        if (peer.isMacOs()) sendKeyTap(0x43, MOD_META) else sendKeyTap(0x2D, MOD_CTRL or MOD_EXTENDED)
    }

    fun sendShortcut(name: String, label: String) {
        val raw = NativeCore.shortcutEventsJson(name)
        val sticky = activeStickyMask()
        val evs = runCatching {
            NativeCore.json.decodeFromString<List<MoonlightInputEventDto>>(raw)
        }.getOrDefault(emptyList()).map { ev ->
            if (sticky != 0 && ev.kind == "keyboard") {
                ev.copy(modifiers = ev.modifiers or sticky)
            } else {
                ev
            }
        }
        inputDispatcher.sendEvents(evs)
        consumeOneShotStickyModifiers()
        toastMsg = words("已发送 $label", "Sent $label")
    }

    fun sendKeyChord(
        vks: List<Pair<Int, Int>>,
        label: String? = null
    ) {
        val events = mutableListOf<MoonlightInputEventDto>()
        var heldMods = activeStickyMask()
        for ((vk, modFlag) in vks) {
            heldMods = heldMods or modFlag
            events.add(
                MoonlightInputEventDto(
                    kind = "keyboard",
                    vk = vk.toShort(),
                    down = true,
                    modifiers = heldMods
                )
            )
        }
        for ((vk, modFlag) in vks.reversed()) {
            events.add(
                MoonlightInputEventDto(
                    kind = "keyboard",
                    vk = vk.toShort(),
                    down = false,
                    modifiers = heldMods and modFlag.inv()
                )
            )
            heldMods = heldMods and modFlag.inv()
        }
        inputDispatcher.sendEvents(events)
        consumeOneShotStickyModifiers()
        if (!label.isNullOrBlank()) {
            toastMsg = words("已发送 $label", "Sent $label")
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
                scope.launch { toastMsg = words("文本输入失败: ${res.error}", "Could not send the text: ${res.error}") }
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
    val linkDotColor = when (liveLinkMode) {
        "lan", "campus" -> Color(0xFF22C55E)
        "relay" -> Color(0xFFF59E0B)
        else -> Color(0xFF3B82F6)
    }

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
                toastMsg = if (next) words("防窥已开启", "Privacy screen on") else words("防窥已关闭", "Privacy screen off")
            } else {
                options = options.copy(privacyScreen = prev)
                toastMsg = res?.error ?: words("防窥切换失败", "Could not change the privacy screen")
            }
        }
    }

    fun resetViewportZoom() {
        val raw = NativeCore.touchResetZoomJson(touchHandle)
        val ev = runCatching {
            NativeCore.json.decodeFromString(MoonlightInputEventDto.serializer(), raw)
        }.getOrNull()
        if (ev != null) {
            zoom = ev.zoom
            panX = ev.pan_x
            panY = ev.pan_y
        }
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
            options = options.copy(activeDisplayId = display.id)
            resetViewportZoom()
            return true
        } finally {
            switchingDisplay = false
        }
    }

    val latestToggleSystemKeyboard by rememberUpdatedState(newValue = {
        showQuickMenu = false
        systemKeyboardActive = !systemKeyboardActive
        ballInteractionNonce++
    })

    // Keep the video, native touch overlay and external pointer in one coordinate space.
    // Let the picture extend below the gesture indicator. Keep three-button
    // navigation, portrait camera and status bar outside the touch coordinates.
    val nav = WindowInsets.navigationBars
    val bottom = nav.getBottom(density)
    val navSpace = if (bottom > with(density) { 32.dp.roundToPx() }) bottom else 0
    val safeInsets = WindowInsets.statusBars.only(WindowInsetsSides.Top)
        .union(WindowInsets.displayCutout.only(WindowInsetsSides.Vertical))
        .union(nav.only(WindowInsetsSides.Horizontal))
        .union(WindowInsets(bottom = navSpace))
    val safeIme = WindowInsets.ime.exclude(safeInsets).getBottom(density)
    val keyboardVisible = systemKeyboardActive && !showTerminal
    // Landscape IMEs can leave less than 100 dp above the keys. Use the
    // letterbox space beside the video instead of stacking more rows under it.
    val availableHeight = (rootSizePx.height - safeIme).coerceAtLeast(0)
    val sideDock = keyboardVisible && safeIme > 0 && rootSizePx.width > 3 * availableHeight
    val dockWidth = with(density) { (rootSizePx.width * 0.4f).toDp().coerceAtMost(320.dp) }
    val landscape = rootSizePx.width > rootSizePx.height
    val separate = options.touchMode == TouchControlMode.TRACKPAD_RELATIVE
    val railWidth = if (landscape && separate) 64.dp else 0.dp
    val inputWidth = rootSizePx.width - with(density) { railWidth.roundToPx() } -
        if (sideDock) with(density) { dockWidth.roundToPx() } else 0
    val inputHeight = availableHeight - if (keyboardVisible && !sideDock) accessoryHeightPx else 0
    val typing = keyboardVisible && safeIme > 0
    val pad = TrackpadLayout(inputWidth / density.density, inputHeight / density.density,
        effectiveStreamW, effectiveStreamH, zoom, separate, landscape, typing)

    var savedView by remember(streamGeneration) { mutableStateOf<TypingViewport?>(null) }
    LaunchedEffect(typing, inputWidth, inputHeight, effectiveStreamW, effectiveStreamH, streamGeneration) {
        val saved = savedView
        if ((!typing && saved == null) || inputHeight <= 1 || inputWidth <= 1) return@LaunchedEffect
        val before = saved ?: TypingViewport(zoom, panX, panY)
        val target = if (typing) {
            savedView = before
            val oldWidth = rootSizePx.width / density.density - railWidth.value
            val oldHeight = rootSizePx.height / density.density
            val oldPad = TrackpadLayout(oldWidth, oldHeight, effectiveStreamW, effectiveStreamH,
                before.zoom, separate, landscape)
            val originalFit = minOf((oldWidth - oldPad.right) / effectiveStreamW,
                (oldHeight - oldPad.bottom) / effectiveStreamH)
            before.focused(pad.maxVideoWidth, pad.maxVideoHeight, effectiveStreamW, effectiveStreamH,
                originalFit, inputDispatcher.pointerX, inputDispatcher.pointerY)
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
        zoom = next.zoom
        panX = next.pan_x
        panY = next.pan_y
    }

    val fitTarget = if (autoFit) fittedSize else null
    LaunchedEffect(fitTarget, pictureReady, streamGeneration, streamStatus?.activeDisplayId,
        options.displayMode, usingCompatibleVideo, isCoreEngine) {
        if (!pictureReady || !isCoreEngine || usingCompatibleVideo || !options.displayMode.isVirtualMode()
            || (fitTarget == null && requestedFit == null) || streamGeneration == 0L) return@LaunchedEffect
        delay(350)
        val target = fitTarget ?: DesktopSize(options.width, options.height)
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
    val rail = if (landscape) leftRailInset(with(density) { rootSizePx.height.toDp() }) else 0.dp
    val controls = StreamControls((inputWidth / density.density) + railWidth.value, inputHeight / density.density, landscape,
        keyboardVisible, options.touchMode, pad, options.showTopHud, rail.value)
    // The mouse keys and buttons below the pad end its surface early.
    val padEndPx by rememberUpdatedState(if (pad.bottom <= 0f) 0 else with(density) {
        (StreamControls.LIFT + StreamControls.BUTTON + StreamControls.GAP + controls.keyHeight).dp.roundToPx()
    })
    val lens = rememberVideoLens(showQuickMenu || options.showTopHud)
    val viewport = Modifier.fillMaxSize()
        .then(if (keyboardVisible) {
            Modifier.imePadding().padding(
                end = if (sideDock) dockWidth else 0.dp,
                bottom = if (sideDock) 0.dp else with(density) { accessoryHeightPx.toDp() }
            )
        } else Modifier)
        .clipToBounds()

    val inputViewport = viewport.absolutePadding(left = railWidth)
    val activity = remember(context) {
        generateSequence<Context>(context) { (it as? ContextWrapper)?.baseContext }
            .filterIsInstance<Activity>().firstOrNull()
    }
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
    val rotate: () -> Unit = {
        releaseTouches()
        systemKeyboardActive = false
        showQuickMenu = false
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

    if (confirmDisconnect) {
        AlertDialog(
            onDismissRequest = { confirmDisconnect = false },
            title = { Text(stringResource(R.string.mobile_shortcuts_disconnect_title, peer.hostname)) },
            confirmButton = {
                TextButton(onClick = {
                    confirmDisconnect = false
                    onDisconnect()
                }) {
                    Text(stringResource(R.string.mobile_shortcuts_disconnect), color = MaterialTheme.colorScheme.error)
                }
            },
            dismissButton = {
                TextButton(onClick = { confirmDisconnect = false }) {
                    Text(stringResource(R.string.mobile_action_cancel))
                }
            }
        )
    }

    if (showGestureHelp) {
        AlertDialog(
            onDismissRequest = { showGestureHelp = false },
            title = { Text(stringResource(R.string.mobile_shortcuts_gesture_guide)) },
            text = { Text(stringResource(R.string.mobile_pad_help), Modifier.verticalScroll(rememberScrollState())) },
            confirmButton = { TextButton(onClick = { showGestureHelp = false }) { Text(words("知道了", "OK")) } }
        )
    }

    Box(
        modifier = Modifier
            .fillMaxSize()
            .background(MaterialTheme.colorScheme.surface)
            .windowInsetsPadding(safeInsets)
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
                val swapMetaToCtrl = !peer.isMacOs() && options.swapMetaCtrlOnWindows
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
                    capsLockAsEsc = options.capsLockAsEsc,
                    swapMetaToCtrl = swapMetaToCtrl
                ) ?: return@onPreviewKeyEvent false

                val (vk, extBit) = mapped
                val isModKey = isModifierVk(vk)
                val isSpecialPcKey = isSpecialPcKeyCode(keyCode, options.capsLockAsEsc)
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
            modifier = inputViewport.videoSource(lens).absolutePadding(right = pad.right.dp, bottom = pad.bottom.dp).clipToBounds()
                .graphicsLayer {
                    val fit = minOf(size.width / effectiveStreamW, size.height / effectiveStreamH)
                    scaleX = zoom * effectiveStreamW * fit / size.width.coerceAtLeast(1f)
                    scaleY = zoom * effectiveStreamH * fit / size.height.coerceAtLeast(1f)
                    translationX = panX
                    translationY = panY
                }
        )

        // Untransformed raw touch, 3-finger quick-tap & external mouse/trackpad overlay
        AndroidView(
            factory = { ctx ->
                TouchSurface(ctx, android.view.View(ctx).apply {
                    touchOverlayView = this
                    var heldMouseButtons = 0
                    var swallowingQuickMenuDismiss = false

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
                        swallowingQuickMenuDismiss = false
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
                            if (event.actionMasked == MotionEvent.ACTION_BUTTON_PRESS && latestShowQuickMenu) {
                                showQuickMenu = false
                                ballInteractionNonce++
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
                                if (latestShowQuickMenu) {
                                    showQuickMenu = false
                                    ballInteractionNonce++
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
                            if (event.actionMasked == MotionEvent.ACTION_DOWN && latestShowQuickMenu) {
                                showQuickMenu = false
                                ballInteractionNonce++
                            }
                            return@setOnTouchListener false
                        }
                        val touchAction = event.actionMasked
                        if (touchAction == MotionEvent.ACTION_DOWN) momentum.beginTouch()
                        if (touchAction == MotionEvent.ACTION_DOWN) {
                            if (latestShowQuickMenu) {
                                swallowingQuickMenuDismiss = true
                                showQuickMenu = false
                                ballInteractionNonce++
                                return@setOnTouchListener true
                            }
                            swallowingQuickMenuDismiss = false
                        }
                        if (swallowingQuickMenuDismiss) {
                            if (touchAction == MotionEvent.ACTION_UP || touchAction == MotionEvent.ACTION_CANCEL) {
                                swallowingQuickMenuDismiss = false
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
                            v.width.toFloat(),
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

                        val pts = mutableListOf<TouchPointDto>()
                        for (i in 0 until event.pointerCount) {
                            val phase = when {
                                momentum.brakeOnly(event) -> "Cancelled"
                                actionMasked == MotionEvent.ACTION_DOWN ||
                                    (actionMasked == MotionEvent.ACTION_POINTER_DOWN && i == actionIndex) -> "Began"
                                actionMasked == MotionEvent.ACTION_UP ||
                                    (actionMasked == MotionEvent.ACTION_POINTER_UP && i == actionIndex) -> "Ended"
                                actionMasked == MotionEvent.ACTION_CANCEL -> "Cancelled"
                                else -> "Moved"
                            }
                            pts.add(
                                TouchPointDto(
                                    id = event.getPointerId(i),
                                    x = event.getX(i),
                                    y = event.getY(i),
                                    phase = phase
                                )
                            )
                        }
                        val ptsJson = NativeCore.json.encodeToString(
                            ListSerializer(TouchPointDto.serializer()),
                            pts
                        )
                        val outJson = NativeCore.touchProcessJson(
                            touchHandle,
                            ptsJson,
                            event.eventTime
                        )
                        val decoded = runCatching {
                            NativeCore.json.decodeFromString<List<MoonlightInputEventDto>>(outJson)
                        }.getOrDefault(emptyList())
                        momentum.observe(event, decoded, BUTTON_LEFT in keysDown)
                        applyTouch(decoded)
                        true
                    }
                }).apply { onKey = { button, held -> mouseKey(button, held) } }
            },
            update = { surface ->
                val ready = pictureReady && streamGeneration != 0L
                surface.place(with(density) { railWidth.roundToPx() }, listOf(controls.leftKey, controls.rightKey).map { area ->
                    if (!ready) android.graphics.Rect() else with(density) {
                        android.graphics.Rect(area.left.dp.roundToPx(), area.top.dp.roundToPx(),
                            area.right.dp.roundToPx(), area.bottom.dp.roundToPx())
                    }
                })
            },
            modifier = viewport
        )

        if (pictureReady && streamGeneration != 0L && (streamStatus?.frames_received ?: 0L) > 0L) {
            StreamTouchControls(
                viewport = viewport, pad = pad, controls = controls, rail = rail, keysDown = keysDown,
                wide = landscape, topBar = options.showTopHud, zoomed = zoom > 1.02f,
                rotate = rotate, keyboard = { latestToggleSystemKeyboard() },
                strip = { event -> momentum.strip(event, BUTTON_LEFT in keysDown) },
                fit = {
                    momentum.stop()
                    if (zoom > 1.02f) {
                        resetViewportZoom()
                    } else {
                        val x = pad.maxVideoWidth / effectiveStreamW
                        val y = pad.maxVideoHeight / effectiveStreamH
                        val fill = maxOf(x, y) / minOf(x, y).coerceAtLeast(Float.MIN_VALUE)
                        val raw = NativeCore.touchApplyPinchPanJson(touchHandle, fill / zoom, -panX, -panY)
                        val change = runCatching {
                            NativeCore.json.decodeFromString(MoonlightInputEventDto.serializer(), raw)
                        }.getOrNull()
                        if (change != null) {
                            zoom = change.zoom
                            panX = change.pan_x
                            panY = change.pan_y
                        }
                    }
                }
            )
        }
        if (switchingDisplay && !showControlCenter) {
            CircularProgressIndicator(Modifier.align(Alignment.Center).size(32.dp))
        }
        val failed = streamStatus?.stage == "error" || streamStatus?.stage == "stopped"
        LaunchedEffect(pictureReady, trace) {
            if (pictureReady && trace.backdrop != null) {
                delay(240)
                trace.backdrop = null
            }
        }
        androidx.compose.animation.AnimatedVisibility(
            visible = !failed && !reconnecting && !pictureReady,
            enter = androidx.compose.animation.EnterTransition.None,
            exit = if (pictureReady) fadeOut(tween(240)) else androidx.compose.animation.ExitTransition.None
        ) {
            ConnectionTimeline(trace, if (liveLinkMode == "guest") "" else liveLinkBadge)
        }
        if (failed || reconnecting) {
            Surface(
                color = Color.Transparent,
                contentColor = Color.White,
                modifier = Modifier
                    // Leave the last picture readable while the connection returns.
                    .align(if (reconnecting) Alignment.TopCenter else Alignment.Center)
                    .padding(horizontal = 32.dp, vertical = 12.dp)
                    .glass(overVideo = true)
            ) {
                Column(
                    modifier = Modifier.verticalScroll(rememberScrollState()).padding(horizontal = 16.dp, vertical = 12.dp),
                    horizontalAlignment = Alignment.CenterHorizontally,
                    verticalArrangement = Arrangement.spacedBy(10.dp)
                ) {
                    if (reconnecting) {
                        Text(
                            if (NetworkChangeNotifications.online) words("正在重新连接", "Reconnecting")
                            else words("没有网络，恢复后自动重连", "No network. Reconnects when it returns"),
                            color = Color.White
                        )
                        Row(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                            Button(onClick = { NetworkChangeNotifications.nudges.incrementAndGet() }) {
                                Text(words("立即重试", "Try now"))
                            }
                            OutlinedButton(onClick = { reconnectCancelled = true }) {
                                Text(words("取消重连", "Stop reconnecting"), color = Color.White)
                            }
                        }
                    } else if (failed) {
                        val takenOver = streamStatus?.takenOverBy?.let { name ->
                            if (name.isEmpty()) words("已被另一台设备接手", "Taken over by another device")
                            else words("已被 $name 接手", "Taken over by $name")
                        }
                        Icon(
                            Icons.Outlined.WarningAmber,
                            contentDescription = null,
                            tint = Color(0xFFF59E0B),
                            modifier = Modifier.size(28.dp)
                        )
                        Text(
                            takenOver ?: streamStatus?.status_text?.ifBlank { words("视频流连接失败", "Could not connect") } ?: words("视频流连接失败", "Could not connect"),
                            color = Color.White,
                            fontSize = 14.sp,
                            fontWeight = FontWeight.Medium
                        )
                        Row {
                            Button(onClick = { reconnectCancelled = false; retryToken++ }) {
                                Text(if (takenOver != null) words("接回", "Take back") else words("重试连接", "Try again"))
                            }
                            TextButton(onClick = onDisconnect) { Text(words("返回", "Back"), color = Color.White) }
                        }
                        Row(Modifier.horizontalScroll(rememberScrollState())) {
                            TextButton(onClick = { showTerminal = true }) { Text(words("终端", "Terminal"), color = Color.White) }
                            TextButton(onClick = { showFiles = true }) { Text(words("文件", "Files"), color = Color.White) }
                            TextButton(onClick = { showClipboard = true }) { Text(words("剪贴板", "Clipboard"), color = Color.White) }
                        }

                    }
                }
            }
        }

        if (options.showTopHud) {
            val st = streamStatus
            val codec = st?.codec?.takeIf { it.isNotBlank() }
                ?: if (options.videoCodec() == "h264") "H.264" else "HEVC"
            val telemetry = if (st != null && st.live_fps > 0.5f) {
                String.format(
                    "%d×%d · %.0f fps · %.1f Mbps · %s",
                    effectiveStreamW, effectiveStreamH, st.live_fps, st.bitrate_mbps, codec
                )
            } else {
                "${effectiveStreamW}×${effectiveStreamH} · ${st?.target_fps ?: options.fps} Hz · $codec"
            }
            StreamTopBar(
                lens = lens,
                modifier = Modifier.align(Alignment.TopCenter).statusBarsPadding()
                    .padding(top = 8.dp, start = 10.dp, end = 10.dp),
                hostname = peer.hostname,
                route = liveLinkBadge,
                telemetry = telemetry,
                locked = st?.desktopState == "lock_screen",
                zoomed = zoom > 1.02f,
                onUnlock = { showQuickUnlock = true },
                onReset = { resetViewportZoom() },
                onTerminal = { showTerminal = true },
                onFiles = { showFiles = true },
                onClipboard = { showClipboard = true },
                onControls = { showControlCenter = true },
                onDisconnect = { confirmDisconnect = true },
                onHide = { options = options.copy(showTopHud = false) }
            )
        } else if (zoom > 1.02f || streamStatus?.desktopState == "lock_screen") {
            Row(
                modifier = Modifier.align(Alignment.TopCenter).statusBarsPadding().padding(top = 8.dp),
                horizontalArrangement = Arrangement.spacedBy(8.dp)
            ) {
                if (streamStatus?.desktopState == "lock_screen") {
                    FilledIconButton(
                        onClick = { showQuickUnlock = true },
                        modifier = Modifier.size(48.dp)
                    ) {
                        Icon(Icons.Outlined.LockOpen, stringResource(R.string.mobile_device_unlock))
                    }
                }
                if (zoom > 1.02f) {
                    Button(
                        onClick = { resetViewportZoom() },
                        modifier = Modifier.heightIn(min = 48.dp),
                        colors = ButtonDefaults.buttonColors(containerColor = StreamChrome, contentColor = Color.White)
                    ) {
                        Icon(Icons.Outlined.ZoomOutMap, stringResource(R.string.mobile_reset_zoom), Modifier.size(18.dp))
                        Spacer(Modifier.width(6.dp))
                        Text(String.format("%.1f×", zoom))
                    }
                }
            }
        }

        if (toastMsg != null) {
            Surface(
                color = Color(0xD9111318),
                shape = RoundedCornerShape(999.dp),
                border = BorderStroke(0.5.dp, Color.White.copy(alpha = 0.14f)),
                modifier = Modifier
                    .align(Alignment.TopCenter)
                    .statusBarsPadding()
                    .padding(top = if (options.showTopHud) 68.dp else 14.dp)
            ) {
                Text(
                    toastMsg ?: "",
                    color = Color.White,
                    fontSize = 12.sp,
                    modifier = Modifier.padding(horizontal = 14.dp, vertical = 6.dp)
                )
            }
            LaunchedEffect(toastMsg) {
                delay(1800)
                toastMsg = null
            }
        }

        // Single slim PC-key accessory strip docked directly on top of the native Android IME
        AnimatedVisibility(
            visible = keyboardVisible,
            enter = fadeIn(tween(140)) + slideInVertically(tween(160)) { it / 2 },
            exit = fadeOut(tween(120)) + slideOutVertically(tween(140)) { it / 2 },
            modifier = Modifier
                .align(if (sideDock) Alignment.BottomEnd else Alignment.BottomCenter)
                .then(if (sideDock) Modifier.width(dockWidth) else Modifier.fillMaxWidth())
                .navigationBarsPadding()
                .imePadding()
        ) {
            Column(
                modifier = Modifier.fillMaxWidth().onSizeChanged { accessoryHeightPx = it.height },
                horizontalAlignment = Alignment.CenterHorizontally
            ) {
                val composingText = kbdFieldValue.text.removePrefix(" ")
                if (composingText.isNotEmpty() && kbdFieldValue.composition != null &&
                    !(sideDock && (showFnRow || showMacroRow))) {
                    Surface(
                        color = Color(0xDC161922),
                        shape = RoundedCornerShape(10.dp),
                        border = BorderStroke(0.75.dp, Color(0xFF3B82F6).copy(alpha = 0.65f)),
                        modifier = Modifier.padding(bottom = 6.dp)
                    ) {
                        Text(
                            text = composingText,
                            maxLines = 1,
                            color = Color.White,
                            fontSize = 12.sp,
                            modifier = Modifier.padding(horizontal = 12.dp, vertical = 4.dp)
                        )
                    }
                }

                // Expandable F1–F12 row (keeps Ctrl/Alt/Win/Shift simultaneously accessible below)
                AnimatedVisibility(visible = showFnRow) {
                    Surface(
                        color = Color(0xE614171F),
                        modifier = Modifier.fillMaxWidth()
                    ) {
                        Column {
                            HorizontalDivider(color = Color.White.copy(alpha = 0.10f), thickness = 0.5.dp)
                            Row(
                                modifier = Modifier
                                    .fillMaxWidth()
                                    .horizontalScroll(rememberScrollState())
                                    .padding(horizontal = 6.dp, vertical = 5.dp),
                                horizontalArrangement = Arrangement.spacedBy(5.dp),
                                verticalAlignment = Alignment.CenterVertically
                            ) {
                                for (fn in 1..12) {
                                    AccessoryKeyButton(label = "F$fn") {
                                        sendKeyTap(0x70 + (fn - 1))
                                    }
                                }
                            }
                        }
                    }
                }

                // Optional clean user-macro sub-row (only visible when toggled)
                AnimatedVisibility(visible = showMacroRow) {
                    Surface(
                        color = Color(0xE614171F),
                        modifier = Modifier.fillMaxWidth()
                    ) {
                        Column {
                            HorizontalDivider(color = Color.White.copy(alpha = 0.10f), thickness = 0.5.dp)
                            Row(
                                modifier = Modifier
                                    .fillMaxWidth()
                                    .horizontalScroll(rememberScrollState())
                                    .padding(horizontal = 6.dp, vertical = 5.dp),
                                horizontalArrangement = Arrangement.spacedBy(5.dp),
                                verticalAlignment = Alignment.CenterVertically
                            ) {
                                customMacros.forEach { macro ->
                                    Surface(
                                        color = Color(0xFF2563EB).copy(alpha = 0.28f),
                                        shape = RoundedCornerShape(7.dp),
                                        border = BorderStroke(0.5.dp, Color(0xFF60A5FA).copy(alpha = 0.45f)),
                                        modifier = Modifier
                                            .height(30.dp)
                                            .clickable {
                                                if (macro.command.isNotEmpty()) {
                                                    sendUnicodeTextViaSidecar(macro.command)
                                                    toastMsg = words("已输入 ${macro.label}", "Typed ${macro.label}")
                                                }
                                            }
                                    ) {
                                        Row(
                                            modifier = Modifier.padding(start = 9.dp, end = 5.dp),
                                            verticalAlignment = Alignment.CenterVertically,
                                            horizontalArrangement = Arrangement.spacedBy(4.dp)
                                        ) {
                                            Text(
                                                text = macro.label,
                                                color = Color.White,
                                                fontSize = 11.5.sp,
                                                maxLines = 1
                                            )
                                            Icon(
                                                imageVector = Icons.Outlined.Close,
                                                contentDescription = words("删除宏", "Delete macro"),
                                                tint = Color.White.copy(alpha = 0.65f),
                                                modifier = Modifier
                                                    .size(13.dp)
                                                    .clickable {
                                                        persistCustomMacros(customMacros.filterNot { it.id == macro.id })
                                                    }
                                            )
                                        }
                                    }
                                }
                                AccessoryKeyButton(label = words("+ 添加宏", "+ Add macro")) {
                                    showAddMacroDialog = true
                                }
                            }
                        }
                    }
                }

                // Single slim docked PC-key accessory strip
                Surface(
                    color = Color(0xEC12151C),
                    modifier = Modifier.fillMaxWidth()
                ) {
                    Column {
                        HorizontalDivider(color = Color.White.copy(alpha = 0.14f), thickness = 0.5.dp)
                        Row(
                            modifier = Modifier
                                .fillMaxWidth()
                                .height(42.dp)
                                .padding(start = 6.dp, end = 4.dp),
                            verticalAlignment = Alignment.CenterVertically
                        ) {
                            Row(
                                modifier = Modifier
                                    .weight(1f)
                                    .horizontalScroll(rememberScrollState()),
                                horizontalArrangement = Arrangement.spacedBy(5.dp),
                                verticalAlignment = Alignment.CenterVertically
                            ) {
                                AccessoryKeyButton("Esc") { sendKeyTap(0x1B) }
                                AccessoryKeyButton("Tab") { sendKeyTap(0x09) }
                                AccessoryKeyButton(words("复制", "Copy")) { copySelection() }
                                StickyModifierKeyButton(
                                    label = "Ctrl",
                                    state = stickyCtrl,
                                    onTap = {
                                        handleStickyTap(MOD_CTRL, VK_LCONTROL, stickyCtrl) { stickyCtrl = it }
                                    },
                                    onLongPress = {
                                        handleStickyLongPress(MOD_CTRL, VK_LCONTROL, stickyCtrl) { stickyCtrl = it }
                                    }
                                )
                                StickyModifierKeyButton(
                                    label = "Alt",
                                    state = stickyAlt,
                                    onTap = {
                                        handleStickyTap(MOD_ALT, VK_LMENU, stickyAlt) { stickyAlt = it }
                                    },
                                    onLongPress = {
                                        handleStickyLongPress(MOD_ALT, VK_LMENU, stickyAlt) { stickyAlt = it }
                                    }
                                )
                                StickyModifierKeyButton(
                                    label = if (peer.isMacOs()) "⌘" else "Win",
                                    state = stickyMeta,
                                    onTap = {
                                        handleStickyTap(MOD_META, VK_LWIN, stickyMeta) { stickyMeta = it }
                                    },
                                    onLongPress = {
                                        handleStickyLongPress(MOD_META, VK_LWIN, stickyMeta) { stickyMeta = it }
                                    }
                                )
                                StickyModifierKeyButton(
                                    label = "Shift",
                                    state = stickyShift,
                                    onTap = {
                                        handleStickyTap(MOD_SHIFT, VK_LSHIFT, stickyShift) { stickyShift = it }
                                    },
                                    onLongPress = {
                                        handleStickyLongPress(MOD_SHIFT, VK_LSHIFT, stickyShift) { stickyShift = it }
                                    }
                                )
                                AccessoryKeyButton("←") { sendKeyTap(0x25, MOD_EXTENDED) }
                                AccessoryKeyButton("↑") { sendKeyTap(0x26, MOD_EXTENDED) }
                                AccessoryKeyButton("↓") { sendKeyTap(0x28, MOD_EXTENDED) }
                                AccessoryKeyButton("→") { sendKeyTap(0x27, MOD_EXTENDED) }
                                AccessoryKeyButton("Del") { sendKeyTap(0x2E, MOD_EXTENDED) }
                                AccessoryKeyButton("Fn", active = showFnRow) {
                                    showFnRow = !showFnRow
                                    if (showFnRow) showMacroRow = false
                                }
                                AccessoryKeyButton(words("宏", "Macros"), active = showMacroRow) {
                                    showMacroRow = !showMacroRow
                                    if (showMacroRow) showFnRow = false
                                }
                            }

                            Box(
                                modifier = Modifier
                                    .padding(horizontal = 4.dp)
                                    .width(0.75.dp)
                                    .height(22.dp)
                                    .background(Color.White.copy(alpha = 0.16f))
                            )

                            IconButton(
                                onClick = { systemKeyboardActive = false },
                                modifier = Modifier.size(34.dp)
                            ) {
                                Icon(
                                    imageVector = Icons.Outlined.KeyboardHide,
                                    contentDescription = stringResource(R.string.mobile_shortcuts_hide_keyboard),
                                    tint = Color.White.copy(alpha = 0.90f),
                                    modifier = Modifier.size(19.dp)
                                )
                            }
                        }
                    }
                }
            }
        }

        // Draggable edge shortcuts
        if (!systemKeyboardActive && !showTerminal && rootSizePx.width > 0 && rootSizePx.height > 0) {
            // Insets have already been consumed by the stream root.
            val ballSizeDp = StreamControls.BUTTON.dp
            val ballSizePx = with(density) { ballSizeDp.toPx() }
            // Centers in dp to the top left corner in pixels.
            fun corner(center: Offset) = (center - Offset(StreamControls.BUTTON / 2, StreamControls.BUTTON / 2)) * density.density
            val travel = controls.travel
            val wanted = if (movedShortcut) Offset(travel.left + travel.width * ballXFraction, travel.top + travel.height * ballYFraction)
                else controls.slot ?: Offset(travel.right, if (landscape) travel.bottom else travel.top + travel.height * 0.56f)
            val home = corner(controls.rest(wanted))
            val snappedX = home.x
            val snappedY = home.y
            // It springs to its edge after a drag. A new layout places it at once.
            val settled = remember(rootSizePx) { Animatable(home, Offset.VectorConverter) }
            val latestSettled by rememberUpdatedState(settled)

            if (pictureReady && overview == null) {
                val display = corner(controls.display)
                Box(Modifier.absoluteOffset { IntOffset(display.x.roundToInt(), display.y.roundToInt()) }) {
                    DisplayShortcut(stringResource(R.string.mobile_screen), isCoreEngine, switchingDisplay,
                        canPreview = liveLinkMode != "guest",
                        onOverview = { releaseTouches(); overview = it },
                        onSelect = { display ->
                            scope.launch {
                                if (!switchDisplay(display)) toastMsg = context.getString(R.string.mobile_switch_failed)
                            }
                        },
                        onSettings = { openDisplays = true; showControlCenter = true })
                }
            }
            val latestMin by rememberUpdatedState(corner(travel.topLeft))
            val latestMax by rememberUpdatedState(corner(travel.bottomRight))

            val animateMotion = android.animation.ValueAnimator.areAnimatorsEnabled()
            LaunchedEffect(settled, home, isDraggingBall) {
                if (isDraggingBall) return@LaunchedEffect
                if (animateMotion) settled.animateTo(home, spring(0.78f, 380f)) else settled.snapTo(home)
            }
            val ballAlpha by animateFloatAsState(
                targetValue = if (ballDimmed && !showQuickMenu && !isDraggingBall) 0.76f else 0.96f,
                animationSpec = if (animateMotion) tween(durationMillis = 320) else snap(),
                label = "floatingBallAlpha"
            )

            val shortcutLabel = stringResource(
                if (showQuickMenu) R.string.mobile_shortcuts_close else R.string.mobile_shortcuts_open
            )
            // Full-screen gesture-swallowing scrim: tap, press+drag, or long-press outside
            // collapses the quick-action bar with zero input leaking to the remote canvas.
            if (showQuickMenu) {
                Box(
                    modifier = Modifier
                        .fillMaxSize()
                        .pointerInput(Unit) {
                            awaitEachGesture {
                                val down = awaitFirstDown(requireUnconsumed = false)
                                down.consume()
                                while (true) {
                                    val ev = awaitPointerEvent()
                                    ev.changes.forEach { it.consume() }
                                    if (ev.changes.none { it.pressed }) break
                                }
                                showQuickMenu = false
                                ballInteractionNonce++
                            }
                        }
                )

                val isPointerMode = options.touchMode != TouchControlMode.DIRECT_TOUCH
                val keyboardLabel = stringResource(R.string.mobile_shortcuts_keyboard)
                val copyLabel = words("复制", "Copy")
                val modeLabel = stringResource(when (options.touchMode) {
                    TouchControlMode.DIRECT_TOUCH -> R.string.mobile_shortcuts_touch
                    TouchControlMode.TRACKPAD_RELATIVE -> R.string.mobile_pad_bottom
                    TouchControlMode.FULL_TRACKPAD -> R.string.mobile_pad_full
                })
                val moreLabel = stringResource(R.string.mobile_shortcuts_more)
                StreamQuickBar(
                    lens = lens,
                    labelWidths = quickBarLabelWidths(keyboardLabel, copyLabel, modeLabel, moreLabel),
                    ballTop = snappedY.roundToInt(),
                    ballSize = ballSizePx.roundToInt(),
                    ballLeft = snappedX.roundToInt(),
                    route = liveLinkBadge
                ) {
                    QuickBarActionItem(
                        icon = Icons.Outlined.Keyboard,
                        label = keyboardLabel,
                        onClick = { latestToggleSystemKeyboard() }
                    )
                    QuickBarActionItem(
                        icon = Icons.Outlined.ContentCopy,
                        label = copyLabel,
                        onClick = {
                            showQuickMenu = false
                            copySelection()
                        }
                    )
                    var modeOpen by remember { mutableStateOf(false) }
                    Box {
                        QuickBarActionItem(
                            icon = if (isPointerMode) Icons.Outlined.Mouse else Icons.Outlined.TouchApp,
                            label = modeLabel,
                            active = isPointerMode,
                            spokenState = modeLabel,
                            onClick = { modeOpen = true }
                        )
                        DropdownMenu(expanded = modeOpen, onDismissRequest = { modeOpen = false }) {
                            for (mode in TouchControlMode.values()) {
                                val label = stringResource(when (mode) {
                                    TouchControlMode.DIRECT_TOUCH -> R.string.mobile_shortcuts_touch_mode
                                    TouchControlMode.TRACKPAD_RELATIVE -> R.string.mobile_pad_bottom_title
                                    TouchControlMode.FULL_TRACKPAD -> R.string.mobile_pad_full_title
                                })
                                DropdownMenuItem(
                                    text = { Text(label) },
                                    leadingIcon = { RadioButton(selected = options.touchMode == mode, onClick = null) },
                                    onClick = {
                                        modeOpen = false
                                        showQuickMenu = false
                                        releaseTouches()
                                        options = options.copy(touchMode = mode)
                                        toastMsg = label
                                        ballInteractionNonce++
                                    }
                                )
                            }
                        }
                    }
                    var moreOpen by remember { mutableStateOf(false) }
                    Box {
                        QuickBarActionItem(
                            icon = Icons.Outlined.MoreHoriz,
                            label = moreLabel,
                            onClick = { moreOpen = true }
                        )
                        DropdownMenu(expanded = moreOpen, onDismissRequest = { moreOpen = false }) {
                            fun dismiss() {
                                moreOpen = false
                                showQuickMenu = false
                            }
                            DropdownMenuItem(
                                text = { Text(stringResource(R.string.mobile_action_terminal)) },
                                onClick = {
                                    dismiss()
                                    showTerminal = true
                                }
                            )
                            DropdownMenuItem(
                                text = { Text(stringResource(R.string.mobile_action_files)) },
                                onClick = {
                                    dismiss()
                                    showFiles = true
                                }
                            )
                            DropdownMenuItem(
                                text = { Text(stringResource(R.string.mobile_action_clipboard)) },
                                onClick = {
                                    dismiss()
                                    showClipboard = true
                                }
                            )
                            HorizontalDivider()
                            DropdownMenuItem(
                                text = {
                                    Text(stringResource(
                                        if (options.privacyScreen) R.string.mobile_shortcuts_privacy_disable
                                        else R.string.mobile_shortcuts_privacy_enable
                                    ))
                                },
                                onClick = { dismiss(); togglePrivacyScreen() }
                            )
                            DropdownMenuItem(
                                text = {
                                    Text(stringResource(if (options.showTopHud) R.string.mobile_shortcuts_hud_hide else R.string.mobile_shortcuts_hud_show))
                                },
                                onClick = { dismiss(); options = options.copy(showTopHud = !options.showTopHud) }
                            )
                            DropdownMenuItem(
                                text = { Text(stringResource(R.string.mobile_shortcuts_control_center)) },
                                onClick = {
                                    dismiss()
                                    showControlCenter = true
                                }
                            )
                            DropdownMenuItem(
                                text = { Text(stringResource(R.string.mobile_shortcuts_gesture_guide)) },
                                onClick = {
                                    dismiss()
                                    showGestureHelp = true
                                }
                            )
                            HorizontalDivider()
                            DropdownMenuItem(
                                text = { Text(stringResource(R.string.mobile_shortcuts_disconnect), color = MaterialTheme.colorScheme.error) },
                                leadingIcon = { Icon(Icons.Outlined.PowerSettingsNew, null, tint = MaterialTheme.colorScheme.error) },
                                onClick = { dismiss(); confirmDisconnect = true }
                            )
                        }
                    }
                }
            }

            // Floating shortcuts with a live link status dot.
            Box(
                modifier = Modifier
                    // Read pointer coordinates in the placement phase. No spring,
                    // tween or screen recomposition between the hand and the button.
                    .absoluteOffset {
                        val p = if (isDraggingBall) Offset(dragBallX, dragBallY) else settled.value
                        IntOffset(p.x.roundToInt(), p.y.roundToInt())
                    }
                    .size(ballSizeDp)
                    .alpha(ballAlpha)
                    .pointerInput(Unit) {
                        val speed = VelocityTracker()
                        fun drop() {
                            // A flick goes to the edge it was thrown at.
                            val v = speed.calculateVelocity()
                            val span = latestMax - latestMin
                            movedShortcut = true
                            ballXFraction = ((dragBallX + v.x * 0.12f - latestMin.x) / span.x.coerceAtLeast(1f)).coerceIn(0f, 1f)
                            ballYFraction = ((dragBallY + v.y * 0.12f - latestMin.y) / span.y.coerceAtLeast(1f)).coerceIn(0f, 1f)
                            lastDragEndMs = System.currentTimeMillis()
                            ballInteractionNonce++
                            scope.launch {
                                latestSettled.snapTo(Offset(dragBallX, dragBallY))
                                isDraggingBall = false
                            }
                        }
                        detectDragGestures(
                            onDragStart = {
                                showQuickMenu = false
                                // Catch it where it is while it still moves to its edge.
                                dragBallX = latestSettled.value.x
                                dragBallY = latestSettled.value.y
                                isDraggingBall = true
                                speed.resetTracking()
                                ballInteractionNonce++
                            },
                            onDrag = { change, dragAmount ->
                                change.consume()
                                dragBallX = (dragBallX + dragAmount.x).coerceIn(latestMin.x, latestMax.x)
                                dragBallY = (dragBallY + dragAmount.y).coerceIn(latestMin.y, latestMax.y)
                                speed.addPosition(change.uptimeMillis, Offset(dragBallX, dragBallY))
                            },
                            onDragEnd = { drop() },
                            onDragCancel = { drop() }
                        )
                    }
            ) {
                Surface(
                    color = Color.Transparent,
                    shape = CircleShape,
                    modifier = Modifier
                        .fillMaxSize()
                        .glass(CircleShape, overVideo = true)
                        .semantics {
                            contentDescription = shortcutLabel
                            stateDescription = liveLinkBadge
                        }
                        .clickable(role = Role.Button) {
                            if (!isDraggingBall && System.currentTimeMillis() - lastDragEndMs > 180L) {
                                showQuickMenu = !showQuickMenu
                                ballInteractionNonce++
                            }
                        }
                ) {
                    Box(contentAlignment = Alignment.Center) {
                        Icon(
                            imageVector = if (showQuickMenu) Icons.Outlined.Close else Icons.Outlined.Tune,
                            contentDescription = null,
                            tint = Color.White,
                            modifier = Modifier.size(21.dp)
                        )
                    }
                }
                // Live connection status dot (Green LAN / Blue P2P / Amber Relay)
                Box(
                    modifier = Modifier
                        .align(Alignment.TopEnd)
                        .padding(3.dp)
                        .size(10.dp)
                        .clip(CircleShape)
                        .background(Color(0xFF12151C))
                        .padding(1.5.dp)
                        .clip(CircleShape)
                        .background(linkDotColor)
                )
            }
        }

        LaunchedEffect(streamGeneration, pictureReady, streamStatus?.activeDisplayId) {
            overview = null
        }
        overview?.let { snapshot ->
            BackHandler { overview = null }
            DisplayOverview(snapshot, streamGeneration, primaryTexture, dismiss = { overview = null }) { display ->
                overview = null
                if (display.id != snapshot.active_display_id) scope.launch {
                    if (!switchDisplay(display)) toastMsg = context.getString(R.string.mobile_switch_failed)
                }
            }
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
    }

    if (showControlCenter) {
        val shown = if (usingCompatibleVideo) options.withPreset(StreamPreset.SMOOTH_LOW_BANDWIDTH).copy(fps = compatibleFps) else options
        ControlCenterSheet(
            trace = trace,
            hostName = peer.hostname,
            hostOs = peer.os,
            peerEndpointId = peer.endpoint_id.ifBlank { peer.device_id },
            linkBadge = mobileRouteLabel(liveLinkMode, null),
            panelPosition = panelPosition,
            isCoreEngine = isCoreEngine,
            openDisplays = openDisplays,
            fitWindow = fitWindow,
            fittedSize = fittedSize,
            onFitWindow = {
                fitWindow = it
                prefs.edit().putBoolean("remote.fitWindow", it).apply()
            },
            onScrollSpeed = {
                momentum.speed = it
                NativeCore.touchSetScrollSpeed(touchHandle, momentum.wheelPerPixel)
            },
            switchDisplay = { switchDisplay(it) },
            sidecarBaseUrl = tunnel.sidecarBaseUrl(),
            trustToken = config.trustToken,
            options = shown,
            onOptionsChange = { updated ->
                if (updated.touchMode != options.touchMode) releaseTouches()
                if (usingCompatibleVideo && updated.preset == shown.preset && updated.fps == shown.fps) {
                    // Keep the current recovery stream alive when changing unrelated controls.
                    options = updated.copy(preset = options.preset, width = options.width, height = options.height,
                        fps = options.fps, chroma444 = options.chroma444)
                } else {
                    if (usingCompatibleVideo) retryToken++
                    options = updated
                }
            },
            onSendShortcut = { name ->
                when (name) {
                    "alt_tab" -> if (peer.isMacOs()) {
                        sendKeyChord(listOf(VK_LWIN to MOD_META, 0x09 to 0), "⌘+Tab")
                    } else {
                        sendKeyChord(listOf(VK_LMENU to MOD_ALT, 0x09 to 0), "Alt+Tab")
                    }
                    "cmd_palette" -> if (peer.isMacOs()) {
                        sendKeyChord(listOf(VK_LWIN to MOD_META, VK_LSHIFT to MOD_SHIFT, 0x50 to 0), "⌘+Shift+P")
                    } else {
                        sendKeyChord(listOf(VK_LCONTROL to MOD_CTRL, VK_LSHIFT to MOD_SHIFT, 0x50 to 0), "Ctrl+Shift+P")
                    }
                    "win_d" -> sendShortcut("win_d", "Win+D")
                    "ctrl_alt_del" -> sendShortcut("ctrl_alt_del", "Ctrl+Alt+Del")
                    else -> sendShortcut(name, name.uppercase())
                }
            },
            onDisconnect = { confirmDisconnect = true },
            onDismiss = { showControlCenter = false; openDisplays = false }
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
        )
    }

    if (showQuickUnlock) {
        val peerKey = peer.endpoint_id.ifBlank { peer.device_id }
        var quickUnlockError by remember { mutableStateOf<String?>(null) }
        UnlockDesktopDialog(
            error = quickUnlockError,
            hostName = peer.hostname,
            peerKey = peerKey,
            unlocking = quickUnlocking,
            onDismiss = { if (!quickUnlocking) showQuickUnlock = false },
            onUnlock = { password, rememberLocally ->
                if (quickUnlocking) return@UnlockDesktopDialog
                quickUnlocking = true
                quickUnlockError = null
                scope.launch {
                    try {
                        val res = withContext(Dispatchers.IO) {
                            val coreAttempt = if (isCoreEngine) {
                                runCatching {
                                    NativeCore.json.decodeFromString(
                                        UnlockDesktopResp.serializer(),
                                        NativeCore.coreUnlockDesktop(password)
                                    )
                                }.getOrNull()
                            } else {
                                null
                            }
                            if (coreAttempt?.ok == true) {
                                coreAttempt
                            } else {
                                runCatching {
                                    NativeCore.json.decodeFromString(
                                        UnlockDesktopResp.serializer(),
                                        NativeCore.sidecarUnlockDesktop(tunnel.sidecarBaseUrl(), config.trustToken, password)
                                    )
                                }.getOrElse { UnlockDesktopResp(ok = false, error = words("解锁请求失败", "The unlock request failed")) }
                            }
                        }
                        if (res.ok) {
                            if (rememberLocally) SecurePasswordStore.savePassword(context, peerKey, password)
                            showQuickUnlock = false
                            toastMsg = res.message?.ifBlank { words("已发送解锁指令", "Unlock request sent") } ?: words("已发送解锁指令", "Unlock request sent")
                        } else {
                            quickUnlockError = res.error ?: res.message ?: words("解锁失败", "Could not unlock")
                        }
                    } catch (cancelled: kotlinx.coroutines.CancellationException) {
                        throw cancelled
                    } catch (_: Exception) {
                        quickUnlockError = context.getString(R.string.unlock_failed)
                    } finally {
                        quickUnlocking = false
                    }
                }
            }
        )
    }

    if (showAddMacroDialog) {
        var labelInput by remember { mutableStateOf("") }
        var textInput by remember { mutableStateOf("") }
        AlertDialog(
            onDismissRequest = { showAddMacroDialog = false },
            title = { Text(words("添加自定义快捷宏", "Add a macro")) },
            text = {
                Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
                    OutlinedTextField(
                        value = labelInput,
                        onValueChange = { labelInput = it },
                        label = { Text(words("按钮名称（如 邮箱 / 常用路径）", "Button name, for example Email")) },
                        singleLine = true,
                        modifier = Modifier.fillMaxWidth()
                    )
                    OutlinedTextField(
                        value = textInput,
                        onValueChange = { textInput = it },
                        label = { Text(words("要输入到远端的文本", "Text to type")) },
                        singleLine = true,
                        modifier = Modifier.fillMaxWidth()
                    )
                }
            },
            confirmButton = {
                TextButton(
                    onClick = {
                        val content = textInput
                        if (content.isNotEmpty()) {
                            val lbl = labelInput.trim().ifEmpty { content.take(12) }
                            persistCustomMacros(
                                customMacros + CustomMacro(
                                    id = "macro_${System.currentTimeMillis()}",
                                    label = lbl,
                                    command = content
                                )
                            )
                        }
                        showAddMacroDialog = false
                    },
                    enabled = textInput.isNotEmpty()
                ) {
                    Text(words("保存", "Save"))
                }
            },
            dismissButton = {
                TextButton(onClick = { showAddMacroDialog = false }) {
                    Text(words("取消", "Cancel"))
                }
            }
        )
    }
}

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

@Composable
private fun AccessoryKeyButton(
    label: String,
    active: Boolean = false,
    onClick: () -> Unit
) {
    Surface(
        color = if (active) Color(0xFF2563EB) else Color.White.copy(alpha = 0.11f),
        shape = RoundedCornerShape(7.dp),
        border = BorderStroke(
            width = 0.5.dp,
            color = if (active) Color(0xFF60A5FA) else Color.White.copy(alpha = 0.14f)
        ),
        modifier = Modifier
            .height(30.dp)
            .clip(RoundedCornerShape(7.dp))
            .clickable(onClick = onClick)
    ) {
        Box(
            contentAlignment = Alignment.Center,
            modifier = Modifier.padding(horizontal = 9.dp)
        ) {
            Text(
                text = label,
                color = Color.White,
                fontSize = 11.5.sp,
                fontWeight = if (active) FontWeight.SemiBold else FontWeight.Medium,
                maxLines = 1
            )
        }
    }
}

@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun StickyModifierKeyButton(
    label: String,
    state: StickyModState,
    onTap: () -> Unit,
    onLongPress: () -> Unit
) {
    val bgColor = when (state) {
        StickyModState.OFF -> Color.White.copy(alpha = 0.11f)
        StickyModState.ONE_SHOT -> Color(0xFF2563EB)
        StickyModState.LOCKED -> Color(0xFF1D4ED8)
    }
    val borderColor = when (state) {
        StickyModState.OFF -> Color.White.copy(alpha = 0.14f)
        StickyModState.ONE_SHOT -> Color(0xFF60A5FA)
        StickyModState.LOCKED -> Color(0xFFFBBF24)
    }
    Surface(
        color = bgColor,
        shape = RoundedCornerShape(7.dp),
        border = BorderStroke(
            width = if (state == StickyModState.LOCKED) 1.dp else 0.5.dp,
            color = borderColor
        ),
        modifier = Modifier
            .height(30.dp)
            .clip(RoundedCornerShape(7.dp))
            .combinedClickable(
                onClick = onTap,
                onLongClick = onLongPress
            )
    ) {
        Row(
            modifier = Modifier.padding(horizontal = 9.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(3.dp)
        ) {
            Text(
                text = label,
                color = Color.White,
                fontSize = 11.5.sp,
                fontWeight = if (state != StickyModState.OFF) FontWeight.SemiBold else FontWeight.Medium,
                maxLines = 1
            )
            if (state == StickyModState.LOCKED) {
                Box(
                    modifier = Modifier
                        .size(5.dp)
                        .clip(CircleShape)
                        .background(Color(0xFFFBBF24))
                )
            }
        }
    }
}
