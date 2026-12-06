package com.fastdesk.mobile

import android.media.MediaCodec
import android.media.MediaFormat
import android.view.MotionEvent
import android.view.SurfaceHolder
import android.view.SurfaceView
import androidx.compose.foundation.background
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.viewinterop.AndroidView
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import java.net.DatagramPacket
import java.net.DatagramSocket
import java.net.InetAddress
import java.nio.ByteBuffer

/**
 * Hardware low-latency HEVC / H.264 MediaCodec wrapper bound to an Android SurfaceView.
 */
class MediaCodecVideoDecoder(
    private val mimeType: String = MediaFormat.MIMETYPE_VIDEO_HEVC,
    private val width: Int = 2560,
    private val height: Int = 1600
) {
    private var codec: MediaCodec? = null

    fun configure(surface: android.view.Surface) {
        release()
        val format = MediaFormat.createVideoFormat(mimeType, width, height).apply {
            setInteger(MediaFormat.KEY_LOW_LATENCY, 1)
            setInteger(MediaFormat.KEY_OPERATING_RATE, Short.MAX_VALUE.toInt())
        }
        runCatching {
            val instance = MediaCodec.createDecoderByType(mimeType)
            instance.configure(format, surface, null, 0)
            instance.start()
            codec = instance
        }
    }

    fun submitFrame(nalPayload: ByteArray, ptsUs: Long, isConfig: Boolean) {
        val instance = codec ?: return
        val inIdx = runCatching { instance.dequeueInputBuffer(0) }.getOrDefault(-1)
        if (inIdx >= 0) {
            val buf: ByteBuffer? = instance.getInputBuffer(inIdx)
            buf?.clear()
            buf?.put(nalPayload)
            val flags = if (isConfig) MediaCodec.BUFFER_FLAG_CODEC_CONFIG else 0
            runCatching { instance.queueInputBuffer(inIdx, 0, nalPayload.size, ptsUs, flags) }
        }
        val info = MediaCodec.BufferInfo()
        var outIdx = runCatching { instance.dequeueOutputBuffer(info, 0) }.getOrDefault(-1)
        while (outIdx >= 0) {
            runCatching { instance.releaseOutputBuffer(outIdx, true) }
            outIdx = runCatching { instance.dequeueOutputBuffer(info, 0) }.getOrDefault(-1)
        }
    }

    fun release() {
        runCatching {
            codec?.stop()
            codec?.release()
        }
        codec = null
    }
}

class LoopbackUdpControlSender(private val port: Int) {
    private val socket = DatagramSocket()
    private val localhost = InetAddress.getByName("127.0.0.1")

    fun sendEvents(events: List<MoonlightInputEventDto>) {
        if (port <= 0 || events.isEmpty()) return
        for (ev in events) {
            val bytes = encodePacket(ev) ?: continue
            runCatching {
                val pkt = DatagramPacket(bytes, bytes.size, localhost, port)
                socket.send(pkt)
            }
        }
    }

    private fun encodePacket(ev: MoonlightInputEventDto): ByteArray? {
        val buf = ByteBuffer.allocate(16)
        when (ev.kind) {
            "mouse_move_rel" -> {
                buf.put(0x01)
                buf.putShort(ev.dx)
                buf.putShort(ev.dy)
            }
            "mouse_move_abs" -> {
                buf.put(0x02)
                buf.putShort(ev.x)
                buf.putShort(ev.y)
                buf.putShort(ev.ref_w)
                buf.putShort(ev.ref_h)
            }
            "mouse_button" -> {
                buf.put(0x03)
                buf.put(ev.action.toByte())
                buf.put(ev.button.toByte())
            }
            "high_res_scroll" -> {
                buf.put(0x04)
                buf.putShort(ev.delta_v)
                buf.putShort(ev.delta_h)
            }
            "keyboard" -> {
                buf.put(0x05)
                buf.putShort(ev.vk)
                buf.put(if (ev.down) 0x03 else 0x04)
                buf.put(ev.modifiers.toByte())
            }
            else -> return null
        }
        val out = ByteArray(buf.position())
        buf.flip()
        buf.get(out)
        return out
    }

    fun close() {
        runCatching { socket.close() }
    }
}

