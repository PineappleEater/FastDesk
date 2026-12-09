package com.fastdesk.mobile

import android.content.Context
import android.graphics.SurfaceTexture
import android.media.MediaCodec
import android.media.MediaFormat
import android.os.Build
import android.view.MotionEvent
import android.view.Surface
import android.view.TextureView
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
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
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalSoftwareKeyboardController
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.TextFieldValue
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.viewinterop.AndroidView
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import kotlinx.serialization.builtins.ListSerializer
import kotlinx.serialization.decodeFromString
import java.nio.ByteBuffer
import java.util.concurrent.Executors

private const val FD_FRAME_FLAG_CONFIG = 0x01
private const val FD_FRAME_FLAG_HEVC = 0x04

private const val MOD_SHIFT = 0x01
private const val MOD_CTRL = 0x02
private const val MOD_ALT = 0x04
private const val MOD_META = 0x08
private const val MOD_EXTENDED = 0x10

private const val PREF_STREAM_CUSTOM_MACROS = "stream_custom_macros_json"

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
    fun submitWirePacket(packet: ByteArray) {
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
        releaseLocked()
        activeSurface = null
        cachedConfig = null
    }
}

/**
 * Serializes translated input events into Rust's live FastDesk Core / Moonlight input channel
 * so touches, trackpad deltas, and keyboard chords arrive in strict FIFO order.
 */
class MoonlightInputDispatcher {
    private val executor = Executors.newSingleThreadExecutor { r ->
        Thread(r, "fastdesk-input").apply { isDaemon = true }
    }

    fun sendEvents(events: List<MoonlightInputEventDto>) {
        if (events.isEmpty()) return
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

    fun close() {
        executor.shutdownNow()
    }
}

@Composable
fun StreamScreen(
    config: WorkspaceConfig,
    peer: PeerDevice,
    tunnel: TunnelConnectResp,
    onDisconnect: () -> Unit
) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val prefs = remember { context.getSharedPreferences("fastdesk_mobile", Context.MODE_PRIVATE) }

    var options by remember { mutableStateOf(StreamSessionOptions()) }
    var zoom by remember { mutableFloatStateOf(1f) }
    var panX by remember { mutableFloatStateOf(0f) }
    var panY by remember { mutableFloatStateOf(0f) }
    var showHud by remember { mutableStateOf(true) }
    var showKeyboardBar by remember { mutableStateOf(false) }
    var systemKeyboardActive by remember { mutableStateOf(false) }
    var kbdFieldValue by remember { mutableStateOf(TextFieldValue(" ", TextRange(1))) }
    val kbdFocusRequester = remember { FocusRequester() }
    val softwareKeyboard = LocalSoftwareKeyboardController.current
    var stickyCtrl by remember { mutableStateOf(false) }
    var stickyAlt by remember { mutableStateOf(false) }
    var stickyWin by remember { mutableStateOf(false) }
    var showControlCenter by remember { mutableStateOf(false) }
    var showFiles by remember { mutableStateOf(false) }
    var showClipboard by remember { mutableStateOf(false) }
    var showTerminal by remember { mutableStateOf(false) }
    var showQuickUnlock by remember { mutableStateOf(false) }
    var quickUnlocking by remember { mutableStateOf(false) }
    var showAddMacroDialog by remember { mutableStateOf(false) }
    var toastMsg by remember { mutableStateOf<String?>(null) }
    var streamStatus by remember { mutableStateOf<StreamStatusResp?>(null) }
    var retryToken by remember { mutableIntStateOf(0) }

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

    val inputDispatcher = remember { MoonlightInputDispatcher() }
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

    DisposableEffect(touchHandle) {
        onDispose {
            NativeCore.touchDestroy(touchHandle)
        }
    }

    DisposableEffect(inputDispatcher, videoDecoder) {
        onDispose {
            NativeCore.streamStop()
            videoDecoder.release()
            inputDispatcher.close()
        }
    }

    var surfaceSize by remember { mutableStateOf(1080f to 1920f) }

