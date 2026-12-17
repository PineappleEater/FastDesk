package com.fastdesk.mobile

import android.app.Activity
import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.content.ContextWrapper
import android.content.Intent
import android.content.pm.ActivityInfo
import android.content.res.Configuration
import android.speech.RecognizerIntent
import android.graphics.SurfaceTexture
import android.media.MediaCodec
import android.media.MediaFormat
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
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowInsetsControllerCompat
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.snap
import androidx.compose.animation.core.spring
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.slideInVertically
import androidx.compose.animation.slideOutVertically
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.focusable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.verticalScroll
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.outlined.Send
import androidx.compose.material.icons.outlined.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.text.input.VisualTransformation
import androidx.compose.ui.text.input.TransformedText
import androidx.compose.ui.text.input.OffsetMapping
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.key.onPreviewKeyEvent
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalSoftwareKeyboardController
import androidx.compose.ui.platform.LocalWindowInfo
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.viewinterop.AndroidView
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleEventObserver
import androidx.lifecycle.compose.LocalLifecycleOwner
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.job
import kotlinx.coroutines.cancelAndJoin
import kotlinx.coroutines.delay
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put
import kotlinx.coroutines.withContext
import kotlinx.serialization.builtins.ListSerializer
import kotlinx.serialization.decodeFromString
import java.nio.ByteBuffer
import java.util.concurrent.Executors
import java.util.concurrent.TimeUnit
import kotlin.math.hypot
import kotlin.math.round
import kotlin.math.roundToInt

private const val FD_FRAME_FLAG_CONFIG = 0x01
private const val FD_FRAME_FLAG_HEVC = 0x04

private const val BUTTON_ACTION_PRESS = 0x07
private const val BUTTON_ACTION_RELEASE = 0x08
private const val BUTTON_LEFT = 0x01
private const val BUTTON_MIDDLE = 0x02
private const val BUTTON_RIGHT = 0x03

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
 * Thread-safe hardware low-latency HEVC / H.264 MediaCodec wrapper bound to an Android Surface.
 * Automatically reconfigures when the negotiated codec or resolution changes.
 */