@Composable
fun StreamScreen(
    peer: PeerDevice,
    tunnel: TunnelConnectResp,
    trustToken: String,
    onDisconnect: () -> Unit
) {
    val scope = rememberCoroutineScope()
    var options by remember { mutableStateOf(StreamSessionOptions()) }
    var zoom by remember { mutableFloatStateOf(1f) }
    var panX by remember { mutableFloatStateOf(0f) }
    var panY by remember { mutableFloatStateOf(0f) }
    var showHud by remember { mutableStateOf(true) }
    var showKeyboardBar by remember { mutableStateOf(true) }
    var stickyCtrl by remember { mutableStateOf(false) }
    var stickyAlt by remember { mutableStateOf(false) }
    var stickyWin by remember { mutableStateOf(false) }
    var showControlCenter by remember { mutableStateOf(false) }
    var showFiles by remember { mutableStateOf(false) }
    var showClipboard by remember { mutableStateOf(false) }
    var toastMsg by remember { mutableStateOf<String?>(null) }

    val udpSender = remember(tunnel.local_control_udp_port) {
        LoopbackUdpControlSender(tunnel.local_control_udp_port)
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

    DisposableEffect(Unit) {
        onDispose {
            NativeCore.touchDestroy(touchHandle)
            udpSender.close()
        }
    }

    LaunchedEffect(options.touchMode) {
        NativeCore.touchSetMode(touchHandle, options.touchMode.code)
    }

    LaunchedEffect(options.width, options.height) {
        NativeCore.touchSetViewport(touchHandle, 1080f, 1920f, options.width, options.height)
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
                    scope.launch(Dispatchers.IO) { udpSender.sendEvents(evs) }
                }
            }
        }
    }

    fun sendShortcut(name: String, label: String) {
        val raw = NativeCore.shortcutEventsJson(name)
        val evs = runCatching {
            NativeCore.json.decodeFromString<List<MoonlightInputEventDto>>(raw)
        }.getOrDefault(emptyList())
        scope.launch(Dispatchers.IO) { udpSender.sendEvents(evs) }
        toastMsg = "已发送 $label"
    }

    Box(
        modifier = Modifier
            .fillMaxSize()
            .background(Color.Black)
    ) {
        AndroidView(
            factory = { ctx ->
                val decoder = MediaCodecVideoDecoder(
                    width = options.width,
                    height = options.height
                )
                SurfaceView(ctx).apply {
                    holder.addCallback(object : SurfaceHolder.Callback {
                        override fun surfaceCreated(holder: SurfaceHolder) {
                            decoder.configure(holder.surface)
                        }

                        override fun surfaceChanged(
                            holder: SurfaceHolder,
                            format: Int,
                            width: Int,
                            height: Int
                        ) {
                            NativeCore.touchSetViewport(
                                touchHandle,
                                width.toFloat(),
                                height.toFloat(),
                                options.width,
                                options.height
                            )
                        }

                        override fun surfaceDestroyed(holder: SurfaceHolder) {
                            decoder.release()
                        }
                    })
                    setOnTouchListener { v, event ->
                        NativeCore.touchSetViewport(
                            touchHandle,
                            v.width.toFloat().coerceAtLeast(1f),
                            v.height.toFloat().coerceAtLeast(1f),
                            options.width,
                            options.height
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
                            kotlinx.serialization.builtins.ListSerializer(TouchPointDto.serializer()),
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
                            scope.launch(Dispatchers.IO) { udpSender.sendEvents(forwarded) }
                        }
                        true
                    }
                }
            },
            modifier = Modifier
                .fillMaxSize()
                .graphicsLayer {
                    scaleX = zoom
                    scaleY = zoom
                    translationX = panX
                    translationY = panY
                }
        )

        // Top HUD capsule
        if (showHud) {
            Surface(
                color = Color(0xCC181A20),
                shape = RoundedCornerShape(16.dp),
                modifier = Modifier
                    .align(Alignment.TopCenter)
                    .padding(top = 10.dp, start = 12.dp, end = 12.dp)
                    .fillMaxWidth()
            ) {
                Row(
                    modifier = Modifier.padding(horizontal = 10.dp, vertical = 6.dp),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(8.dp)
                ) {
                    IconButton(onClick = onDisconnect, modifier = Modifier.size(32.dp)) {
                        Icon(Icons.Outlined.Close, contentDescription = "断开", tint = Color.White)
                    }
                    Column(modifier = Modifier.weight(1f)) {
                        Text(
                            "${peer.hostname} · ${peer.linkBadgeText()}",
                            color = Color.White,
                            fontSize = 12.sp,
                            fontWeight = FontWeight.SemiBold,
                            maxLines = 1
                        )
                        Text(
                            "${options.width}×${options.height} · ${options.fps}Hz · ${if (options.chroma444) "4:4:4" else "4:2:0"}",
                            color = Color.White.copy(alpha = 0.7f),
                            fontFamily = FontFamily.Monospace,
                            fontSize = 10.sp
                        )
                    }
                    if (zoom > 1.02f) {
                        TextButton(onClick = {
                            val raw = NativeCore.touchResetZoomJson(touchHandle)
                            val ev = runCatching {
                                NativeCore.json.decodeFromString(MoonlightInputEventDto.serializer(), raw)
                            }.getOrNull()
                            if (ev != null) {
                                zoom = ev.zoom
                                panX = ev.pan_x
                                panY = ev.pan_y
                            }
                        }) {
                            Text(String.format("%.1f×", zoom), color = Color.White, fontSize = 11.sp)
                        }
                    }
                    IconButton(onClick = { showFiles = true }, modifier = Modifier.size(32.dp)) {
                        Icon(Icons.Outlined.Folder, contentDescription = "文件", tint = Color.White)
                    }
                    IconButton(onClick = { showClipboard = true }, modifier = Modifier.size(32.dp)) {
                        Icon(Icons.Outlined.ContentPaste, contentDescription = "剪贴板", tint = Color.White)
                    }
                    IconButton(onClick = { showControlCenter = true }, modifier = Modifier.size(32.dp)) {
                        Icon(Icons.Outlined.Tune, contentDescription = "控制中心", tint = Color(0xFF60A5FA))
                    }
                    IconButton(onClick = { showHud = false }, modifier = Modifier.size(28.dp)) {
                        Icon(Icons.Outlined.KeyboardArrowUp, contentDescription = "隐藏", tint = Color.White)
                    }
                }
            }
        } else {
            IconButton(
                onClick = { showHud = true },
                modifier = Modifier
                    .align(Alignment.TopEnd)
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
                    .padding(top = 74.dp)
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

        // Bottom touch mode pill & virtual shortcut bar
        Column(
            modifier = Modifier
                .align(Alignment.BottomCenter)
                .padding(bottom = 12.dp),
            horizontalAlignment = Alignment.CenterHorizontally,
            verticalArrangement = Arrangement.spacedBy(8.dp)
        ) {
            Surface(
                color = Color(0xCC181A20),
                shape = RoundedCornerShape(999.dp)
            ) {
                Row(
                    modifier = Modifier.padding(horizontal = 10.dp, vertical = 4.dp),
                    horizontalArrangement = Arrangement.spacedBy(6.dp),
                    verticalAlignment = Alignment.CenterVertically
                ) {
                    TouchControlMode.entries.forEach { mode ->
                        FilterChip(
                            selected = options.touchMode == mode,
                            onClick = { options = options.copy(touchMode = mode) },
                            label = { Text(mode.title, fontSize = 12.sp) }
                        )
                    }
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
                                scope.launch(Dispatchers.IO) { udpSender.sendEvents(evs) }
                            },
                            label = { Text("拖拽锁", fontSize = 12.sp) }
                        )
                    }
                    IconButton(onClick = { showKeyboardBar = !showKeyboardBar }, modifier = Modifier.size(32.dp)) {
                        Icon(Icons.Outlined.Keyboard, contentDescription = "快捷键栏", tint = Color.White)
                    }
                }
            }

            if (showKeyboardBar) {
                Surface(
                    color = Color(0xCC181A20),
                    shape = RoundedCornerShape(14.dp),
                    modifier = Modifier
                        .padding(horizontal = 12.dp)
                        .fillMaxWidth()
                ) {
                    Row(
                        modifier = Modifier
                            .horizontalScroll(rememberScrollState())
                            .padding(horizontal = 10.dp, vertical = 6.dp),
                        horizontalArrangement = Arrangement.spacedBy(6.dp)
                    ) {
                        ModifierKeyChip("Ctrl", stickyCtrl) { stickyCtrl = !stickyCtrl }
                        ModifierKeyChip("Alt", stickyAlt) { stickyAlt = !stickyAlt }
                        ModifierKeyChip("Win", stickyWin) { stickyWin = !stickyWin }
                        ShortcutKeyChip("Esc") { sendShortcut("esc", "Esc") }
                        ShortcutKeyChip("Tab") { sendShortcut("tab", "Tab") }
                        ShortcutKeyChip("Del") { sendShortcut("del", "Del") }
                        ShortcutKeyChip("复制") { sendShortcut("copy", "复制") }
                        ShortcutKeyChip("粘贴") { sendShortcut("paste", "粘贴") }
                        ShortcutKeyChip("任务管理器") { sendShortcut("taskmgr", "任务管理器") }
                    }
                }
            }
        }
    }

    if (showControlCenter) {
        ControlCenterSheet(
            hostName = peer.hostname,
            hostOs = peer.os,
            linkBadge = peer.linkBadgeText(),
            sidecarBaseUrl = tunnel.sidecarBaseUrl(),
            trustToken = trustToken,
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
            trustToken = trustToken,
            onDismiss = { showFiles = false }
        )
    }

    if (showClipboard) {
        ClipboardSyncSheet(
            hostName = peer.hostname,
            baseUrl = tunnel.sidecarBaseUrl(),
            trustToken = trustToken,
            onDismiss = { showClipboard = false }
        )
    }
}

@Composable
private fun ModifierKeyChip(title: String, active: Boolean, onClick: () -> Unit) {
    FilterChip(
        selected = active,
        onClick = onClick,
        label = { Text(title, fontSize = 12.sp, color = Color.White) }
    )
}

@Composable
private fun ShortcutKeyChip(title: String, onClick: () -> Unit) {
    AssistChip(
        onClick = onClick,
        label = { Text(title, fontSize = 12.sp, color = Color.White) }
    )
}