    // Connect via Native FastDesk Core (fastdesk-core/1) first with automatic transparent Apollo/Moonlight fallback
    LaunchedEffect(
        tunnel.session_id,
        options.width,
        options.height,
        options.fps,
        options.chroma444,
        options.preset,
        retryToken
    ) {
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
        val savedUnlockPw = SecurePasswordStore.getPassword(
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
        val reqJson = NativeCore.json.encodeToString(CoreStreamStartRequestDto.serializer(), coreReq)
        withContext(Dispatchers.IO) {
            NativeCore.coreStartStream(reqJson)
        }
    }

    // Dedicated background hardware decode loop draining Annex-B frames from Rust core
    LaunchedEffect(videoDecoder) {
        withContext(Dispatchers.IO) {
            while (isActive) {
                val packet = NativeCore.streamNextFrame(50L)
                if (packet != null && packet.size > 17) {
                    videoDecoder.submitWirePacket(packet)
                }
            }
        }
    }

    // Live stream telemetry poller (500ms)
    LaunchedEffect(tunnel.session_id) {
        while (isActive) {
            val raw = withContext(Dispatchers.IO) { NativeCore.streamStatusJson() }
            runCatching {
                NativeCore.json.decodeFromString(StreamStatusResp.serializer(), raw)
            }.getOrNull()?.let { st ->
                streamStatus = st
            }
            delay(500)
        }
    }

    LaunchedEffect(options.touchMode) {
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
    }

    // Long-press ticker for 480ms right-click recognition
    LaunchedEffect(touchHandle) {
        while (true) {
            delay(85)
            val jsonStr = NativeCore.touchTickLongPressJson(touchHandle, System.currentTimeMillis())
            if (jsonStr != "[]") {
                val evs = runCatching {
                    NativeCore.json.decodeFromString<List<MoonlightInputEventDto>>(jsonStr)
                }.getOrDefault(emptyList())
                if (evs.isNotEmpty()) {
                    inputDispatcher.sendEvents(evs)
                }
            }
        }
    }

    fun activeStickyMask(): Int =
        (if (stickyCtrl) MOD_CTRL else 0) or
            (if (stickyAlt) MOD_ALT else 0) or
            (if (stickyWin) MOD_META else 0)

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
        if (!label.isNullOrBlank()) {
            toastMsg = "已发送 $label"
        }
    }

    fun sendArrowKey(vk: Int) {
        val mods = MOD_EXTENDED or activeStickyMask()
        inputDispatcher.sendEvents(
            listOf(
                MoonlightInputEventDto(kind = "keyboard", vk = vk.toShort(), down = true, modifiers = mods),
                MoonlightInputEventDto(kind = "keyboard", vk = vk.toShort(), down = false, modifiers = MOD_EXTENDED)
            )
        )
    }