class MediaCodecVideoDecoder(
    initialWidth: Int = 2560,
    initialHeight: Int = 1600
) {
    private var codec: MediaCodec? = null
    private var activeSurface: Surface? = null
    private var currentMime: String = MediaFormat.MIMETYPE_VIDEO_HEVC
    private var currentWidth: Int = initialWidth.coerceAtLeast(64)
    private var currentHeight: Int = initialHeight.coerceAtLeast(64)
    private var cachedConfig: ByteArray? = null
    private var activeSessionGen: Long = 0L
    private var latestSessionGen: Long = 0L

    @Synchronized
    fun attachSurface(surface: Surface) {
        activeSurface = surface
        configureLocked(currentMime, currentWidth, currentHeight)
        cachedConfig?.let { queueLocked(it, 0L, true) }
        NativeCore.streamRequestIdr()
    }

    @Synchronized
    fun detachSurface() {
        releaseLocked()
        activeSurface = null
    }

    @Synchronized
    fun resetSession() {
        activeSessionGen = 0L
        releaseLocked()
        cachedConfig = null
    }

    @Synchronized
    fun beginSession(sessionGen: Long) {
        if (sessionGen <= 0L || sessionGen < latestSessionGen) return
        latestSessionGen = sessionGen
        activeSessionGen = sessionGen
        releaseLocked()
        cachedConfig = null
    }

    @Synchronized
    fun submitWirePacket(packet: ByteArray, sessionGen: Long = 0L) {
        if (sessionGen > 0L && sessionGen != activeSessionGen) return
        if (packet.size <= 17) return
        val flags = packet[0].toInt() and 0xFF
        val bb = ByteBuffer.wrap(packet, 1, 16)
        val w = bb.int
        val h = bb.int
        val ptsUs = bb.long
        val payload = packet.copyOfRange(17, packet.size)
        val isConfig = (flags and FD_FRAME_FLAG_CONFIG) != 0
        val isHevc = (flags and FD_FRAME_FLAG_HEVC) != 0
        val targetMime = if (isHevc) MediaFormat.MIMETYPE_VIDEO_HEVC else MediaFormat.MIMETYPE_VIDEO_AVC
        val targetW = if (w > 0) w else currentWidth
        val targetH = if (h > 0) h else currentHeight

        if (isConfig) {
            cachedConfig = payload
        }

        val needsReconfig = codec == null ||
            targetMime != currentMime ||
            targetW != currentWidth ||
            targetH != currentHeight
        if (needsReconfig) {
            currentMime = targetMime
            currentWidth = targetW
            currentHeight = targetH
            if (activeSurface != null) {
                configureLocked(currentMime, currentWidth, currentHeight)
                if (!isConfig) {
                    cachedConfig?.let { queueLocked(it, 0L, true) }
                }
            }
        }

        if (codec != null) {
            queueLocked(payload, ptsUs, isConfig)
        }
    }

    private fun configureLocked(mimeType: String, width: Int, height: Int) {
        releaseLocked()
        val surface = activeSurface ?: return
        val format = MediaFormat.createVideoFormat(mimeType, width, height).apply {
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
                setInteger(MediaFormat.KEY_LOW_LATENCY, 1)
            }
            setInteger(MediaFormat.KEY_OPERATING_RATE, Short.MAX_VALUE.toInt())
        }
        runCatching {
            val instance = MediaCodec.createDecoderByType(mimeType)
            instance.configure(format, surface, null, 0)
            instance.start()
            codec = instance
        }
    }

    private fun queueLocked(nalPayload: ByteArray, ptsUs: Long, isConfig: Boolean) {
        val instance = codec ?: return
        val inIdx = runCatching { instance.dequeueInputBuffer(8_000L) }.getOrDefault(-1)
        if (inIdx >= 0) {
            val buf: ByteBuffer? = instance.getInputBuffer(inIdx)
            buf?.clear()
            if (buf != null && buf.remaining() >= nalPayload.size) {
                buf.put(nalPayload)
                val flags = if (isConfig) MediaCodec.BUFFER_FLAG_CODEC_CONFIG else 0
                runCatching { instance.queueInputBuffer(inIdx, 0, nalPayload.size, ptsUs, flags) }
            }
        }
        val info = MediaCodec.BufferInfo()
        var outIdx = runCatching { instance.dequeueOutputBuffer(info, 0L) }.getOrDefault(-1)
        while (outIdx >= 0) {
            runCatching { instance.releaseOutputBuffer(outIdx, true) }
            outIdx = runCatching { instance.dequeueOutputBuffer(info, 0L) }.getOrDefault(-1)
        }
    }

    private fun releaseLocked() {
        runCatching {
            codec?.stop()
            codec?.release()
        }
        codec = null
    }

    @Synchronized
    fun release() {
        activeSessionGen = 0L
        releaseLocked()
        activeSurface = null
        cachedConfig = null
    }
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

    fun sendEvents(events: List<MoonlightInputEventDto>) {
        if (events.isEmpty() || !enabled) return
        val payload = NativeCore.json.encodeToString(
            ListSerializer(MoonlightInputEventDto.serializer()),
            events
        )
        enqueue { NativeCore.streamSendInputJson(payload) }
    }

    /**
     * Enqueues key/button release events so they still drain on `fastdesk-input` even if
     * [invalidate] is called immediately afterwards on the UI thread before stream teardown.
     */
    fun sendReleaseEvents(events: List<MoonlightInputEventDto>) {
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

@OptIn(ExperimentalFoundationApi::class)
@Composable
fun StreamScreen(
    config: WorkspaceConfig,
    peer: PeerDevice,
    tunnel: TunnelConnectResp,
    connectionMode: StreamConnectionMode,
    unlockKey: String,
    onDisconnect: () -> Unit
) = key(tunnel.session_id) {
    val context = LocalContext.current
    val density = LocalDensity.current
    val scope = rememberCoroutineScope()
    val prefs = remember { context.getSharedPreferences("fastdesk_mobile", Context.MODE_PRIVATE) }

    val physicalOnly = connectionMode == StreamConnectionMode.PHYSICAL_SCREEN
    var options by remember { mutableStateOf(connectionMode.initialOptions()) }
    var zoom by remember { mutableFloatStateOf(1f) }
    var panX by remember { mutableFloatStateOf(0f) }
    var panY by remember { mutableFloatStateOf(0f) }
    var systemKeyboardActive by remember { mutableStateOf(false) }
    var imeWasVisibleDuringSession by remember { mutableStateOf(false) }
    var showFnRow by remember { mutableStateOf(false) }
    var showMacroRow by remember { mutableStateOf(false) }
    var kbdFieldValue by remember { mutableStateOf(emptyRemoteDraft()) }
    val kbdFocusRequester = remember { FocusRequester() }
    val canvasFocusRequester = remember { FocusRequester() }
    val softwareKeyboard = LocalSoftwareKeyboardController.current

    var stickyCtrl by remember { mutableStateOf(StickyModState.OFF) }
    var stickyAlt by remember { mutableStateOf(StickyModState.OFF) }
    var stickyMeta by remember { mutableStateOf(StickyModState.OFF) }
    var stickyShift by remember { mutableStateOf(StickyModState.OFF) }
    val stickyLastTapMs = remember { HashMap<Int, Long>() }

    var showGestureHelp by remember { mutableStateOf(false) }
    var confirmDisconnect by remember { mutableStateOf(false) }
    var accessoryHeightPx by remember { mutableIntStateOf(0) }
    var reconnectAttempt by remember { mutableIntStateOf(0) }
    var reconnectCancelled by remember { mutableStateOf(false) }
    var showControlCenter by remember { mutableStateOf(false) }
    var showFiles by remember { mutableStateOf(false) }
    var showClipboard by remember { mutableStateOf(false) }
    var showTerminal by remember { mutableStateOf(false) }
    var showQuickUnlock by remember { mutableStateOf(false) }
    var quickUnlocking by remember { mutableStateOf(false) }
    var showAddMacroDialog by remember { mutableStateOf(false) }
    val windowFocused = LocalWindowInfo.current.isWindowFocused
    var toastMsg by remember { mutableStateOf<String?>(null) }
    var streamStatus by remember { mutableStateOf<StreamStatusResp?>(null) }
    var streamGeneration by remember { mutableLongStateOf(0L) }
    var retryToken by remember { mutableIntStateOf(0) }

    var rootSizePx by remember { mutableStateOf(IntSize.Zero) }
    var padExpanded by remember { mutableStateOf(true) }
    var padHeight by remember { mutableFloatStateOf(210f) }
    var fullscreen by remember { mutableStateOf(false) }
    var showSessionMenu by remember { mutableStateOf(false) }
    var showAgentIdentity by remember { mutableStateOf(false) }
    var showDisplayMenu by remember { mutableStateOf(false) }
    var profile by remember { mutableStateOf(MobileDisplayProfile.Native) }
    var appliedProfile by remember { mutableStateOf(MobileDisplayProfile.Native) }
    var currentWindow by remember { mutableStateOf<MobileWindow?>(null) }
    var windows by remember { mutableStateOf(emptyList<MobileWindow>()) }
    var pickingWindow by remember { mutableStateOf<MobileWindow?>(null) }
    var windowSwipe by remember { mutableFloatStateOf(0f) }
    var precisionDrag by remember { mutableStateOf(false) }
    var selection by remember { mutableStateOf<MobileResponse?>(null) }
    var cursor by remember { mutableStateOf(Offset(0.5f, 0.5f)) }
    var keyboardAnchor by remember { mutableStateOf(Offset(0.5f, 0.5f)) }
    var originalDisplay by remember { mutableStateOf("") }
    var windowsUpdatedAt by remember { mutableLongStateOf(0L) }
    var magnetic by remember { mutableStateOf(false) }
    val agent = remember { MobileAgentState() }
    val actions = remember(tunnel, config.trustToken) { MobileActions(tunnel, config.trustToken) }
    val displayRequests = remember { Mutex() }
    val agentRequests = remember { Mutex() }
    var agentEpoch by remember { mutableLongStateOf(0L) }
    var agentSession by remember { mutableStateOf<AgentSession?>(null) }
    val selectionRequests = remember { MobileSelectionQueue() }
    var selectionRevision by remember { mutableIntStateOf(0) }
    val landscape = LocalConfiguration.current.orientation == Configuration.ORIENTATION_LANDSCAPE

    val showInputModal = showTerminal || showControlCenter || showFiles || showClipboard ||
        showQuickUnlock || showAddMacroDialog || showGestureHelp || confirmDisconnect ||
        showSessionMenu || showDisplayMenu || showAgentIdentity || agent.visible ||
        agent.response.state == "confirm" || agent.pauseRequired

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
    var agentForeground by remember(lifecycleOwner) {
        mutableStateOf(lifecycleOwner.lifecycle.currentState.isAtLeast(Lifecycle.State.RESUMED))
    }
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
        MediaCodecVideoDecoder(initialWidth = options.width, initialHeight = options.height)
    }
    val touchHandle = remember {
        NativeCore.touchCreate(
            options.touchMode.code,
            1080f,
            1920f,
            options.width,
            options.height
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

    fun releasePrecisionDrag() {
        if (!precisionDrag) return
        precisionDrag = false
        inputDispatcher.sendReleaseEvents(listOf(
            MoonlightInputEventDto(kind = "mouse_button", action = BUTTON_ACTION_RELEASE, button = BUTTON_LEFT)
        ))
    }

    fun releaseKeyboard(stoppingStream: Boolean = false) {
        releaseAllStickyModifiers()
        releaseHardwareKeys(stoppingStream)
    }

    DisposableEffect(lifecycleOwner, audioPlayer) {
        audioPlayer.setBackgrounded(!lifecycleOwner.lifecycle.currentState.isAtLeast(Lifecycle.State.RESUMED))
        val observer = LifecycleEventObserver { _, event ->
            when (event) {
                Lifecycle.Event.ON_RESUME -> audioPlayer.setBackgrounded(false)
                Lifecycle.Event.ON_PAUSE,
                Lifecycle.Event.ON_STOP -> {
                    audioPlayer.setBackgrounded(true)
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
            streamGeneration = 0L
            nativeSession.close(
                releaseInput = {
                    releaseKeyboard(stoppingStream = true)
                    releasePrecisionDrag()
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
            streamGeneration = 0L
            showClipboard = false
            val wasEnabled = inputDispatcher.enabled
            releaseKeyboard(stoppingStream = true)
            releasePrecisionDrag()
            val touchReleases = buildList {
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
            options = options.copy(dragLock = false)
            systemKeyboardActive = false
            kbdFieldValue = emptyRemoteDraft()
        }

        clearRemoteInput(flushBeforeStop = true)
        reconnectAttempt = 0
        if (reconnectCancelled) {
            nativeSession.stop()
            streamStatus = StreamStatusResp(stage = "stopped", status_text = "已取消重连")
            return@LaunchedEffect
        }
        streamStatus = null
        val useVirtualDisplay = options.displayMode == DisplayModeOption.SUPER_SCREEN ||
            options.displayMode == DisplayModeOption.VIRTUAL_EXTENDED
        val moonlightFallback = StreamStartRequestDto(
            host_ip = "127.0.0.1",
            media_http_port = tunnel.local_media_http_port,
            media_https_port = tunnel.local_media_https_port,
            rtsp_port = tunnel.local_rtsp_port,
            sidecar_base_url = tunnel.sidecarBaseUrl(),
            trust_token = config.trustToken,
            device_name = Build.MODEL.ifBlank { "FastDesk Android" },
            storage_dir = context.filesDir.absolutePath,
            width = options.width,
            height = options.height,
            fps = options.fps,
            bitrate_kbps = options.bitrateKbps(),
            chroma444 = options.chroma444,
            virtual_display = useVirtualDisplay,
            wire_format = 1
        )
        val savedUnlockPw = SecurePasswordStore.getPassword(context, unlockKey)
        val effectiveRelay = peer.relay_url.trim().ifEmpty {
            config.relayUrl.trim().ifEmpty { null }
        }
        val coreReq = CoreStreamStartRequestDto(
            kdf_version = config.kdfVersion,
            passphrase = config.passphrase,
            peer_endpoint_id = peer.endpoint_id,
            direct_addrs = peer.direct_addrs,
            relay_url = effectiveRelay,
            invite_code = config.inviteCode.trim().ifEmpty { null },
            client_name = Build.MODEL.ifBlank { "FastDesk Android" },
            client_os = "android",
            width = options.width,
            height = options.height,
            fps = options.fps,
            bitrate_kbps = options.bitrateKbps(),
            codec = "hevc",
            chroma444 = options.chroma444,
            ten_bit = options.chroma444,
            color_full_range = true,
            display_mode = options.displayMode.wireValue,
            virtual_display = useVirtualDisplay,
            privacy_screen = options.privacyScreen,
            dpi_percent = options.dpiPercent,
            target_display_id = options.activeDisplayId.ifBlank { null },
            vfr_enabled = true,
            fec_group_size = 4,
            unlock_password = savedUnlockPw?.ifEmpty { null },
            wire_format = 1,
            fallback_moonlight = moonlightFallback
        )
        // Each attempt owns its decoder reader. Never replay an unlock password
        // or silently switch protocols after an established Core session drops.
        var established = false
        var failures = 0
        while (isActive) {
            val request = if (established) coreReq.copy(
                unlock_password = null, fallback_moonlight = null
            ) else coreReq
            val launchResult = nativeSession.start(
                prepare = {
                    videoDecoder.resetSession()
                    NativeCore.json.encodeToString(
                        CoreStreamStartRequestDto.serializer(),
                        connectionMode.applyTo(request).copy(secret_key_hex = LocalAgentIdentity.coreSecret(context))
                    )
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
                reconnectAttempt = 0
                streamStatus = StreamStatusResp(
                    stage = "error",
                    status_text = launchResult?.error ?: "无法启动视频流，请检查连接配置后重试"
                )
                break
            }
            streamGeneration = sessionGen
            val decoder = launch(Dispatchers.IO) {
                while (isActive) {
                    val packet = NativeCore.streamNextFrame(sessionGen, 50L)
                    if (isActive && packet != null && packet.size > 17) {
                        videoDecoder.submitWirePacket(packet, sessionGen)
                    }
                }
            }
            var healthySince = 0L
            var retry = false
            try {
                while (isActive) {
                    val raw = withContext(Dispatchers.IO) { NativeCore.streamStatusJson() }
                    val st = runCatching {
                        NativeCore.json.decodeFromString(StreamStatusResp.serializer(), raw)
                    }.getOrNull()
                    if (st != null) {
                        streamStatus = st
                        // A short-lived stream can receive its first frame and stop
                        // between two polls. Rust keeps that frame count until restart.
                        if (st.isCoreEngine() && st.frames_received > 0L) established = true
                        if (st.stage == "error" || st.stage == "stopped") {
                            clearRemoteInput(flushBeforeStop = true)
                            retry = established && st.isCoreEngine() && failures < 3
                            if (retry) failures++
                            reconnectAttempt = if (retry) failures else 0
                            nativeSession.stop()
                            break
                        }
                        if (st.connected && st.frames_received > 0L) {
                            inputDispatcher.enable()
                            established = st.isCoreEngine()
                            reconnectAttempt = 0
                            val now = android.os.SystemClock.elapsedRealtime()
                            if (healthySince == 0L) healthySince = now
                            if (now - healthySince >= 5_000L) failures = 0
                        } else {
                            healthySince = 0L
                        }
                    }
                    delay(500)
                }
            } finally {
                withContext(NonCancellable) {
                    decoder.cancelAndJoin()
                }
            }
            if (!retry) break
            delay(1_000L shl (failures - 1))
        }
    }

    LaunchedEffect(options.touchMode) {
        releaseKeyboard()
        val raw = NativeCore.touchSetModeReleasingJson(touchHandle, options.touchMode.code)
        if (raw != "[]") {
            val evs = runCatching {
                NativeCore.json.decodeFromString<List<MoonlightInputEventDto>>(raw)
            }.getOrDefault(emptyList())
            if (evs.isNotEmpty()) {
                inputDispatcher.sendEvents(evs)
            }
        }
    }

    val effectiveStreamW = streamStatus?.width?.takeIf { it > 0 } ?: options.width
    val effectiveStreamH = streamStatus?.height?.takeIf { it > 0 } ?: options.height
    val latestStreamSize by rememberUpdatedState(effectiveStreamW to effectiveStreamH)

    LaunchedEffect(effectiveStreamW, effectiveStreamH, surfaceSize) {
        NativeCore.touchSetViewport(
            touchHandle,
            surfaceSize.first.coerceAtLeast(1f),
            surfaceSize.second.coerceAtLeast(1f),
            effectiveStreamW,
            effectiveStreamH
        )
        // Mirror TouchInputTranslator::clamp_viewport after rotation or an IME resize.
        val (w, h) = surfaceSize
        val fit = minOf(w / effectiveStreamW, h / effectiveStreamH)
        val limitX = ((effectiveStreamW * fit * zoom - w) / 2f).coerceAtLeast(0f)
        val limitY = ((effectiveStreamH * fit * zoom - h) / 2f).coerceAtLeast(0f)
        panX = panX.coerceIn(-limitX, limitX)
        panY = panY.coerceIn(-limitY, limitY)
    }

    // Long-press ticker for 480ms right-click recognition with haptic confirmation
    LaunchedEffect(touchHandle) {
        while (true) {
            delay(85)
            val jsonStr = NativeCore.touchTickLongPressJson(touchHandle, System.currentTimeMillis())
            if (jsonStr != "[]") {
                val evs = runCatching {
                    NativeCore.json.decodeFromString<List<MoonlightInputEventDto>>(jsonStr)
                }.getOrDefault(emptyList())
                if (evs.isNotEmpty()) {
                    touchOverlayView?.performHapticFeedback(HapticFeedbackConstants.LONG_PRESS)
                    inputDispatcher.sendEvents(evs)
                }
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
            kbdFieldValue = emptyRemoteDraft()
            showFnRow = false
            showMacroRow = false
            softwareKeyboard?.hide()
            return@LaunchedEffect
        }
        if (systemKeyboardActive) {
            runCatching { kbdFocusRequester.requestFocus() }
            softwareKeyboard?.show()
            delay(60)
            if (systemKeyboardActive) {
                runCatching { kbdFocusRequester.requestFocus() }
                softwareKeyboard?.show()
            }
        } else {
            kbdFieldValue = emptyRemoteDraft()
            showFnRow = false
            showMacroRow = false
            releaseAllStickyModifiers()
            softwareKeyboard?.hide()
            runCatching { canvasFocusRequester.requestFocus() }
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
        toastMsg = "已发送 $label"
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
            toastMsg = "已发送 $label"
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
                scope.launch { toastMsg = "文本输入失败: ${res.error}" }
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

    val engineBadge = streamStatus?.engineBadgeLabel().orEmpty()
    val isCoreEngine = streamStatus?.isCoreEngine() ?: true
    val liveLinkMode = streamStatus?.linkMode?.takeIf { it.isNotBlank() } ?: tunnel.link_mode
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
                toastMsg = if (next) "远端隐私屏已开启" else "远端显示器已恢复"
            } else {
                options = options.copy(privacyScreen = prev)
                toastMsg = res?.error ?: "远端隐私屏切换失败"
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

    val safeInsets = WindowInsets.systemBars.union(WindowInsets.displayCutout)
    val safeIme = WindowInsets.ime.exclude(safeInsets).getBottom(density)
    val keyboardVisible = systemKeyboardActive && !showTerminal
    val sideDock = keyboardVisible && landscape && rootSizePx.height - safeIme < with(density) { 160.dp.toPx() }
    val dockWidth = with(density) { (rootSizePx.width * 0.36f).toDp().coerceAtMost(260.dp) }
    val landscapePad = with(density) { (rootSizePx.width * 0.38f).toDp().coerceAtMost(268.dp) }
    val portraitPad = with(density) { (rootSizePx.height * 0.48f).toDp().coerceIn(136.dp, 400.dp) }
    val showPad = padExpanded && !keyboardVisible && !agent.visible && !showTerminal
    val stageTop = if (keyboardVisible) 0.dp else StreamTopHeight
    val stageEnd = when {
        sideDock -> dockWidth
        landscape && showPad -> landscapePad
        else -> 0.dp
    }
    val stageBottom = when {
        keyboardVisible && !sideDock -> with(density) { accessoryHeightPx.toDp() }
        keyboardVisible || landscape -> 0.dp
        showPad -> padHeight.dp.coerceAtMost(portraitPad) + StreamDeckHeight
        else -> StreamDeckHeight
    }
    val thumbnailWidth = with(density) { (rootSizePx.width * 0.44f).toDp().coerceIn(140.dp, 240.dp) }
    val thumbnailHeight = if (landscape) 72.dp else 118.dp
    val normalViewport = Modifier.fillMaxSize().then(if (keyboardVisible) Modifier.imePadding() else Modifier)
        .padding(top = stageTop, end = stageEnd, bottom = stageBottom)
    val viewport = if (agent.visible) Modifier.padding(top = StreamTopHeight + 4.dp, start = 14.dp)
        .size(thumbnailWidth, thumbnailHeight) else normalViewport
    val connected = streamGeneration > 0L && streamStatus?.connected == true
    val agentEnabled = connected && isCoreEngine &&
        agentSession?.let { it.stream == streamGeneration && it.generation.isNotBlank() } == true
    val activeDisplay = streamStatus?.activeDisplayId ?: options.activeDisplayId
    val frames = Size(effectiveStreamW.toFloat(), effectiveStreamH.toFloat())
    val stageSize = Size(surfaceSize.first, surfaceSize.second)
    val mapping = MobileViewport(stageSize, frames)

    val cameraTarget = when {
        agent.visible -> MobileCamera()
        agent.running && !agent.pauseRequired && agent.response.focus?.usable == true ->
            mapping.crop(requireNotNull(agent.response.focus), 0.8f)
        currentWindow != null -> mapping.crop(requireNotNull(currentWindow).bounds, if (keyboardVisible) 1.14f else 1f)
        keyboardVisible -> mapping.focus(keyboardAnchor, if (profile == MobileDisplayProfile.Native) 1.55f else 1.14f)
        else -> MobileCamera(zoom, panX, panY)
    }
    val cinematic = agent.visible || agent.running || currentWindow != null || keyboardVisible
    val displayedZoom by animateFloatAsState(cameraTarget.zoom, if (cinematic) spring(stiffness = 160f) else snap(), label = "zoom")
    val displayedX by animateFloatAsState(cameraTarget.panX + windowSwipe,
        if (windowSwipe != 0f || !cinematic) snap() else spring(stiffness = 190f), label = "cameraX")
    val displayedY by animateFloatAsState(cameraTarget.panY, if (cinematic) spring(stiffness = 190f) else snap(), label = "cameraY")
    val displayedCamera = MobileCamera(displayedZoom, displayedX, displayedY)
    val latestCamera by rememberUpdatedState(displayedCamera)
    val latestCinematic by rememberUpdatedState(cinematic)
    val clipShape = RoundedCornerShape(if (agent.visible) 10.dp else 0.dp)

    fun endPressedInput() {
        releaseKeyboard()
        resetTouchOverlayState?.invoke()
        releasePrecisionDrag()
        val releases = NativeCore.touchSetModeReleasingJson(touchHandle, options.touchMode.code)
        if (releases != "[]") {
            runCatching { NativeCore.json.decodeFromString<List<MoonlightInputEventDto>>(releases) }
                .getOrNull()?.let(inputDispatcher::sendReleaseEvents)
        }
        options = options.copy(dragLock = false)
    }

    val onResetInput by rememberUpdatedState { endPressedInput() }
    LaunchedEffect(systemKeyboardActive, showInputModal, currentWindow?.id, profile, options.touchMode, fullscreen, windowFocused) {
        endPressedInput()
    }
    DisposableEffect(lifecycleOwner) {
        val observer = LifecycleEventObserver { _, event ->
            if (event == Lifecycle.Event.ON_PAUSE) onResetInput()
        }
        lifecycleOwner.lifecycle.addObserver(observer)
        onDispose {
            lifecycleOwner.lifecycle.removeObserver(observer)
            onResetInput()
        }
    }
    val activity = context.streamActivity()
    DisposableEffect(activity, fullscreen) {
        val controller = activity?.window?.let { WindowCompat.getInsetsController(it, it.decorView) }
        if (fullscreen) {
            controller?.systemBarsBehavior = WindowInsetsControllerCompat.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE
            controller?.hide(WindowInsetsCompat.Type.systemBars())
        }
        onDispose { if (fullscreen) controller?.show(WindowInsetsCompat.Type.systemBars()) }
    }
    DisposableEffect(activity) {
        val orientation = activity?.requestedOrientation
        onDispose { if (orientation != null) activity.requestedOrientation = orientation }
    }

    // Apply only settled, usable viewport sizes. Pending requests never overtake an in-flight resize.
    LaunchedEffect(profile, stageSize, activeDisplay, connected, isCoreEngine, agent.visible, keyboardVisible, streamGeneration) {
        if (!connected || !isCoreEngine || agent.visible || keyboardVisible ||
            stageSize.width < 64f || stageSize.height < 64f) return@LaunchedEffect
        val generation = streamGeneration
        val viewportJob = coroutineContext.job
        delay(210)
        displayRequests.withLock {
            if (generation == 0L || generation != streamGeneration) return@withLock
            if (profile == MobileDisplayProfile.Native && appliedProfile == MobileDisplayProfile.Native) return@withLock
            val currentProfile = profile
            if (appliedProfile == MobileDisplayProfile.Native && currentProfile == MobileDisplayProfile.LargeText) {
                originalDisplay = activeDisplay.takeUnless { it == "fastdesk:mobile-super" }.orEmpty()
            }
            val response = actions.viewport(currentProfile, stageSize, originalDisplay.ifBlank { activeDisplay })
            if (!viewportJob.isActive || generation != streamGeneration) return@withLock
            if (!response.ok) {
                toastMsg = response.error ?: "显示方式切换失败"
                if (profile == currentProfile) profile = appliedProfile
                return@withLock
            }
            val largeText = currentProfile == MobileDisplayProfile.LargeText
            val target = if (largeText) response.target_display_id else originalDisplay.ifBlank { activeDisplay }
            if (largeText && target != "fastdesk:mobile-super") {
                toastMsg = "这台电脑无法使用手机大字屏"
                if (profile == currentProfile) profile = appliedProfile
                return@withLock
            }
            val wire = if (largeText) "super_screen" else "physical"
            // Remember a resize already sent to the current stream even if a newer viewport supersedes it.
            withContext(NonCancellable) applyDisplay@{
                val display = withContext(Dispatchers.IO) sendDisplay@{
                    if (!viewportJob.isActive || generation != streamGeneration) return@sendDisplay null
                    runCatching {
                        NativeCore.json.decodeFromString<GenericOkResp>(
                            NativeCore.coreSetDisplayForGeneration(
                                generation, wire, target.orEmpty(),
                                if (largeText) response.width.takeIf { it > 0 } ?: options.width else options.width,
                                if (largeText) response.height.takeIf { it > 0 } ?: options.height else options.height,
                                options.fps,
                                if (largeText) response.dpi_percent ?: options.dpiPercent else options.dpiPercent
                            )
                        )
                    }.getOrElse { GenericOkResp(ok = false) }
                } ?: return@applyDisplay
                if (generation != streamGeneration) return@applyDisplay
                if (display.ok) {
                    appliedProfile = currentProfile
                    windows = emptyList()
                } else if (viewportJob.isActive) {
                    toastMsg = display.error ?: "显示方式切换失败"
                    if (profile == currentProfile) profile = appliedProfile
                }
            }
        }
    }

    fun updateCursor(point: Offset) {
        cursor = Offset(point.x.coerceIn(0f, 1f), point.y.coerceIn(0f, 1f))
    }

    LaunchedEffect(connected, showPad, agent.visible, activeDisplay) {
        if (!connected || !showPad || agent.visible) return@LaunchedEffect
        while (true) {
            val query = cursor
            delay(125)
            if ((query - cursor).getDistance() > 0.025f) { magnetic = false; continue }
            val result = actions.request("ui-hit", buildJsonObject {
                put("x", query.x)
                put("y", query.y)
                if (activeDisplay.isNotBlank()) put("display_id", activeDisplay)
            })
            magnetic = result.error == null && result.bounds.usable &&
                result.role?.lowercase() in setOf("button", "link", "hyperlink", "edit", "text", "tab", "checkbox")
            if (result.error != null) break
            delay(180)
        }
    }

    fun refreshWindows(onLoaded: ((List<MobileWindow>) -> Unit)? = null) {
        if (!connected) return
        val now = android.os.SystemClock.elapsedRealtime()
        if (onLoaded == null && now - windowsUpdatedAt < 700L) return
        windowsUpdatedAt = now
        scope.launch {
            val result = actions.request("windows", buildJsonObject {
                if (activeDisplay.isNotBlank()) put("display_id", activeDisplay)
            })
            if (result.error != null && onLoaded != null) toastMsg = result.error
            if (result.error == null) {
                windows = result.windows.filter { it.bounds.usable }
                onLoaded?.invoke(windows)
            }
        }
    }

    LaunchedEffect(connected, activeDisplay, profile) {
        if (connected) refreshWindows()
    }

    // Dismiss only the phone overlay. Clearing the host selection would move the
    // caret before the assistant can replace the quoted text in the editor.
    fun dismissSelectionOverlay() {
        selection = null
        ++selectionRevision
        selectionRequests.discardPending()
    }

    fun enterWindow(window: MobileWindow) {
        endPressedInput()
        windowSwipe = 0f
        pickingWindow = null
        val requestedDisplay = activeDisplay
        val generation = streamGeneration
        scope.launch {
            val result = actions.viewport(MobileDisplayProfile.Window, stageSize, requestedDisplay, window.id, activateWindow = true)
            if (streamGeneration != generation) return@launch
            if (result.ok) {
                dismissSelectionOverlay()
                currentWindow = result.window ?: window
                updateCursor(requireNotNull(currentWindow).bounds.center)
                resetViewportZoom()
            } else toastMsg = result.error ?: "窗口不可用"
        }
    }

    fun selectText(action: String, point: Offset? = null) {
        if (action == "word" || action == "clear") ++selectionRevision
        selectionRequests.add(MobileSelectionRequest(action, point, selectionRevision))
    }

    val latestActiveDisplay by rememberUpdatedState(activeDisplay)
    LaunchedEffect(actions) {
        while (true) {
            val request = selectionRequests.next()
            val result = actions.request("text-selection", buildJsonObject {
                put("action", request.action)
                if (latestActiveDisplay.isNotBlank()) put("display_id", latestActiveDisplay)
                request.point?.let { point -> put("x", point.x); put("y", point.y) }
            })
            if (selectionRevision != request.revision) continue
            when (request.action) {
                "clear" -> selection = null
                "copy", "cut" -> {
                    if (result.error != null) toastMsg = result.error
                    else {
                        val text = result.text ?: selection?.text
                        if (!text.isNullOrEmpty()) {
                            (context.getSystemService(Context.CLIPBOARD_SERVICE) as ClipboardManager)
                                .setPrimaryClip(ClipData.newPlainText("FastDesk", text))
                        }
                        if (request.action == "cut") selection = null
                        toastMsg = if (request.action == "copy") "已复制" else "已剪切"
                    }
                }
                else -> if (result.bounds.usable) {
                    if (request.action in setOf("start", "end") && result.text != selection?.text) {
                        touchOverlayView?.performHapticFeedback(HapticFeedbackConstants.CLOCK_TICK)
                    }
                    selection = result
                } else if (request.action == "word") selection = null
            }
        }
    }

    fun mouseButton(button: Int, action: Int) = MoonlightInputEventDto(kind = "mouse_button", button = button, action = action)

    fun clickPointer(button: Int, double: Boolean = false) {
        if (!connected) return
        if (button == BUTTON_LEFT && precisionDrag) {
            endPressedInput()
            return
        }
        if (selection != null && !double) {
            selection = null
            selectText("clear")
        }
        inputDispatcher.sendEvents(listOf(mouseButton(button, BUTTON_ACTION_PRESS), mouseButton(button, BUTTON_ACTION_RELEASE)))
        if (double) selectText("word", cursor)
    }

    fun togglePrecisionDrag() {
        if (!connected) return
        precisionDrag = !precisionDrag
        inputDispatcher.sendEvents(listOf(mouseButton(BUTTON_LEFT,
            if (precisionDrag) BUTTON_ACTION_PRESS else BUTTON_ACTION_RELEASE)))
    }

    fun wheel(dx: Float, dy: Float) {
        if (!connected) return
        val horizontal = (dx * 5f).roundToInt().coerceIn(-32767, 32767).toShort()
        val vertical = (-dy * 5f).roundToInt().coerceIn(-32767, 32767).toShort()
        if (kotlin.math.abs(dx) >= 14f || kotlin.math.abs(dy) >= 14f) {
            touchOverlayView?.performHapticFeedback(HapticFeedbackConstants.CLOCK_TICK)
        }
        if (horizontal != 0.toShort() || vertical != 0.toShort()) {
            inputDispatcher.sendEvents(listOf(MoonlightInputEventDto(
                kind = "high_res_scroll", delta_h = horizontal, delta_v = vertical)))
        }
    }

    fun handlePrecision(result: PrecisionEvent) {
        if (!connected) return
        when (result.kind) {
            "move" -> {
                val dx = result.dx.roundToInt().coerceIn(-32767, 32767).toShort()
                val dy = result.dy.roundToInt().coerceIn(-32767, 32767).toShort()
                if (dx != 0.toShort() || dy != 0.toShort()) {
                    inputDispatcher.sendEvents(listOf(MoonlightInputEventDto(kind = "mouse_move_rel", dx = dx, dy = dy)))
                    updateCursor(cursor + Offset(result.dx / frames.width, result.dy / frames.height))
                }
            }
            "tap" -> clickPointer(BUTTON_LEFT)
            "double" -> clickPointer(BUTTON_LEFT, double = true)
            "scroll" -> wheel(0f, result.dy)
            "pick" -> {
                val point = mapping.unproject(mapping.project(cursor, displayedCamera) +
                    Offset(result.dx, result.dy) * density.density * 2f, displayedCamera)
                val next = windows.firstOrNull { w ->
                    point.x in w.x..(w.x + w.w) && point.y in w.y..(w.y + w.h)
                } ?: windows.minByOrNull { (it.bounds.center - point).getDistance() }
                if (next != pickingWindow) touchOverlayView?.performHapticFeedback(HapticFeedbackConstants.CLOCK_TICK)
                pickingWindow = next
                if (result.finished) {
                    pickingWindow = null
                    if (next != null) enterWindow(next)
                }
            }
            "switch" -> {
                windowSwipe = result.dx * density.density
                if (result.finished) {
                    windowSwipe = 0f
                    if (windows.size > 1 && kotlin.math.abs(result.dx) >= 44f) {
                        val index = windows.indexOfFirst { it.id == currentWindow?.id }
                        val step = if (result.dx < 0f) 1 else -1
                        if (index >= 0) enterWindow(windows[(index + step + windows.size) % windows.size])
                    }
                }
            }
            "cancel" -> {
                pickingWindow = null
                windowSwipe = 0f
                endPressedInput()
            }
        }
    }

    fun requestAgent(action: String, text: String? = null) {
        val session = agentSession?.takeIf { agentEnabled && it.stream == streamGeneration } ?: return
        val isPause = action == "pause"
        if (isPause) {
            if (!agent.needsTakeover || agent.pausing) return
            ++agentEpoch
            agent.pauseRequired = true
            agent.pausing = true
            agent.busy = false
            agent.starting = false
            endPressedInput()
        } else {
            if (!agentForeground || agent.busy || agent.pauseRequired || agent.pausing) return
            agent.busy = true
            agent.starting = action == "start" || action == "allow"
        }
        val epoch = agentEpoch
        val quote = agent.quote
        val anchor = agent.anchor
        scope.launch {
            fun stillCurrent(): Boolean = streamGeneration == session.stream && agentEpoch == epoch

            suspend fun perform() {
                if (!stillCurrent() || (!isPause && !agentForeground)) return
                val result = actions.request("agent", buildJsonObject {
                    put("action", action)
                    put("generation", session.generation)
                    if (action != "ask") agent.response.id?.let { put("id", it) }
                    if (action == "ask") {
                        text?.let { put("text", it) }
                        quote?.let { put("quote", it) }
                        anchor?.let { point -> put("x", point.x); put("y", point.y) }
                    }
                })
                if (!stillCurrent()) return
                if (result.error != null) {
                    toastMsg = result.error
                    if (action == "ask") agent.messages = agent.messages + (false to result.error)
                } else {
                    if (action == "ask" && agent.quote == quote) agent.quote = null
                    agent.update(result, !isPause)
                    if (isPause) agent.pauseRequired = false
                }
            }

            try {
                if (isPause) perform() else agentRequests.withLock { perform() }
            } finally {
                if (stillCurrent()) {
                    if (isPause) agent.pausing = false
                    else {
                        agent.busy = false
                        agent.starting = false
                    }
                }
            }
        }
    }

    fun touchToPause(): Boolean {
        if (!agent.needsTakeover && !agent.pausing) return false
        requestAgent("pause")
        return true
    }

    val setAgentForeground by rememberUpdatedState { foreground: Boolean ->
        agentForeground = foreground
        val shouldTakeOver = if (foreground) agent.pauseRequired else agent.needsTakeover
        if (shouldTakeOver) requestAgent("pause")
    }
    DisposableEffect(lifecycleOwner) {
        val observer = LifecycleEventObserver { _, event ->
            when (event) {
                Lifecycle.Event.ON_RESUME -> setAgentForeground(true)
                Lifecycle.Event.ON_PAUSE -> setAgentForeground(false)
                else -> Unit
            }
        }
        lifecycleOwner.lifecycle.addObserver(observer)
        onDispose { lifecycleOwner.lifecycle.removeObserver(observer) }
    }

    LaunchedEffect(streamGeneration, connected, isCoreEngine) {
        val generation = streamGeneration
        if (agentSession?.stream != generation) {
            agentSession = null
            ++agentEpoch
            if (agent.response.id != null) toastMsg = "连接中断，AI 操作已结束"
            agent.resetSession()
            dismissSelectionOverlay()
        }
        if (generation > 0L && connected && isCoreEngine && agentSession == null) {
            val key = withContext(Dispatchers.IO) { runCatching { NativeCore.agentGeneration() }.getOrDefault("") }
            if (streamGeneration == generation) agentSession = AgentSession(generation, key)
        }
    }

    LaunchedEffect(actions, agentForeground) {
        if (!agentForeground) return@LaunchedEffect
        while (true) {
            delay(280)
            if (!agent.canPoll(agentForeground)) continue
            val session = agentSession?.takeIf { it.stream == streamGeneration && it.generation.isNotBlank() } ?: continue
            val epoch = agentEpoch
            val success = agentRequests.withLock {
                val id = agent.response.id ?: return@withLock true
                if (!agent.canPoll(agentForeground) || epoch != agentEpoch || session.stream != streamGeneration) {
                    return@withLock true
                }
                val result = actions.request("agent", buildJsonObject {
                    put("action", "poll")
                    put("id", id)
                    put("generation", session.generation)
                })
                if (agent.canPoll(agentForeground) && streamGeneration == session.stream &&
                    agentEpoch == epoch && result.error == null
                ) {
                    agent.update(result, true)
                }
                result.error == null
            }
            if (!success) delay(500)
        }
    }

    fun openAgent(quote: String? = null) {
        if (!agentEnabled) {
            endPressedInput()
            showAgentIdentity = true
            return
        }
        endPressedInput()
        dismissSelectionOverlay()
        if (quote != null) agent.quote = quote.take(6_000)
        systemKeyboardActive = false
        agent.visible = true
    }

    fun sendPrompt(text: String) {
        if (text.isBlank() || agent.busy || agent.polling || agent.pauseRequired) return
        if (!agentEnabled) {
            toastMsg = "连接支持的电脑后可使用 AI"
            return
        }
        openAgent()
        agent.messages = agent.messages + (true to text)
        requestAgent("ask", text)
        agent.anchor = null
    }

    val voice = rememberLauncherForActivityResult(ActivityResultContracts.StartActivityForResult()) { result ->
        if (result.resultCode == Activity.RESULT_OK) {
            result.data?.getStringArrayListExtra(RecognizerIntent.EXTRA_RESULTS)?.firstOrNull()?.let(::sendPrompt)
        }
    }
    fun startVoice(anchored: Boolean = false) {
        if (touchToPause()) return
        if (!agentEnabled) {
            toastMsg = "连接支持的电脑后可使用语音控机"
            return
        }
        if (!anchored) agent.anchor = null
        agent.pointing = false
        endPressedInput()
        val intent = Intent(RecognizerIntent.ACTION_RECOGNIZE_SPEECH)
            .putExtra(RecognizerIntent.EXTRA_LANGUAGE_MODEL, RecognizerIntent.LANGUAGE_MODEL_FREE_FORM)
            .putExtra(RecognizerIntent.EXTRA_PROMPT, "给 AI 的指令")
        runCatching { voice.launch(intent) }.onFailure {
            openAgent()
            toastMsg = "语音输入暂不可用，请输入指令"
        }
    }

    val (voiceCapture, beginVoiceCapture) = rememberStreamVoiceCapture(::sendPrompt) { toastMsg = it }
    val coreInteractiveActive =
        streamStatus?.connected == true && streamStatus?.isCoreEngine() == true && agentForeground
    val (micStreamer, toggleMicStreamer) = rememberCoreMicStreamer(coreInteractiveActive) { toastMsg = it }
    val gamepadForwarder = rememberCoreGamepadForwarder(coreInteractiveActive)
    val startHeldSpeech: () -> Unit = {
        if (!agentEnabled) toastMsg = "连接支持的电脑后可使用语音控机"
        else if (!touchToPause()) {
            agent.anchor = null
            agent.pointing = false
            endPressedInput()
            beginVoiceCapture()
        }
    }
    DisposableEffect(lifecycleOwner, voiceCapture) {
        val observer = LifecycleEventObserver { _, event ->
            if (event == Lifecycle.Event.ON_PAUSE) voiceCapture.cancel()
        }
        lifecycleOwner.lifecycle.addObserver(observer)
        onDispose { lifecycleOwner.lifecycle.removeObserver(observer) }
    }

    fun toggleKeyboard() {
        if (touchToPause()) return
        endPressedInput()
        if (!systemKeyboardActive) keyboardAnchor = cursor
        systemKeyboardActive = !systemKeyboardActive
    }

    fun smartBack() {
        endPressedInput()
        when {
            agent.visible -> { agent.visible = false; softwareKeyboard?.hide() }
            systemKeyboardActive -> systemKeyboardActive = false
            currentWindow != null -> { currentWindow = null; selection = null; selectText("clear"); resetViewportZoom() }
            zoom > 1.02f -> resetViewportZoom()
            fullscreen -> fullscreen = false
            else -> showSessionMenu = true
        }
    }

    val latestToggleSystemKeyboard by rememberUpdatedState(newValue = { toggleKeyboard() })
    val latestPause by rememberUpdatedState(newValue = { touchToPause() })
    val latestStagePoint by rememberUpdatedState<(Offset) -> Offset> { point -> mapping.unproject(point, displayedCamera) }
    val latestCursor by rememberUpdatedState<(Offset) -> Unit> { point -> updateCursor(point) }
    val latestDirectTap by rememberUpdatedState<(Offset, Boolean) -> Boolean> { point, double ->
        when {
            agent.pointing -> {
                agent.pointing = false
                agent.anchor = point
                startVoice(anchored = true)
                true
            }
            double -> { selectText("word", point); false }
            selection?.bounds?.let { point.x !in it.x..(it.x + it.w) || point.y !in it.y..(it.y + it.h) } == true -> {
                selection = null
                selectText("clear")
                false
            }
            else -> false
        }
    }
    val latestPointing by rememberUpdatedState(agent.pointing)
    BackHandler(enabled = !showTerminal && !showInputModal || agent.visible) { smartBack() }


    if (confirmDisconnect) {
        AlertDialog(
            onDismissRequest = { confirmDisconnect = false },
            title = { Text(stringResource(R.string.mobile_shortcuts_disconnect_title, peer.hostname)) },
            confirmButton = {
                TextButton(onClick = {
                    confirmDisconnect = false
                    endPressedInput()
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
            title = { Text("手势指南") },
            text = { Text("轻点远端画面定位，双击选字。触控板单指移动指针，双指移动可选窗。单窗中双指左右切窗，上下滚动。点击键盘后输入，回车换行，点发送注入文字。AI 执行时触屏可暂停。") },
            confirmButton = { TextButton(onClick = { showGestureHelp = false }) { Text("知道了") } }
        )
    }

    Box(
        modifier = Modifier
            .fillMaxSize()
            .background(Color.Black)
            .windowInsetsPadding(safeInsets)
            .onSizeChanged { rootSizePx = it }
            .pointerInput(Unit) {
                awaitPointerEventScope {
                    var takenOver = false
                    while (true) {
                        val event = awaitPointerEvent(PointerEventPass.Initial)
                        if (event.changes.any { it.pressed && !it.previousPressed }) {
                            takenOver = takenOver || latestPause()
                        }
                        if (takenOver) event.changes.forEach { it.consume() }
                        if (event.changes.none { it.pressed }) takenOver = false
                    }
                }
            }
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

                if (showInputModal || !windowFocused || agent.running) return@onPreviewKeyEvent false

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
        AndroidView(
            factory = { ctx ->
                TextureView(ctx).apply {
                    isOpaque = true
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
                                latestStreamSize.second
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
                                latestStreamSize.second
                            )
                        }

                        override fun onSurfaceTextureDestroyed(surfaceTexture: SurfaceTexture): Boolean {
                            videoDecoder.detachSurface()
                            activeSurface?.release()
                            activeSurface = null
                            return true
                        }

                        override fun onSurfaceTextureUpdated(surfaceTexture: SurfaceTexture) = Unit
                    }
                }
            },
            modifier = viewport.clip(clipShape)
                .graphicsLayer {
                    val fit = minOf(size.width / effectiveStreamW, size.height / effectiveStreamH)
                    scaleX = displayedCamera.zoom * effectiveStreamW * fit / size.width.coerceAtLeast(1f)
                    scaleY = displayedCamera.zoom * effectiveStreamH * fit / size.height.coerceAtLeast(1f)
                    translationX = displayedCamera.panX
                    translationY = displayedCamera.panY
                }
        )

        // Untransformed raw touch, 3-finger quick-tap & external mouse/trackpad overlay
        if (!agent.visible) AndroidView(
            factory = { ctx ->
                android.view.View(ctx).apply {
                    touchOverlayView = this
                    var heldMouseButtons = 0
                    var blockedTouch = false
                    var directDown = Offset.Zero
                    var directMoved = false
                    var lastDirectTap = Offset.Unspecified
                    var lastDirectTapTime = 0L
                    val doubleTapSlop = 14f * ctx.resources.displayMetrics.density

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
                        blockedTouch = false
                        lastDirectTap = Offset.Unspecified
                        gestureStartMs = 0L
                        maxPointersInGesture = 0
                        threeFingerCandidate = false
                        threeFingerMoved = false
                        threeFingerDownPos.clear()
                    }
                    resetTouchOverlayState = { resetLocalTouchState(sendMouseReleases = true) }

                    fun buildMouseAbsEvent(v: android.view.View, x: Float, y: Float): MoonlightInputEventDto {
                        val vw = v.width.toFloat().coerceAtLeast(1f)
                        val vh = v.height.toFloat().coerceAtLeast(1f)
                        val (sw, sh) = latestStreamSize
                        val (sx, sy) = viewToStreamCoords(
                            viewX = x,
                            viewY = y,
                            viewW = vw,
                            viewH = vh,
                            streamW = sw,
                            streamH = sh,
                            curZoom = latestCamera.zoom,
                            curPanX = latestCamera.panX,
                            curPanY = latestCamera.panY
                        )
                        latestCursor(Offset(sx.toFloat() / sw, sy.toFloat() / sh))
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
                                if (latestPause()) return@setOnGenericMotionListener true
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
                            return@setOnTouchListener false
                        }
                        val touchAction = event.actionMasked
                        if (touchAction == MotionEvent.ACTION_DOWN) {
                            blockedTouch = latestPause() || latestPointing
                            directDown = Offset(event.x, event.y)
                            directMoved = false
                        }
                        if (blockedTouch) {
                            if (latestPointing && touchAction == MotionEvent.ACTION_UP) {
                                latestDirectTap(latestStagePoint(Offset(event.x, event.y)), false)
                            }
                            return@setOnTouchListener true
                        }
                        if (touchAction == MotionEvent.ACTION_CANCEL) {
                            directMoved = true
                            lastDirectTap = Offset.Unspecified
                            onResetInput()
                        }
                        if ((Offset(event.x, event.y) - directDown).getDistance() > doubleTapSlop ||
                            event.pointerCount > 1) directMoved = true
                        if (touchAction == MotionEvent.ACTION_UP && !directMoved &&
                            event.eventTime - event.downTime < 420L &&
                            event.getToolType(0) == MotionEvent.TOOL_TYPE_FINGER) {
                            val point = Offset(event.x, event.y)
                            val isDouble = lastDirectTap != Offset.Unspecified &&
                                event.eventTime - lastDirectTapTime in 1..420 &&
                                (point - lastDirectTap).getDistance() <= doubleTapSlop
                            lastDirectTap = if (isDouble) Offset.Unspecified else point
                            lastDirectTapTime = event.eventTime
                            latestDirectTap(latestStagePoint(point), isDouble)
                        }
                        val vw = v.width.toFloat().coerceAtLeast(1f)
                        val vh = v.height.toFloat().coerceAtLeast(1f)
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
                            latestStreamSize.second
                        )

                        val actionMasked = event.actionMasked
                        val actionIndex = event.actionIndex

                        // 3-finger quick tap (within 300ms, minimal movement) toggles native Android keyboard
                        when (actionMasked) {
                            MotionEvent.ACTION_DOWN -> {
                                gestureStartMs = System.currentTimeMillis()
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
                                    threeFingerCandidate = true
                                    for (i in 0 until event.pointerCount) {
                                        threeFingerDownPos[event.getPointerId(i)] = event.getX(i) to event.getY(i)
                                    }
                                    // Cancel partial 1/2-finger state in Rust touch translator so no stray click fires
                                    val cancelPts = (0 until event.pointerCount).map { i ->
                                        TouchPointDto(
                                            id = event.getPointerId(i),
                                            x = event.getX(i),
                                            y = event.getY(i),
                                            phase = "Cancelled"
                                        )
                                    }
                                    val releases = NativeCore.touchProcessJson(
                                        touchHandle,
                                        NativeCore.json.encodeToString(
                                            ListSerializer(TouchPointDto.serializer()),
                                            cancelPts
                                        ),
                                        System.currentTimeMillis()
                                    )
                                    inputDispatcher.sendEvents(runCatching {
                                        NativeCore.json.decodeFromString<List<MoonlightInputEventDto>>(releases)
                                    }.getOrDefault(emptyList()))
                                    return@setOnTouchListener true
                                } else if (event.pointerCount > 3) {
                                    threeFingerCandidate = false
                                    return@setOnTouchListener true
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
                                    return@setOnTouchListener true
                                }
                            }
                            MotionEvent.ACTION_POINTER_UP -> {
                                if (maxPointersInGesture >= 3) {
                                    return@setOnTouchListener true
                                }
                            }
                            MotionEvent.ACTION_UP -> {
                                if (maxPointersInGesture >= 3) {
                                    val elapsed = System.currentTimeMillis() - gestureStartMs
                                    if (threeFingerCandidate && !threeFingerMoved && elapsed <= 300L) {
                                        v.performHapticFeedback(HapticFeedbackConstants.KEYBOARD_TAP)
                                        latestToggleSystemKeyboard()
                                    }
                                    maxPointersInGesture = 0
                                    threeFingerCandidate = false
                                    threeFingerMoved = false
                                    threeFingerDownPos.clear()
                                    return@setOnTouchListener true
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
                            System.currentTimeMillis()
                        )
                        val decoded = runCatching {
                            NativeCore.json.decodeFromString<List<MoonlightInputEventDto>>(outJson)
                        }.getOrDefault(emptyList())
                        val forwarded = mutableListOf<MoonlightInputEventDto>()
                        for (ev in decoded) {
                            when (ev.kind) {
                                "viewport_changed" -> if (!latestCinematic) {
                                    zoom = ev.zoom
                                    panX = ev.pan_x
                                    panY = ev.pan_y
                                }
                                "mouse_move_abs" -> {
                                    if (latestCinematic) {
                                        forwarded.add(buildMouseAbsEvent(v, event.x, event.y))
                                    } else {
                                        latestCursor(Offset(ev.x.toFloat() / latestStreamSize.first,
                                            ev.y.toFloat() / latestStreamSize.second))
                                        forwarded.add(ev)
                                    }
                                }
                                "mouse_move_rel" -> {
                                    val (sw, sh) = latestStreamSize
                                    latestCursor(cursor + Offset(ev.dx.toFloat() / sw, ev.dy.toFloat() / sh))
                                    forwarded.add(ev)
                                }
                                else -> forwarded.add(ev)
                            }
                        }
                        if (forwarded.isNotEmpty()) {
                            inputDispatcher.sendEvents(forwarded)
                        }
                        true
                    }
                }
            },
            modifier = viewport
        )

        val failed = streamStatus?.stage == "error" || streamStatus?.stage == "stopped"
        if (!agent.visible && (failed || reconnectAttempt > 0 || (streamStatus?.frames_received ?: 0L) == 0L)) {
            Surface(
                color = Color(0xCC151820),
                shape = RoundedCornerShape(20.dp),
                border = BorderStroke(0.75.dp, Color.White.copy(alpha = 0.18f)),
                modifier = Modifier
                    .align(Alignment.Center)
                    .padding(horizontal = 32.dp)
            ) {
                Column(
                    modifier = Modifier.verticalScroll(rememberScrollState()).padding(horizontal = 16.dp, vertical = 12.dp),
                    horizontalAlignment = Alignment.CenterHorizontally,
                    verticalArrangement = Arrangement.spacedBy(10.dp)
                ) {
                    if (reconnectAttempt > 0) {
                        Text("连接中断，正在重连（$reconnectAttempt/3）", color = Color.White)
                        OutlinedButton(onClick = { reconnectCancelled = true }) {
                            Text("取消重连", color = Color.White)
                        }
                    } else if (failed) {
                        Icon(
                            Icons.Outlined.WarningAmber,
                            contentDescription = null,
                            tint = Color(0xFFF59E0B),
                            modifier = Modifier.size(28.dp)
                        )
                        Text(
                            streamStatus?.status_text?.ifBlank { "视频流连接失败" } ?: "视频流连接失败",
                            color = Color.White,
                            fontSize = 14.sp,
                            fontWeight = FontWeight.Medium
                        )
                        Row {
                            Button(onClick = { reconnectCancelled = false; retryToken++ }) {
                                Text("重试连接")
                            }
                            TextButton(onClick = onDisconnect) { Text("返回", color = Color.White) }
                        }
                        Row(Modifier.horizontalScroll(rememberScrollState())) {
                            TextButton(onClick = { showTerminal = true }) { Text("终端", color = Color.White) }
                            TextButton(onClick = { showFiles = true }) { Text("文件", color = Color.White) }
                            TextButton(onClick = { showClipboard = true }) { Text("剪贴板", color = Color.White) }
                        }
                    } else {
                        CircularProgressIndicator(
                            color = Color.White,
                            strokeWidth = 2.5.dp,
                            modifier = Modifier.size(26.dp)
                        )
                        Text(
                            streamStatus?.status_text?.ifBlank { "正在建立 FastDesk Core 视频流..." }
                                ?: "正在建立 FastDesk Core 视频流...",
                            color = Color.White,
                            fontSize = 14.sp,
                            fontWeight = FontWeight.Medium
                        )
                        Text(
                            "${peer.hostname} · $liveLinkBadge",
                            color = Color.White.copy(alpha = 0.65f),
                            fontSize = 11.sp
                        )
                    }
                }
            }
        }

        if (!keyboardVisible && !showTerminal) {
            val backLabel = when {
                agent.visible -> "返回桌面"
                currentWindow != null -> "返回多窗"
                zoom > 1.02f -> "退回全景"
                else -> "会话菜单"
            }
            StreamNavigation(
                peer.hostname, liveLinkBadge, backLabel, zoom > 1.02f, fullscreen,
                onBack = ::smartBack, onAi = { openAgent() }, onReset = ::resetViewportZoom,
                onHelp = { showGestureHelp = true }, onFullscreen = { fullscreen = !fullscreen },
                aiEnabled = agentEnabled,
                micActive = micStreamer.active,
                gamepadCount = gamepadForwarder.connectedCount,
                onMicToggle = if (streamStatus?.isCoreEngine() == true) toggleMicStreamer else null
            )

            if (agent.visible) {
                Box(
                    Modifier.padding(top = StreamTopHeight + 4.dp, start = 14.dp)
                        .size(thumbnailWidth, thumbnailHeight).clip(clipShape)
                        .border(1.dp, StreamAccentColor, clipShape)
                        .semantics { contentDescription = "返回实时桌面" }
                        .clickable(role = Role.Button) { smartBack() },
                    contentAlignment = Alignment.BottomStart
                ) {
                    Text("‹ 返回桌面", Modifier.background(StreamBarColor).padding(5.dp),
                        color = Color.White, fontSize = 11.sp)
                }
                MobileAgentPanel(
                    Modifier.fillMaxSize().padding(top = StreamTopHeight + thumbnailHeight + 9.dp).imePadding(),
                    agent, onSend = ::sendPrompt, onStart = {
                        softwareKeyboard?.hide()
                        agent.visible = false
                        requestAgent("start")
                    }, onVoice = { startVoice() }
                )
            } else {
                if (options.showTopHud) {
                    val fps = streamStatus?.live_fps?.takeIf { it > 0.5f }?.toInt() ?: options.fps
                    Surface(Modifier.align(Alignment.TopStart).padding(top = StreamTopHeight + 5.dp, start = 6.dp),
                        color = StreamBarColor, shape = RoundedCornerShape(8.dp)) {
                        Text(
                            "${effectiveStreamW}×${effectiveStreamH} · $fps fps · ${liveRtt} ms",
                            Modifier.padding(horizontal = 8.dp, vertical = 4.dp),
                            color = Color.White,
                            fontSize = 11.sp
                        )
                    }
                }
                if (showPad) {
                    val panel = if (landscape) {
                        Modifier.align(Alignment.TopEnd).padding(top = StreamTopHeight)
                            .width(landscapePad).fillMaxHeight()
                    } else Modifier.align(Alignment.BottomCenter).padding(bottom = StreamDeckHeight)
                        .fillMaxWidth().height(padHeight.dp.coerceAtMost(portraitPad))
                    PrecisionPad(
                        panel.then(if (landscape) Modifier.padding(bottom = StreamDeckHeight) else Modifier),
                        adjustable = !landscape, single = currentWindow != null,
                        magnetic = magnetic, dragLocked = precisionDrag,
                        onDragHeight = { delta ->
                            val next = padHeight - delta
                            if (next < 108f) {
                                padExpanded = false
                                padHeight = 210f
                                endPressedInput()
                            } else padHeight = next.coerceIn(125f, portraitPad.value)
                        },
                        onBegin = {
                            val paused = touchToPause()
                            if (!paused) refreshWindows()
                            paused
                        },
                        // Local callable references compare equal across recompositions even
                        // when their captured connection and viewport have changed.
                        onResult = { handlePrecision(it) },
                        onCancelInput = { endPressedInput() },
                        onLeft = { clickPointer(BUTTON_LEFT, it) },
                        onRight = { clickPointer(BUTTON_RIGHT) },
                        onScroll = { dx, dy -> wheel(dx, dy) },
                        onDragLock = { togglePrecisionDrag() }
                    )
                }
                val togglePad: () -> Unit = {
                    endPressedInput()
                    padExpanded = !padExpanded
                }
                val togglePoint: () -> Unit = {
                    if (!agentEnabled) toastMsg = "连接支持的电脑后可使用语音控机"
                    else {
                        endPressedInput()
                        agent.pointing = !agent.pointing
                        if (agent.pointing) toastMsg = "点击画面指定位置" else agent.anchor = null
                    }
                }
                if (landscape) {
                    if (showPad) {
                        VoiceDeck(
                            Modifier.align(Alignment.BottomEnd).width(landscapePad), agent.pointing,
                            { startVoice() }, togglePoint, ::toggleKeyboard, togglePad, { showDisplayMenu = true },
                            voiceActive = voiceCapture.active, onVoiceHold = startHeldSpeech,
                            onVoiceRelease = voiceCapture::release, onVoiceCancel = voiceCapture::cancel,
                            showTools = false
                        )
                    }
                    Row(Modifier.align(Alignment.BottomStart).padding(6.dp)
                        .background(StreamBarColor, RoundedCornerShape(12.dp))) {
                        StreamTool(Icons.Outlined.ViewCarousel, "切换显示方式") { showDisplayMenu = true }
                        StreamTool(Icons.Outlined.Keyboard, "打开键盘", onClick = ::toggleKeyboard)
                        StreamTool(Icons.Outlined.MyLocation, "指哪说哪", agent.pointing, togglePoint)
                        StreamTool(Icons.Outlined.TouchApp, "收起或展开触控板", showPad, togglePad)
                        if (!showPad) StreamTool(Icons.Outlined.Mic, "语音", onClick = { startVoice() })
                    }
                } else {
                    VoiceDeck(
                        Modifier.align(Alignment.BottomCenter).fillMaxWidth(), agent.pointing,
                        { startVoice() }, togglePoint, ::toggleKeyboard, togglePad, { showDisplayMenu = true },
                        voiceActive = voiceCapture.active, onVoiceHold = startHeldSpeech,
                        onVoiceRelease = voiceCapture::release, onVoiceCancel = voiceCapture::cancel
                    )
                }
                agent.anchor?.let { anchor ->
                    val point = mapping.project(anchor, displayedCamera)
                    Canvas(normalViewport) {
                        drawCircle(StreamAccentColor, radius = 10.dp.toPx(), center = point,
                            style = Stroke(2.dp.toPx()))
                        drawCircle(Color.White, radius = 3.dp.toPx(), center = point)
                    }
                }
                pickingWindow?.let { window ->
                    WindowPickerOverlay(normalViewport, window, mapping.project(window.bounds, displayedCamera))
                }
                selection?.let { active ->
                    SelectionOverlay(
                        normalViewport, mapping.project(active.bounds, displayedCamera),
                        onAction = { action ->
                            if (action == "ask") openAgent(active.text) else selectText(action)
                        },
                        onHandle = { handle, point -> selectText(handle, mapping.unproject(point, displayedCamera)) },
                        onCancel = ::endPressedInput, aiEnabled = agentEnabled
                    )
                }
                if (agent.running || agent.pauseRequired || agent.response.state == "paused") {
                    FocusRadar(
                        Modifier.align(Alignment.TopEnd).padding(top = StreamTopHeight + 6.dp, end = stageEnd + 6.dp),
                        agent.response.focus, when {
                            agent.pausing -> "正在暂停"
                            agent.pauseRequired -> "暂停尚未确认，轻触重试"
                            agent.response.state == "paused" -> "已交回控制"
                            else -> agent.response.focus?.step_label?.ifBlank { "触屏暂停" } ?: "触屏暂停"
                        }
                    )
                }
            }
        }

        if (showDisplayMenu) {
            LaunchedEffect(Unit) { refreshWindows { } }
            AlertDialog(
                onDismissRequest = { showDisplayMenu = false },
                title = { Text("显示方式") },
                text = {
                    Column(Modifier.heightIn(max = 275.dp).verticalScroll(rememberScrollState())) {
                        TextButton(onClick = {
                            showDisplayMenu = false; currentWindow = null
                            profile = MobileDisplayProfile.Native
                        }) { Text("原屏") }
                        TextButton(enabled = !physicalOnly && connected && isCoreEngine, onClick = {
                            showDisplayMenu = false; currentWindow = null
                            profile = MobileDisplayProfile.LargeText
                        }) { Text("手机大字屏") }
                        for (window in windows) {
                            TextButton(onClick = { showDisplayMenu = false; enterWindow(window) }) {
                                Text(window.title, maxLines = 1, overflow = TextOverflow.Ellipsis)
                            }
                        }
                    }
                },
                confirmButton = { TextButton(onClick = { showDisplayMenu = false }) { Text("完成") } }
            )
        }

        if (showSessionMenu) {
            AlertDialog(
                onDismissRequest = { showSessionMenu = false },
                title = { Text(peer.hostname) },
                text = {
                    Column(Modifier.heightIn(max = 340.dp).verticalScroll(rememberScrollState())) {
                        TextButton(onClick = {
                            showSessionMenu = false
                            activity?.requestedOrientation = if (landscape) ActivityInfo.SCREEN_ORIENTATION_PORTRAIT
                                else ActivityInfo.SCREEN_ORIENTATION_LANDSCAPE
                        }) { Text(if (landscape) "切换竖屏" else "切换横屏") }
                        TextButton(enabled = !physicalOnly, onClick = { showSessionMenu = false; togglePrivacyScreen() }) {
                            Text(if (options.privacyScreen) "关闭防窥黑幕" else "开启防窥黑幕")
                        }
                        TextButton(onClick = {
                            showSessionMenu = false
                            endPressedInput()
                            options = options.copy(touchMode = if (options.touchMode == TouchControlMode.TRACKPAD_RELATIVE)
                                TouchControlMode.DIRECT_TOUCH else TouchControlMode.TRACKPAD_RELATIVE)
                        }) { Text("切换画面触控方式") }
                        TextButton(onClick = { showSessionMenu = false; showControlCenter = true }) { Text("控制中心") }
                        TextButton(onClick = { showSessionMenu = false; showAgentIdentity = true }) {
                            Text("AI 助手授权")
                        }
                        TextButton(onClick = { showSessionMenu = false; showTerminal = true }) { Text("终端") }
                        TextButton(onClick = { showSessionMenu = false; showFiles = true }) { Text("文件") }
                        TextButton(onClick = { showSessionMenu = false; showClipboard = true }) { Text("剪贴板") }
                        if (streamStatus?.desktopState == "lock_screen") {
                            TextButton(onClick = { showSessionMenu = false; showQuickUnlock = true }) { Text("解锁电脑") }
                        }
                    }
                },
                confirmButton = {
                    TextButton(onClick = { showSessionMenu = false; confirmDisconnect = true }) { Text("返回设备列表") }
                },
                dismissButton = { TextButton(onClick = { showSessionMenu = false }) { Text("关闭") } }
            )
        }

        if (showAgentIdentity) {
            AgentIdentityDialog(onDismiss = { showAgentIdentity = false })
        }

        if (agent.response.state == "confirm" && !agent.pauseRequired) {
            AlertDialog(
                onDismissRequest = {},
                title = { Text("确认 AI 操作") },
                text = { Text(agent.response.confirmation ?: agent.response.focus?.step_label ?: "需要确认才能执行。") },
                confirmButton = { TextButton(enabled = !agent.busy, onClick = { requestAgent("allow") }) { Text("允许执行") } },
                dismissButton = {
                    Row {
                        TextButton(enabled = !agent.busy, onClick = { agent.visible = false; requestAgent("manual") }) {
                            Text("我自己改")
                        }
                        TextButton(enabled = !agent.busy, onClick = { requestAgent("cancel") }) { Text("取消") }
                    }
                }
            )
        }


        if (toastMsg != null) {
            Surface(
                color = Color(0xD9111318),
                shape = RoundedCornerShape(999.dp),
                border = BorderStroke(0.5.dp, Color.White.copy(alpha = 0.14f)),
                modifier = Modifier
                    .align(Alignment.TopCenter)
                    .padding(top = 52.dp)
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
                Surface(color = StreamBarColor) {
                    Row(Modifier.fillMaxWidth().padding(horizontal = 6.dp, vertical = 2.dp),
                        verticalAlignment = Alignment.CenterVertically) {
                        BasicTextField(
                            value = kbdFieldValue,
                            onValueChange = { next ->
                                val content = next.text.removePrefix(REMOTE_IME_SENTINEL)
                                if (next.composition == null && activeStickyMask() != 0 &&
                                    content.length == 1 && content[0].code in 0x20..0x7E) {
                                    sendTypedChar(content[0])
                                    kbdFieldValue = emptyRemoteDraft()
                                } else {
                                    val update = updateRemoteDraft(kbdFieldValue, next)
                                    kbdFieldValue = update.value
                                    if (update.remoteBackspace) sendKeyTap(0x08)
                                }
                            },
                            keyboardOptions = KeyboardOptions(
                                capitalization = KeyboardCapitalization.None,
                                autoCorrectEnabled = false,
                                keyboardType = KeyboardType.Text,
                                imeAction = ImeAction.Default
                            ),
                            visualTransformation = RemoteDraftVisualTransformation,
                            textStyle = androidx.compose.ui.text.TextStyle(color = Color.White, fontSize = 15.sp),
                            cursorBrush = androidx.compose.ui.graphics.SolidColor(StreamAccentColor),
                            modifier = Modifier.weight(1f).focusRequester(kbdFocusRequester)
                                .semantics { contentDescription = "远端文本，回车换行" },
                            minLines = 1,
                            maxLines = if (sideDock) 2 else 3,
                            decorationBox = { inner ->
                                Box(Modifier.fillMaxWidth().heightIn(min = 34.dp).padding(horizontal = 8.dp),
                                    contentAlignment = Alignment.CenterStart) {
                                    if (kbdFieldValue.text == REMOTE_IME_SENTINEL) {
                                        Text("输入文字，回车换行", color = Color(0xFFA9BBDC), fontSize = 13.sp)
                                    }
                                    inner()
                                }
                            }
                        )
                        IconButton(
                            enabled = kbdFieldValue.composition == null &&
                                kbdFieldValue.text.removePrefix(REMOTE_IME_SENTINEL).isNotEmpty(),
                            onClick = {
                                sendUnicodeTextViaSidecar(kbdFieldValue.text.removePrefix(REMOTE_IME_SENTINEL))
                                kbdFieldValue = emptyRemoteDraft()
                            }
                        ) { Icon(Icons.AutoMirrored.Outlined.Send, contentDescription = "发送文字", tint = StreamAccentColor) }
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
                                                    toastMsg = "已输入 ${macro.label}"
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
                                                contentDescription = "删除宏",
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
                                AccessoryKeyButton(label = "+ 添加宏") {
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
                                AccessoryKeyButton("宏", active = showMacroRow) {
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
        ControlCenterSheet(
            hostName = peer.hostname,
            hostOs = peer.os,
            peerEndpointId = peer.endpoint_id.ifBlank { peer.device_id },
            linkBadge = liveLinkBadge,
            engineBadge = engineBadge,
            isCoreEngine = isCoreEngine,
            physicalOnly = physicalOnly,
            sidecarBaseUrl = tunnel.sidecarBaseUrl(),
            trustToken = config.trustToken,
            options = options,
            onOptionsChange = { options = it },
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
            onDismiss = { showControlCenter = false }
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
        UnlockDesktopDialog(
            hostName = peer.hostname,
            peerKey = unlockKey,
            unlocking = quickUnlocking,
            onDismiss = { if (!quickUnlocking) showQuickUnlock = false },
            onUnlock = { password, rememberLocally ->
                scope.launch {
                    quickUnlocking = true
                    if (rememberLocally) {
                        SecurePasswordStore.savePassword(context, unlockKey, password)
                    }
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
                            }.getOrElse { UnlockDesktopResp(ok = false, error = "解锁请求失败") }
                        }
                    }
                    quickUnlocking = false
                    showQuickUnlock = false
                    toastMsg = if (res.ok) {
                        res.message?.ifBlank { "已发送解锁指令" } ?: "已发送解锁指令"
                    } else {
                        res.error ?: res.message ?: "解锁失败"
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
            title = { Text("添加自定义快捷宏") },
            text = {
                Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
                    OutlinedTextField(
                        value = labelInput,
                        onValueChange = { labelInput = it },
                        label = { Text("按钮名称（如 邮箱 / 常用路径）") },
                        singleLine = true,
                        modifier = Modifier.fillMaxWidth()
                    )
                    OutlinedTextField(
                        value = textInput,
                        onValueChange = { textInput = it },
                        label = { Text("一键输入的文本或代码片段") },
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
                    Text("保存")
                }
            },
            dismissButton = {
                TextButton(onClick = { showAddMacroDialog = false }) {
                    Text("取消")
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


private data class AgentSession(val stream: Long, val generation: String)

private tailrec fun Context.streamActivity(): Activity? = when (this) {
    is Activity -> this
    is ContextWrapper -> baseContext.streamActivity()
    else -> null
}

private val RemoteDraftVisualTransformation = VisualTransformation { content ->
    if (!content.text.startsWith(REMOTE_IME_SENTINEL)) TransformedText(content, OffsetMapping.Identity)
    else TransformedText(AnnotatedString(content.text.removePrefix(REMOTE_IME_SENTINEL)), object : OffsetMapping {
        override fun originalToTransformed(offset: Int) = (offset - 1).coerceAtLeast(0)
        override fun transformedToOriginal(offset: Int) = offset + 1
    })
}