    fun sendUnicodeTextViaSidecar(text: String) {
        if (text.isEmpty()) return
        scope.launch {
            val raw = withContext(Dispatchers.IO) {
                NativeCore.sidecarInputText(tunnel.sidecarBaseUrl(), config.trustToken, text)
            }
            val res = runCatching {
                NativeCore.json.decodeFromString(GenericOkResp.serializer(), raw)
            }.getOrNull()
            if (res?.ok == false && !res.error.isNullOrBlank()) {
                toastMsg = "文本输入失败: ${res.error}"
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
            sendUnicodeTextViaSidecar(ch.toString())
            return
        }
        val (vk, shift) = pair
        val mods = shift or activeStickyMask()
        val evs = listOf(
            MoonlightInputEventDto(kind = "keyboard", vk = vk.toShort(), down = true, modifiers = mods),
            MoonlightInputEventDto(kind = "keyboard", vk = vk.toShort(), down = false, modifiers = 0)
        )
        inputDispatcher.sendEvents(evs)
    }

    LaunchedEffect(systemKeyboardActive) {
        if (systemKeyboardActive) {
            kbdFocusRequester.requestFocus()
            softwareKeyboard?.show()
        } else {
            softwareKeyboard?.hide()
        }
    }

    val engineBadge = streamStatus?.engineBadgeLabel().orEmpty()
    val isCoreEngine = streamStatus?.isCoreEngine() ?: true
    val liveLinkBadge = remember(streamStatus?.linkMode, streamStatus?.rtt_ms, peer) {
        val lm = streamStatus?.linkMode?.takeIf { it.isNotBlank() } ?: peer.link_mode
        val rtt = streamStatus?.rtt_ms?.takeIf { it > 0 } ?: tunnel.rtt_ms.takeIf { it > 0 }
        when (lm) {
            "lan" -> if (rtt != null) "局域网直连 ${rtt}ms" else "局域网直连"
            "campus" -> if (rtt != null) "校园网直连 ${rtt}ms" else "校园网直连"
            "relay" -> if (rtt != null) "加密中继 ${rtt}ms" else "加密中继"
            else -> if (rtt != null) "P2P 直连 ${rtt}ms" else "P2P 直连"
        }
    }

    Box(
        modifier = Modifier
            .fillMaxSize()
            .background(Color.Black)
    ) {
        // Composition-aware hidden IME bridge supporting Chinese/Japanese/Emoji via Sidecar /v1/input/text
        BasicTextField(
            value = kbdFieldValue,
            onValueChange = { next ->
                // Preserve IME Pinyin/CJK composing session until the user commits a candidate
                if (next.composition != null) {
                    kbdFieldValue = next
                    return@BasicTextField
                }
                if (next.text.isEmpty()) {
                    val bs = listOf(
                        MoonlightInputEventDto(kind = "keyboard", vk = 0x08, down = true, modifiers = activeStickyMask()),
                        MoonlightInputEventDto(kind = "keyboard", vk = 0x08, down = false, modifiers = 0)
                    )
                    inputDispatcher.sendEvents(bs)
                } else {
                    val committed = if (next.text.startsWith(" ")) next.text.substring(1) else next.text
                    if (committed.isNotEmpty()) {
                        val hasNonAscii = committed.any { it.code > 0x7E }
                        if (hasNonAscii || (committed.length > 1 && activeStickyMask() == 0)) {
                            sendUnicodeTextViaSidecar(committed)
                        } else {
                            committed.forEach { sendTypedChar(it) }
                        }
                    }
                }
                kbdFieldValue = TextFieldValue(" ", TextRange(1))
            },
            keyboardOptions = KeyboardOptions(imeAction = ImeAction.Send),
            keyboardActions = KeyboardActions(onSend = { sendTypedChar('\n') }),
            modifier = Modifier
                .size(1.dp)
                .alpha(0f)
                .focusRequester(kbdFocusRequester)
        )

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
            modifier = Modifier
                .fillMaxSize()
                .graphicsLayer {
                    clip = true
                    scaleX = zoom
                    scaleY = zoom
                    translationX = panX
                    translationY = panY
                }
        )

        // Untransformed raw multi-touch overlay so zoom/pan graphicsLayer never distorts touch coordinates
        AndroidView(
            factory = { ctx ->
                android.view.View(ctx).apply {
                    setOnTouchListener { v, event ->
                        val vw = v.width.toFloat().coerceAtLeast(1f)
                        val vh = v.height.toFloat().coerceAtLeast(1f)
                        if (surfaceSize.first != vw || surfaceSize.second != vh) {
                            surfaceSize = vw to vh
                        }
                        NativeCore.touchSetViewport(
                            touchHandle,
                            vw,
                            vh,
                            latestStreamSize.first,
                            latestStreamSize.second
                        )
                        val pts = mutableListOf<TouchPointDto>()
                        val actionMasked = event.actionMasked
                        val actionIndex = event.actionIndex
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
                            if (ev.kind == "viewport_changed") {
                                zoom = ev.zoom
                                panX = ev.pan_x
                                panY = ev.pan_y
                            } else {
                                forwarded.add(ev)
                            }
                        }
                        if (forwarded.isNotEmpty()) {
                            inputDispatcher.sendEvents(forwarded)
                        }
                        true
                    }
                }
            },
            modifier = Modifier.fillMaxSize()
        )

        // Connecting / error overlay shown until the first hardware-decoded frame arrives
        if ((streamStatus?.frames_received ?: 0L) == 0L) {
            Surface(
                color = Color(0xCC151820),
                shape = RoundedCornerShape(20.dp),
                border = BorderStroke(0.75.dp, Color.White.copy(alpha = 0.18f)),
                modifier = Modifier
                    .align(Alignment.Center)
                    .padding(horizontal = 32.dp)
            ) {
                Column(
                    modifier = Modifier.padding(horizontal = 24.dp, vertical = 20.dp),
                    horizontalAlignment = Alignment.CenterHorizontally,
                    verticalArrangement = Arrangement.spacedBy(10.dp)
                ) {
                    if (streamStatus?.stage == "error") {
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
                        Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                            Button(onClick = { retryToken += 1 }) {
                                Text("重试连接", fontSize = 12.sp)
                            }
                            OutlinedButton(onClick = { showTerminal = true }) {
                                Text("打开终端", color = Color.White, fontSize = 12.sp)
                            }
                            OutlinedButton(onClick = onDisconnect) {
                                Text("返回", color = Color.White, fontSize = 12.sp)
                            }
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

        // Top HUD Liquid Glass capsule
        if (showHud) {
            Surface(
                color = Color(0xBD1A1D24),
                shape = RoundedCornerShape(999.dp),
                border = BorderStroke(0.75.dp, Color.White.copy(alpha = 0.20f)),
                modifier = Modifier
                    .align(Alignment.TopCenter)
                    .statusBarsPadding()
                    .padding(top = 8.dp, start = 10.dp, end = 10.dp)
                    .fillMaxWidth()
            ) {
                Row(
                    modifier = Modifier.padding(horizontal = 8.dp, vertical = 5.dp),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(5.dp)
                ) {
                    IconButton(onClick = onDisconnect, modifier = Modifier.size(30.dp)) {
                        Icon(Icons.Outlined.Close, contentDescription = "断开", tint = Color.White, modifier = Modifier.size(18.dp))
                    }
                    Column(modifier = Modifier.weight(1f)) {
                        Row(
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.spacedBy(5.dp)
                        ) {
                            Text(
                                "${peer.hostname} · $liveLinkBadge",
                                color = Color.White,
                                fontSize = 12.sp,
                                fontWeight = FontWeight.SemiBold,
                                maxLines = 1,
                                modifier = Modifier.weight(1f, fill = false)
                            )
                            if (engineBadge.isNotBlank()) {
                                Surface(
                                    color = if (engineBadge == "Core") Color(0xFF2563EB) else Color(0xFFD97706),
                                    shape = RoundedCornerShape(999.dp)
                                ) {
                                    Text(
                                        text = engineBadge,
                                        color = Color.White,
                                        fontSize = 9.sp,
                                        fontWeight = FontWeight.Bold,
                                        modifier = Modifier.padding(horizontal = 6.dp, vertical = 1.dp)
                                    )
                                }
                            }
                        }
                        val telemetryLine = run {
                            val st = streamStatus
                            val codecLbl = st?.codec?.takeIf { it.isNotBlank() }
                                ?: if (options.chroma444) "HEVC 10-bit 4:4:4" else "HEVC 4:2:0"
                            if (st != null && st.live_fps > 0.5f) {
                                val rtt = if (st.rtt_ms > 0) st.rtt_ms else tunnel.rtt_ms
                                String.format(
                                    "%d×%d · %.0f fps · %.1f Mbps · %dms · %s",
                                    effectiveStreamW,
                                    effectiveStreamH,
                                    st.live_fps,
                                    st.bitrate_mbps,
                                    rtt,
                                    codecLbl
                                )
                            } else {
                                "${effectiveStreamW}×${effectiveStreamH} · ${options.fps}Hz · $codecLbl"
                            }
                        }
                        Text(
                            telemetryLine,
                            color = Color.White.copy(alpha = 0.7f),
                            fontFamily = FontFamily.Monospace,
                            fontSize = 10.sp,
                            maxLines = 1
                        )
                    }

                    if (streamStatus?.desktopState == "lock_screen") {
                        Surface(
                            color = Color(0xFF2563EB),
                            shape = RoundedCornerShape(999.dp),
                            modifier = Modifier.clickable { showQuickUnlock = true }
                        ) {
                            Text(
                                "解锁",
                                color = Color.White,
                                fontSize = 10.sp,
                                fontWeight = FontWeight.SemiBold,
                                modifier = Modifier.padding(horizontal = 8.dp, vertical = 4.dp)
                            )
                        }
                    }

                    if (zoom > 1.02f) {
                        TextButton(
                            onClick = {
                                val raw = NativeCore.touchResetZoomJson(touchHandle)
                                val ev = runCatching {
                                    NativeCore.json.decodeFromString(MoonlightInputEventDto.serializer(), raw)
                                }.getOrNull()
                                if (ev != null) {
                                    zoom = ev.zoom
                                    panX = ev.pan_x
                                    panY = ev.pan_y
                                }
                            },
                            contentPadding = PaddingValues(horizontal = 6.dp, vertical = 0.dp),
                            modifier = Modifier.defaultMinSize(minWidth = 32.dp, minHeight = 28.dp)
                        ) {
                            Text(String.format("%.1f×", zoom), color = Color.White, fontSize = 11.sp)
                        }
                    }

                    // Built-in shared persistent terminal (>_) toggle
                    IconButton(onClick = { showTerminal = true }, modifier = Modifier.size(30.dp)) {
                        Icon(
                            Icons.Outlined.Terminal,
                            contentDescription = "终端",
                            tint = Color(0xFF4ADE80),
                            modifier = Modifier.size(19.dp)
                        )
                    }
                    IconButton(onClick = { showFiles = true }, modifier = Modifier.size(30.dp)) {
                        Icon(Icons.Outlined.Folder, contentDescription = "文件", tint = Color.White, modifier = Modifier.size(18.dp))
                    }
                    IconButton(onClick = { showClipboard = true }, modifier = Modifier.size(30.dp)) {
                        Icon(Icons.Outlined.ContentPaste, contentDescription = "剪贴板", tint = Color.White, modifier = Modifier.size(18.dp))
                    }
                    IconButton(onClick = { showControlCenter = true }, modifier = Modifier.size(30.dp)) {
                        Icon(Icons.Outlined.Tune, contentDescription = "控制中心", tint = Color(0xFF60A5FA), modifier = Modifier.size(19.dp))
                    }
                    IconButton(onClick = { showHud = false }, modifier = Modifier.size(26.dp)) {
                        Icon(Icons.Outlined.KeyboardArrowUp, contentDescription = "隐藏", tint = Color.White, modifier = Modifier.size(18.dp))
                    }
                }
            }
        } else {
            IconButton(
                onClick = { showHud = true },
                modifier = Modifier
                    .align(Alignment.TopEnd)
                    .statusBarsPadding()
                    .padding(12.dp)
                    .background(Color(0x99181A20), CircleShape)
            ) {
                Icon(Icons.Outlined.KeyboardArrowDown, contentDescription = "展开", tint = Color.White)
            }
        }

        if (toastMsg != null) {
            Surface(
                color = Color(0xCC111318),
                shape = RoundedCornerShape(999.dp),
                modifier = Modifier
                    .align(Alignment.TopCenter)
                    .statusBarsPadding()
                    .padding(top = 68.dp)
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

        // Bottom touch mode pill & customizable coder shortcut bar (automatically lifts above IME)
        Column(
            modifier = Modifier
                .align(Alignment.BottomCenter)
                .navigationBarsPadding()
                .imePadding()
                .padding(bottom = 10.dp),
            horizontalAlignment = Alignment.CenterHorizontally,
            verticalArrangement = Arrangement.spacedBy(8.dp)
        ) {
            // Subtle Chinese / IME composing preview pill when user is composing Pinyin/CJK
            val composingText = kbdFieldValue.text.removePrefix(" ")
            if (systemKeyboardActive && composingText.isNotEmpty()) {
                Surface(
                    color = Color(0xCC1A1D24),
                    shape = RoundedCornerShape(12.dp),
                    border = BorderStroke(0.75.dp, Color(0xFF3B82F6).copy(alpha = 0.6f))
                ) {
                    Text(
                        text = "中文输入: $composingText",
                        color = Color.White,
                        fontSize = 12.sp,
                        modifier = Modifier.padding(horizontal = 12.dp, vertical = 5.dp)
                    )
                }
            }

            Surface(
                color = Color(0xBD1A1D24),
                shape = RoundedCornerShape(999.dp),
                border = BorderStroke(0.75.dp, Color.White.copy(alpha = 0.22f))
            ) {
                val darkGlassChipColors = FilterChipDefaults.filterChipColors(
                    containerColor = Color.White.copy(alpha = 0.12f),
                    labelColor = Color.White,
                    iconColor = Color.White,
                    selectedContainerColor = Color(0xFF2563EB),
                    selectedLabelColor = Color.White,
                    selectedLeadingIconColor = Color.White
                )
                Row(
                    modifier = Modifier.padding(horizontal = 8.dp, vertical = 4.dp),
                    horizontalArrangement = Arrangement.spacedBy(6.dp),
                    verticalAlignment = Alignment.CenterVertically
                ) {
                    FilterChip(
                        selected = showKeyboardBar || systemKeyboardActive,
                        onClick = {
                            val next = !(showKeyboardBar || systemKeyboardActive)
                            showKeyboardBar = next
                            systemKeyboardActive = next
                        },
                        colors = darkGlassChipColors,
                        border = null,
                        leadingIcon = {
                            Icon(Icons.Outlined.Keyboard, contentDescription = null, modifier = Modifier.size(16.dp))
                        },
                        label = { Text("键盘", fontSize = 12.sp) }
                    )
                    FilterChip(
                        selected = options.touchMode == TouchControlMode.TRACKPAD_RELATIVE,
                        onClick = {
                            val nextMode = if (options.touchMode == TouchControlMode.DIRECT_TOUCH) {
                                TouchControlMode.TRACKPAD_RELATIVE
                            } else {
                                TouchControlMode.DIRECT_TOUCH
                            }
                            options = options.copy(
                                touchMode = nextMode,
                                dragLock = if (nextMode == TouchControlMode.DIRECT_TOUCH) false else options.dragLock
                            )
                        },
                        colors = darkGlassChipColors,
                        border = null,
                        label = { Text(options.touchMode.title, fontSize = 12.sp) }
                    )
                    if (options.touchMode == TouchControlMode.TRACKPAD_RELATIVE) {
                        FilterChip(
                            selected = options.dragLock,
                            onClick = {
                                val next = !options.dragLock
                                options = options.copy(dragLock = next)
                                val raw = NativeCore.touchSetDragLockJson(touchHandle, next)
                                val evs = runCatching {
                                    NativeCore.json.decodeFromString<List<MoonlightInputEventDto>>(raw)
                                }.getOrDefault(emptyList())
                                inputDispatcher.sendEvents(evs)
                            },
                            colors = darkGlassChipColors,
                            border = null,
                            label = { Text("拖拽", fontSize = 12.sp) }
                        )
                    }
                }
            }

            if (showKeyboardBar) {
                Surface(
                    color = Color(0xBD1A1D24),
                    shape = RoundedCornerShape(16.dp),
                    border = BorderStroke(0.75.dp, Color.White.copy(alpha = 0.18f)),
                    modifier = Modifier
                        .padding(horizontal = 10.dp)
                        .fillMaxWidth()
                ) {
                    Row(
                        modifier = Modifier
                            .horizontalScroll(rememberScrollState())
                            .padding(horizontal = 10.dp, vertical = 6.dp),
                        horizontalArrangement = Arrangement.spacedBy(6.dp),
                        verticalAlignment = Alignment.CenterVertically
                    ) {
                        ModifierKeyChip(
                            if (systemKeyboardActive) "收起键盘" else "中英键盘",
                            systemKeyboardActive
                        ) { systemKeyboardActive = !systemKeyboardActive }
                        ModifierKeyChip("Ctrl", stickyCtrl) { stickyCtrl = !stickyCtrl }
                        ModifierKeyChip("Alt", stickyAlt) { stickyAlt = !stickyAlt }
                        ModifierKeyChip("Win", stickyWin) { stickyWin = !stickyWin }
                        ShortcutKeyChip("Esc") { sendShortcut("esc", "Esc") }
                        ShortcutKeyChip("Tab") { sendShortcut("tab", "Tab") }
                        ShortcutKeyChip("Ctrl+C") { sendShortcut("copy", "Ctrl+C") }
                        ShortcutKeyChip("Ctrl+V") { sendShortcut("paste", "Ctrl+V") }
                        ShortcutKeyChip("Alt+Tab") {
                            sendKeyChord(listOf(0xA4 to MOD_ALT, 0x09 to 0), "Alt+Tab")
                        }
                        ShortcutKeyChip("Win+D") { sendShortcut("win_d", "Win+D") }
                        ShortcutKeyChip("Ctrl+Shift+P") {
                            sendKeyChord(
                                listOf(0xA2 to MOD_CTRL, 0xA0 to MOD_SHIFT, 0x50 to 0),
                                "Ctrl+Shift+P"
                            )
                        }
                        ShortcutKeyChip("←") { sendArrowKey(0x25) }
                        ShortcutKeyChip("↑") { sendArrowKey(0x26) }
                        ShortcutKeyChip("↓") { sendArrowKey(0x28) }
                        ShortcutKeyChip("→") { sendArrowKey(0x27) }
                        ShortcutKeyChip("Del") { sendShortcut("del", "Del") }
                        ShortcutKeyChip("任务管理器") { sendShortcut("taskmgr", "任务管理器") }
                        customMacros.forEach { macro ->
                            AssistChip(
                                onClick = {
                                    if (macro.command.isNotEmpty()) {
                                        sendUnicodeTextViaSidecar(macro.command)
                                        toastMsg = "已输入 ${macro.label}"
                                    }
                                },
                                trailingIcon = {
                                    Icon(
                                        Icons.Outlined.Close,
                                        contentDescription = "删除宏",
                                        tint = Color.White.copy(alpha = 0.65f),
                                        modifier = Modifier
                                            .size(14.dp)
                                            .clickable {
                                                persistCustomMacros(customMacros.filterNot { it.id == macro.id })
                                            }
                                    )
                                },
                                colors = AssistChipDefaults.assistChipColors(
                                    containerColor = Color(0xFF2563EB).copy(alpha = 0.28f),
                                    labelColor = Color.White
                                ),
                                border = null,
                                label = { Text(macro.label, fontSize = 12.sp, color = Color.White) }
                            )
                        }
                        ShortcutKeyChip("+ 自定义") { showAddMacroDialog = true }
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
            sidecarBaseUrl = tunnel.sidecarBaseUrl(),
            trustToken = config.trustToken,
            options = options,
            onOptionsChange = { options = it },
            onSendShortcut = { name -> sendShortcut(name, name.uppercase()) },
            onDisconnect = onDisconnect,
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
            onDismiss = { showClipboard = false }
        )
    }

    if (showQuickUnlock) {
        val peerKey = peer.endpoint_id.ifBlank { peer.device_id }
        UnlockDesktopDialog(
            hostName = peer.hostname,
            peerKey = peerKey,
            unlocking = quickUnlocking,
            onDismiss = { if (!quickUnlocking) showQuickUnlock = false },
            onUnlock = { password, rememberLocally ->
                scope.launch {
                    quickUnlocking = true
                    if (rememberLocally) {
                        SecurePasswordStore.savePassword(context, peerKey, password)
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

@Composable
private fun ModifierKeyChip(title: String, active: Boolean, onClick: () -> Unit) {
    FilterChip(
        selected = active,
        onClick = onClick,
        colors = FilterChipDefaults.filterChipColors(
            containerColor = Color.White.copy(alpha = 0.14f),
            labelColor = Color.White,
            selectedContainerColor = Color(0xFF2563EB),
            selectedLabelColor = Color.White
        ),
        border = null,
        label = { Text(title, fontSize = 12.sp, color = Color.White) }
    )
}

@Composable
private fun ShortcutKeyChip(title: String, onClick: () -> Unit) {
    AssistChip(
        onClick = onClick,
        colors = AssistChipDefaults.assistChipColors(
            containerColor = Color.White.copy(alpha = 0.12f),
            labelColor = Color.White
        ),
        border = null,
        label = { Text(title, fontSize = 12.sp, color = Color.White) }
    )
}
