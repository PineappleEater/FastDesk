package com.fastdesk.mobile

import android.content.ClipboardManager
import android.content.Context
import android.util.Base64
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.outlined.ArrowBack
import androidx.compose.material.icons.outlined.Add
import androidx.compose.material.icons.outlined.Close
import androidx.compose.material.icons.outlined.Terminal
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.input.key.KeyEventType
import androidx.compose.ui.input.key.isAltPressed
import androidx.compose.ui.input.key.isCtrlPressed
import androidx.compose.ui.input.key.isShiftPressed
import androidx.compose.ui.input.key.key
import androidx.compose.ui.input.key.onPreviewKeyEvent
import androidx.compose.ui.input.key.type
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalSoftwareKeyboardController
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.TextFieldValue
import androidx.compose.ui.text.style.TextDecoration
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.delay
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeoutOrNull
import kotlin.coroutines.coroutineContext
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.contentOrNull
import kotlinx.serialization.json.intOrNull
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import java.io.BufferedInputStream
import java.io.ByteArrayOutputStream
import java.io.EOFException
import java.io.IOException
import java.io.InputStream
import java.io.OutputStream
import java.net.InetSocketAddress
import java.net.Socket
import java.net.URI
import java.net.URLEncoder
import java.nio.ByteBuffer
import java.nio.CharBuffer
import java.nio.charset.CodingErrorAction
import java.security.MessageDigest
import java.security.SecureRandom
import java.util.concurrent.atomic.AtomicBoolean
import java.util.concurrent.atomic.AtomicReference
import javax.net.ssl.SSLSocketFactory

private val TermBg = Color(0xFF0B0D10)
private val TermBarBg = Color(0xFF111419)
private val TermTabActive = Color(0xFF1B2028)
private val TermKeyBg = Color(0xFF1A1F27)
private val TermBorder = Color(0xFF222832)
private val TermFg = Color(0xFFE6EDF3)
private val TermMuted = Color(0xFF8B949E)
private val TermAccent = Color(0xFF3B82F6)
private val TermGreen = Color(0xFF3FB950)
private val TermRed = Color(0xFFF85149)

private const val DEFAULT_FONT_SP = 13f
private const val MAX_TERMINAL_LINES = 400
private const val MAX_TERMINAL_CHARS = 38_000
private const val MAX_SNAPSHOT_BYTES = 48_000
private const val MAX_PENDING_RAW_BYTES = 256 * 1024
private const val MAX_LINE_COLS = 2048
private const val RENDER_FRAME_INTERVAL_MS = 16L
private const val WS_KEEPALIVE_INTERVAL_MS = 15_000L
private const val WS_SOCKET_READ_TIMEOUT_MS = 45_000
private const val WS_CONNECT_TIMEOUT_MS = 4_000
private const val WS_GUID = "256EAFA5-E914-47DA-95CA-C5AB0DC85B11"

private data class TerminalRenderLine(
    val id: Long,
    val content: AnnotatedString,
    val charCount: Int
)

private data class SessionRenderState(
    val lines: List<TerminalRenderLine> = emptyList(),
    val version: Long = 0L,
    val alive: Boolean = true,
    val exitCode: Int? = null
)

@Suppress("UNUSED_PARAMETER")
@Composable
fun TerminalScreen(
    peer: PeerDevice,
    baseUrl: String,
    trustToken: String,
    linkBadge: String = peer.linkBadgeText(),
    onBack: () -> Unit
) {
    val context = LocalContext.current
    val density = LocalDensity.current
    val scope = rememberCoroutineScope()
    val softwareKeyboard = LocalSoftwareKeyboardController.current
    val inputFocusRequester = remember { FocusRequester() }
    val canvasTapInteraction = remember { MutableInteractionSource() }

    // Back detaches cleanly without killing host shell
    BackHandler { onBack() }

    var sessions by remember { mutableStateOf<List<TerminalSessionInfo>>(emptyList()) }
    var activeSessionId by remember { mutableStateOf<String?>(null) }
    var hostOs by remember { mutableStateOf(peer.os) }
    var availableShells by remember { mutableStateOf<List<String>>(emptyList()) }
    var sessionStates by remember { mutableStateOf<Map<String, SessionRenderState>>(emptyMap()) }
    var loadingSessions by remember { mutableStateOf(true) }
    var creatingSession by remember { mutableStateOf(false) }
    var showShellMenu by remember { mutableStateOf(false) }
    var pendingDeleteSession by remember { mutableStateOf<TerminalSessionInfo?>(null) }
    var loadError by remember { mutableStateOf<String?>(null) }

    var stickyCtrl by remember { mutableStateOf(false) }
    var imeField by remember { mutableStateOf(TextFieldValue(" ", TextRange(1))) }

    var canvasSizePx by remember { mutableStateOf(IntSize.Zero) }
    var lastSentDims by remember { mutableStateOf<Triple<String, Int, Int>?>(null) }
    val activeWsRef = remember { AtomicReference<FastDeskTerminalWebSocket?>(null) }
    val inputChannel = remember { Channel<Pair<String, String>>(Channel.UNLIMITED) }
    val wakePoll = remember { Channel<Unit>(Channel.CONFLATED) }

    val listState = rememberLazyListState()
    var stickToBottom by remember { mutableStateOf(true) }

    val computedColsRows = remember(canvasSizePx, density) {
        if (canvasSizePx.width <= 0 || canvasSizePx.height <= 0) {
            80 to 24
        } else {
            val fontPx = with(density) { DEFAULT_FONT_SP.sp.toPx() }
            val padPx = with(density) { 16.dp.toPx() }
            val charW = (fontPx * 0.605f).coerceAtLeast(5f)
            val lineH = (fontPx * 1.32f).coerceAtLeast(10f)
            val cols = ((canvasSizePx.width - padPx) / charW).toInt().coerceIn(24, 240)
            val rows = ((canvasSizePx.height - padPx) / lineH).toInt().coerceIn(8, 120)
            cols to rows
        }
    }
    val latestColsRows by rememberUpdatedState(computedColsRows)

    fun resolvedShellChoices(): List<Pair<String, String>> {
        val isWin = isWindowsDesktop(hostOs) || peer.isWindows()
        val raw = availableShells.ifEmpty {
            if (isWin) listOf("powershell", "wsl2", "cmd") else listOf("zsh", "bash")
        }
        return raw.distinct().map { sh ->
            val label = when (sh.lowercase()) {
                "powershell", "pwsh" -> "PowerShell"
                "wsl2", "wsl" -> "WSL2"
                "cmd" -> "CMD"
                "zsh" -> "zsh"
                "bash" -> "bash"
                else -> sh
            }
            sh to label
        }
    }

    fun shortTabLabel(sess: TerminalSessionInfo, index: Int): String {
        val raw = sess.title.ifBlank { sess.shell }.trim()
        return when (raw.lowercase()) {
            "powershell", "pwsh" -> "PowerShell"
            "wsl2", "wsl" -> "WSL2"
            "cmd" -> "CMD"
            "" -> "shell ${index + 1}"
            else -> raw
        }
    }

    suspend fun createAndAttachSession(shell: String = "", title: String = "") {
        creatingSession = true
        val (cols, rows) = latestColsRows
        val raw = withContext(Dispatchers.IO) {
            NativeCore.terminalCreateSession(baseUrl, trustToken, shell, title, cols, rows)
        }
        val parsed = runCatching {
            NativeCore.json.decodeFromString(TerminalCreateResp.serializer(), raw)
        }.getOrNull()
        creatingSession = false
        val created = parsed?.session
        if (parsed?.ok == true && created != null && created.id.isNotBlank()) {
            sessions = sessions.filterNot { it.id == created.id } + created
            activeSessionId = created.id
            sessionStates = sessionStates + (created.id to SessionRenderState(alive = created.alive))
            loadError = null
            stickToBottom = true
        } else {
            loadError = parsed?.error ?: words("无法新建终端会话", "Could not open a terminal")
        }
    }

    suspend fun refreshSessionList(autoCreateIfEmpty: Boolean) {
        loadingSessions = true
        val raw = withContext(Dispatchers.IO) {
            NativeCore.terminalListSessions(baseUrl, trustToken)
        }
        val parsed = runCatching {
            NativeCore.json.decodeFromString(TerminalListResp.serializer(), raw)
        }.getOrNull()
        loadingSessions = false
        if (parsed?.ok == true) {
            if (parsed.host_os.isNotBlank()) hostOs = parsed.host_os
            if (parsed.available_shells.isNotEmpty()) availableShells = parsed.available_shells
            sessions = parsed.sessions
            loadError = null
            val currentId = activeSessionId
            if (currentId == null || parsed.sessions.none { it.id == currentId }) {
                val first = parsed.sessions.firstOrNull { it.alive } ?: parsed.sessions.firstOrNull()
                if (first != null) {
                    activeSessionId = first.id
                } else if (autoCreateIfEmpty) {
                    createAndAttachSession(shell = parsed.default_shell, title = "")
                }
            }
        } else if (sessions.isEmpty()) {
            loadError = parsed?.error ?: words("没有连上终端", "Could not reach the terminal")
        }
    }

    fun sendRawData(data: String) {
        val sid = activeSessionId ?: return
        if (data.isEmpty()) return
        stickToBottom = true
        inputChannel.trySend(sid to data)
    }

    fun sendWithStickyCtrl(text: String) {
        if (stickyCtrl && text.length == 1) {
            val ch = text[0].uppercaseChar()
            stickyCtrl = false
            when {
                ch in 'A'..'Z' -> {
                    sendRawData((ch.code - 'A'.code + 1).toChar().toString())
                    return
                }
                ch == '[' -> {
                    sendRawData("\u001B")
                    return
                }
                ch == '\\' -> {
                    sendRawData("\u001C")
                    return
                }
                ch == ']' -> {
                    sendRawData("\u001D")
                    return
                }
                ch == '^' || ch == '6' -> {
                    sendRawData("\u001E")
                    return
                }
                ch == '_' || ch == '-' -> {
                    sendRawData("\u001F")
                    return
                }
            }
        }
        sendRawData(text)
    }

    fun focusTerminalKeyboard(showIme: Boolean = true) {
        runCatching { inputFocusRequester.requestFocus() }
        if (showIme) {
            softwareKeyboard?.show()
        }
    }

    // Serial FIFO keystroke sender: instant binary WS frames with transparent HTTP fallback
    LaunchedEffect(baseUrl, trustToken) {
        withContext(Dispatchers.IO) {
            for ((sid, data) in inputChannel) {
                val ws = activeWsRef.get()
                val sentOverWs = if (ws != null && ws.sessionId == sid && ws.isOpen) {
                    ws.sendBinary(data.toByteArray(Charsets.UTF_8))
                } else {
                    false
                }
                if (!sentOverWs) {
                    NativeCore.terminalSendInput(baseUrl, trustToken, sid, data)
                    wakePoll.trySend(Unit)
                }
            }
        }
    }

    // Initial session discovery & attach
    LaunchedEffect(baseUrl, trustToken) {
        refreshSessionList(autoCreateIfEmpty = true)
    }

    // Periodic lightweight tab sync so sessions opened on Desktop/iOS appear automatically
    LaunchedEffect(baseUrl, trustToken) {
        while (isActive) {
            delay(6_000)
            val raw = withContext(Dispatchers.IO) {
                NativeCore.terminalListSessions(baseUrl, trustToken)
            }
            val parsed = runCatching {
                NativeCore.json.decodeFromString(TerminalListResp.serializer(), raw)
            }.getOrNull()
            if (parsed?.ok == true) {
                if (parsed.host_os.isNotBlank()) hostOs = parsed.host_os
                if (parsed.available_shells.isNotEmpty()) availableShells = parsed.available_shells
                sessions = parsed.sessions
            }
        }
    }

    // Debounced PTY resize: instant over WebSocket, HTTP fallback otherwise
    LaunchedEffect(activeSessionId, computedColsRows) {
        val sid = activeSessionId ?: return@LaunchedEffect
        val (cols, rows) = computedColsRows
        val target = Triple(sid, cols, rows)
        if (lastSentDims == target) return@LaunchedEffect
        delay(160)
        val ok = withContext(Dispatchers.IO) {
            val ws = activeWsRef.get()
            if (ws != null && ws.sessionId == sid && ws.isOpen && ws.sendResize(cols, rows)) {
                true
            } else {
                val raw = NativeCore.terminalResize(baseUrl, trustToken, sid, cols, rows)
                runCatching {
                    NativeCore.json.decodeFromString(GenericOkResp.serializer(), raw).ok
                }.getOrDefault(false)
            }
        }
        if (ok) {
            lastSentDims = target
        }
    }

    // Real-time binary WebSocket stream for the active session, with automatic HTTP polling fallback
    LaunchedEffect(activeSessionId, baseUrl, trustToken) {
        val sid = activeSessionId ?: return@LaunchedEffect
        val modelLock = Any()
        val model = AnsiTerminalModel()
        val utf8Decoder = Utf8StreamDecoder()
        val rawQueueLock = Any()
        val rawQueue = ArrayDeque<ByteArray>()
        var queuedBytes = 0
        val dataSignal = Channel<Unit>(Channel.CONFLATED)

        val sessionAliveFlag = AtomicBoolean(sessions.firstOrNull { it.id == sid }?.alive ?: true)
        val sessionExitCodeRef = AtomicReference<Int?>(sessions.firstOrNull { it.id == sid }?.exit_code)
        var versionCounter = (sessionStates[sid]?.version ?: 0L)

        fun enqueueRawBytes(bytes: ByteArray, isFirstChunk: Boolean) {
            if (bytes.isEmpty()) return
            val trimmed = if (isFirstChunk && bytes.size > MAX_SNAPSHOT_BYTES) {
                trimSnapshotTailUtf8(bytes, MAX_SNAPSHOT_BYTES)
            } else {
                bytes
            }
            synchronized(rawQueueLock) {
                rawQueue.addLast(trimmed)
                queuedBytes += trimmed.size
                while (queuedBytes > MAX_PENDING_RAW_BYTES && rawQueue.size > 1) {
                    queuedBytes -= rawQueue.removeFirst().size
                }
            }
            dataSignal.trySend(Unit)
        }

        suspend fun drainAndPublish(): Boolean {
            val batch: List<ByteArray> = synchronized(rawQueueLock) {
                if (rawQueue.isEmpty()) return false
                val out = ArrayList<ByteArray>(rawQueue.size)
                while (rawQueue.isNotEmpty()) {
                    out.add(rawQueue.removeFirst())
                }
                queuedBytes = 0
                out
            }
            val snapshot: List<TerminalRenderLine>? = synchronized(modelLock) {
                var mutated = false
                for (chunk in batch) {
                    val decoded = utf8Decoder.decode(chunk)
                    if (decoded.isNotEmpty()) {
                        model.append(decoded)
                        mutated = true
                    }
                }
                if (mutated) model.snapshotLines() else null
            }
            if (snapshot != null) {
                withContext(Dispatchers.Main.immediate) {
                    versionCounter++
                    sessionStates = sessionStates + (
                        sid to SessionRenderState(
                            lines = snapshot,
                            version = versionCounter,
                            alive = sessionAliveFlag.get(),
                            exitCode = sessionExitCodeRef.get()
                        )
                    )
                }
                return true
            }
            return false
        }

        suspend fun publishLifecycleState(alive: Boolean, exitCode: Int?) {
            sessionAliveFlag.set(alive)
            sessionExitCodeRef.set(exitCode)
            val snapshot = synchronized(modelLock) { model.snapshotLines() }
            withContext(Dispatchers.Main.immediate) {
                versionCounter++
                sessionStates = sessionStates + (
                    sid to SessionRenderState(
                        lines = snapshot,
                        version = versionCounter,
                        alive = alive,
                        exitCode = exitCode
                    )
                )
                if (!alive) {
                    sessions = sessions.map {
                        if (it.id == sid) it.copy(alive = false, exit_code = exitCode) else it
                    }
                }
            }
        }

        // Frame-paced consumer: 0ms latency on single keystrokes, capped at 60Hz under heavy floods
        val renderJob = launch(Dispatchers.Default) {
            while (isActive) {
                dataSignal.receive()
                val published = drainAndPublish()
                if (published) {
                    delay(RENDER_FRAME_INTERVAL_MS)
                }
            }
        }

        var useHttpFallback = false
        var wsReconnectAttempts = 0

        try {
            while (isActive && sessionAliveFlag.get() && !useHttpFallback) {
                var gotFirstBinary = false
                var connectedOnce = false
                val ws = FastDeskTerminalWebSocket(
                    sessionId = sid,
                    baseUrl = baseUrl,
                    trustToken = trustToken,
                    onBinary = { payload ->
                        val isFirst = !gotFirstBinary
                        gotFirstBinary = true
                        enqueueRawBytes(payload, isFirstChunk = isFirst)
                    },
                    onText = { text ->
                        val obj = runCatching {
                            NativeCore.json.parseToJsonElement(text) as? JsonObject
                        }.getOrNull() ?: return@FastDeskTerminalWebSocket
                        when (obj["type"]?.jsonPrimitive?.contentOrNull) {
                            "meta" -> {
                                val sessEl = runCatching { obj["session"]?.jsonObject }.getOrNull()
                                val info = sessEl?.let {
                                    runCatching {
                                        NativeCore.json.decodeFromJsonElement(
                                            TerminalSessionInfo.serializer(),
                                            it
                                        )
                                    }.getOrNull()
                                }
                                if (info != null && info.id == sid) {
                                    sessionAliveFlag.set(info.alive)
                                    sessionExitCodeRef.set(info.exit_code)
                                    launch {
                                        sessions = sessions.map { if (it.id == sid) info else it }
                                        if (!info.alive) {
                                            publishLifecycleState(alive = false, exitCode = info.exit_code)
                                        }
                                    }
                                }
                            }
                            "exit" -> {
                                val code = obj["exit_code"]?.jsonPrimitive?.intOrNull
                                sessionAliveFlag.set(false)
                                sessionExitCodeRef.set(code)
                                launch {
                                    drainAndPublish()
                                    publishLifecycleState(alive = false, exitCode = code)
                                }
                            }
                            "pong" -> Unit
                        }
                    }
                )

                // Immediately unblock blocking socket connect/read when switching tabs or leaving screen
                val cancelHook = coroutineContext[Job]?.invokeOnCompletion {
                    ws.closeAsync()
                }

                try {
                    val upgraded = withContext(Dispatchers.IO) { ws.connect() }
                    if (!upgraded) {
                        ws.close()
                        useHttpFallback = true
                        break
                    }

                    connectedOnce = true
                    wsReconnectAttempts = 0
                    activeWsRef.set(ws)

                    // Reset local buffer cleanly before receiving fresh scrollback snapshot from server
                    synchronized(rawQueueLock) {
                        rawQueue.clear()
                        queuedBytes = 0
                    }
                    synchronized(modelLock) {
                        model.reset()
                        utf8Decoder.reset()
                    }

                    val (cols, rows) = latestColsRows
                    withContext(Dispatchers.IO) {
                        if (ws.sendResize(cols, rows)) {
                            lastSentDims = Triple(sid, cols, rows)
                        }
                    }

                    val pingJob = launch(Dispatchers.IO) {
                        while (isActive && ws.isOpen) {
                            delay(WS_KEEPALIVE_INTERVAL_MS)
                            if (!ws.sendPing()) break
                        }
                    }

                    try {
                        withContext(Dispatchers.IO) {
                            ws.runReadLoop()
                        }
                    } finally {
                        pingJob.cancel()
                        if (activeWsRef.get() === ws) {
                            activeWsRef.compareAndSet(ws, null)
                        }
                        ws.closeAsync()
                    }
                } finally {
                    cancelHook?.dispose()
                }

                if (isActive) {
                    drainAndPublish()
                }
                if (!isActive || !sessionAliveFlag.get()) break

                // Transient WS drop after successful connect: brief retry before HTTP fallback
                wsReconnectAttempts++
                if (connectedOnce && wsReconnectAttempts <= 2) {
                    delay(1_200)
                } else {
                    useHttpFallback = true
                }
            }

            // Fallback ONLY if WebSocket upgrade failed or dropped persistently
            if (isActive && useHttpFallback && sessionAliveFlag.get()) {
                synchronized(rawQueueLock) {
                    rawQueue.clear()
                    queuedBytes = 0
                }
                synchronized(modelLock) {
                    model.reset()
                    utf8Decoder.reset()
                }
                var nextOffset = 0L
                var idleRounds = 0
                while (isActive) {
                    val raw = withContext(Dispatchers.IO) {
                        NativeCore.terminalPollOutput(baseUrl, trustToken, sid, nextOffset)
                    }
                    val page = runCatching {
                        NativeCore.json.decodeFromString(TerminalOutputPage.serializer(), raw)
                    }.getOrNull()

                    if (page != null && page.ok) {
                        val chunkBytes = when {
                            page.data.isNotEmpty() -> page.data.toByteArray(Charsets.UTF_8)
                            page.data_b64.isNotEmpty() -> runCatching {
                                Base64.decode(page.data_b64, Base64.DEFAULT)
                            }.getOrElse { ByteArray(0) }
                            else -> ByteArray(0)
                        }
                        val offsetMoved = page.next_offset > nextOffset
                        if (chunkBytes.isNotEmpty() || page.truncated || offsetMoved || page.alive != sessionAliveFlag.get()) {
                            idleRounds = 0
                            if (page.truncated) {
                                synchronized(modelLock) {
                                    model.reset()
                                    utf8Decoder.reset()
                                }
                            }
                            if (chunkBytes.isNotEmpty()) {
                                enqueueRawBytes(chunkBytes, isFirstChunk = (nextOffset == 0L || page.truncated))
                            }
                            nextOffset = maxOf(page.next_offset, nextOffset)
                            if (!page.alive) {
                                drainAndPublish()
                                publishLifecycleState(alive = false, exitCode = page.exit_code)
                                break
                            }
                        } else {
                            idleRounds = (idleRounds + 1).coerceAtMost(8)
                        }
                    } else {
                        idleRounds = (idleRounds + 1).coerceAtMost(8)
                    }
                    val sleepMs = if (idleRounds < 3) 120L else 280L
                    withTimeoutOrNull(sleepMs) { wakePoll.receive() }
                }
            }
        } catch (ce: CancellationException) {
            throw ce
        } finally {
            renderJob.cancel()
            activeWsRef.getAndSet(null)?.takeIf { it.sessionId == sid }?.closeAsync()
        }
    }

    val activeState = activeSessionId?.let { sessionStates[it] } ?: SessionRenderState()

    val isNearBottom by remember {
        derivedStateOf {
            val info = listState.layoutInfo
            val total = info.totalItemsCount
            if (total <= 1) {
                true
            } else {
                val lastVisible = info.visibleItemsInfo.lastOrNull()?.index ?: 0
                lastVisible >= total - 2
            }
        }
    }

    LaunchedEffect(listState.isScrollInProgress, isNearBottom) {
        if (listState.isScrollInProgress) {
            stickToBottom = isNearBottom
        } else if (isNearBottom) {
            stickToBottom = true
        }
    }

    LaunchedEffect(activeState.version, activeSessionId, stickToBottom) {
        if (stickToBottom && (activeState.lines.isNotEmpty() || !activeState.alive)) {
            val targetIdx = if (activeState.alive) activeState.lines.size else activeState.lines.size + 1
            listState.scrollToItem(targetIdx)
        }
    }

    // Focus keyboard input bridge as soon as an active session attaches
    LaunchedEffect(activeSessionId) {
        if (activeSessionId != null) {
            runCatching { inputFocusRequester.requestFocus() }
        }
    }

    Surface(
        color = TermBg,
        contentColor = TermFg,
        modifier = Modifier.fillMaxSize()
    ) {
        Column(
            modifier = Modifier
                .fillMaxSize()
                .statusBarsPadding()
                .navigationBarsPadding()
                .windowInsetsPadding(WindowInsets.displayCutout.only(WindowInsetsSides.Horizontal))
                .imePadding()
        ) {
            // Single-row minimal top bar: Back | Session tabs | + shell menu
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .height(44.dp)
                    .background(TermBarBg)
                    .padding(horizontal = 4.dp),
                verticalAlignment = Alignment.CenterVertically
            ) {
                IconButton(
                    onClick = onBack,
                    modifier = Modifier.size(36.dp)
                ) {
                    Icon(
                        imageVector = Icons.AutoMirrored.Outlined.ArrowBack,
                        contentDescription = words("返回", "Back"),
                        tint = TermFg,
                        modifier = Modifier.size(20.dp)
                    )
                }

                Row(
                    modifier = Modifier
                        .weight(1f)
                        .horizontalScroll(rememberScrollState())
                        .padding(horizontal = 2.dp),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(4.dp)
                ) {
                    sessions.forEachIndexed { idx, sess ->
                        val selected = sess.id == activeSessionId
                        val tabLabel = shortTabLabel(sess, idx)
                        Surface(
                            color = if (selected) TermTabActive else Color.Transparent,
                            shape = Corner.small,
                            border = if (selected) BorderStroke(0.5.dp, TermBorder) else null,
                            modifier = Modifier
                                .height(30.dp)
                                .clickable {
                                    activeSessionId = sess.id
                                    stickToBottom = true
                                }
                        ) {
                            Row(
                                modifier = Modifier.padding(
                                    start = 9.dp,
                                    end = if (selected) 4.dp else 9.dp
                                ),
                                verticalAlignment = Alignment.CenterVertically,
                                horizontalArrangement = Arrangement.spacedBy(6.dp)
                            ) {
                                Box(
                                    modifier = Modifier
                                        .size(6.dp)
                                        .clip(CircleShape)
                                        .background(if (sess.alive) TermGreen else TermMuted)
                                )
                                Text(
                                    text = tabLabel,
                                    color = if (selected) TermFg else TermMuted,
                                    fontSize = 12.sp,
                                    fontFamily = FontFamily.Monospace,
                                    fontWeight = if (selected) FontWeight.Medium else FontWeight.Normal,
                                    maxLines = 1
                                )
                                if (selected) {
                                    IconButton(
                                        onClick = {
                                            if (sess.alive) {
                                                pendingDeleteSession = sess
                                            } else {
                                                scope.launch {
                                                    withContext(Dispatchers.IO) {
                                                        NativeCore.terminalDeleteSession(baseUrl, trustToken, sess.id)
                                                    }
                                                    sessionStates = sessionStates - sess.id
                                                    refreshSessionList(autoCreateIfEmpty = false)
                                                }
                                            }
                                        },
                                        modifier = Modifier.size(20.dp)
                                    ) {
                                        Icon(
                                            imageVector = Icons.Outlined.Close,
                                            contentDescription = words("关闭", "Close"),
                                            tint = TermMuted,
                                            modifier = Modifier.size(13.dp)
                                        )
                                    }
                                }
                            }
                        }
                    }
                }

                Box {
                    IconButton(
                        onClick = { if (!creatingSession) showShellMenu = true },
                        enabled = !creatingSession,
                        modifier = Modifier.size(36.dp)
                    ) {
                        if (creatingSession) {
                            CircularProgressIndicator(
                                modifier = Modifier.size(15.dp),
                                strokeWidth = 1.6.dp,
                                color = TermMuted
                            )
                        } else {
                            Icon(
                                imageVector = Icons.Outlined.Add,
                                contentDescription = words("新建终端", "New terminal"),
                                tint = TermFg,
                                modifier = Modifier.size(20.dp)
                            )
                        }
                    }
                    DropdownMenu(
                        expanded = showShellMenu,
                        onDismissRequest = { showShellMenu = false },
                        containerColor = TermBarBg
                    ) {
                        resolvedShellChoices().forEach { (shellKey, shellLabel) ->
                            DropdownMenuItem(
                                text = {
                                    Text(
                                        text = shellLabel,
                                        color = TermFg,
                                        fontFamily = FontFamily.Monospace,
                                        fontSize = 13.sp
                                    )
                                },
                                leadingIcon = {
                                    Icon(
                                        imageVector = Icons.Outlined.Terminal,
                                        contentDescription = null,
                                        tint = TermMuted,
                                        modifier = Modifier.size(16.dp)
                                    )
                                },
                                onClick = {
                                    showShellMenu = false
                                    scope.launch {
                                        createAndAttachSession(shell = shellKey, title = shellLabel)
                                    }
                                }
                            )
                        }
                    }
                }
            }

            HorizontalDivider(color = TermBorder, thickness = 0.5.dp)

            // Pure #0b0d10 terminal canvas + invisible direct-typing IME bridge
            Box(
                modifier = Modifier
                    .weight(1f)
                    .fillMaxWidth()
                    .background(TermBg)
                    .onSizeChanged { canvasSizePx = it }
                    .clickable(
                        interactionSource = canvasTapInteraction,
                        indication = null
                    ) {
                        focusTerminalKeyboard(showIme = true)
                    }
            ) {
                // Direct-typing IME & hardware keyboard bridge straight into PTY
                BasicTextField(
                    value = imeField,
                    onValueChange = { next ->
                        val added = when {
                            next.text.startsWith(" ") -> next.text.substring(1)
                            next.text.endsWith(" ") && next.text.length > 1 -> next.text.dropLast(1)
                            else -> next.text
                        }

                        // Sticky Ctrl intercepts single ASCII char immediately even during IME pre-edit
                        if (stickyCtrl && added.length == 1 && added[0].code in 0x20..0x7E) {
                            sendWithStickyCtrl(added)
                            imeField = TextFieldValue(" ", TextRange(1))
                            return@BasicTextField
                        }

                        // Empty string means user pressed Backspace on the soft keyboard
                        if (next.text.isEmpty()) {
                            sendRawData("\u007F")
                            imeField = TextFieldValue(" ", TextRange(1))
                            return@BasicTextField
                        }

                        // Enter embedded in text flushes immediately
                        if (added.contains('\n') || added.contains('\r')) {
                            val normalized = added.replace("\r\n", "\r").replace('\n', '\r')
                            sendWithStickyCtrl(normalized)
                            imeField = TextFieldValue(" ", TextRange(1))
                            return@BasicTextField
                        }

                        // Preserve CJK / Pinyin IME pre-edit composition until committed
                        if (next.composition != null) {
                            imeField = next
                            return@BasicTextField
                        }

                        if (added.isNotEmpty()) {
                            sendWithStickyCtrl(added)
                        }
                        imeField = TextFieldValue(" ", TextRange(1))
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
                            val pending = imeField.text.removePrefix(" ")
                            imeField = TextFieldValue(" ", TextRange(1))
                            if (pending.isNotEmpty()) {
                                sendRawData(pending.replace("\r\n", "\r").replace('\n', '\r') + "\r")
                            } else {
                                sendRawData("\r")
                            }
                        }
                    ),
                    modifier = Modifier
                        .size(1.dp)
                        .alpha(0f)
                        .focusRequester(inputFocusRequester)
                        .onPreviewKeyEvent { ev ->
                            if (ev.type != KeyEventType.KeyDown) return@onPreviewKeyEvent false
                            if (ev.isCtrlPressed || stickyCtrl) {
                                val ctrlByte = hardwareCtrlKeyToByte(ev.key)
                                if (ctrlByte != null) {
                                    stickyCtrl = false
                                    sendRawData(ctrlByte)
                                    return@onPreviewKeyEvent true
                                }
                                if (ev.isCtrlPressed) {
                                    when (ev.key) {
                                        Key.DirectionUp -> {
                                            sendRawData("\u001B[1;5A")
                                            return@onPreviewKeyEvent true
                                        }
                                        Key.DirectionDown -> {
                                            sendRawData("\u001B[1;5B")
                                            return@onPreviewKeyEvent true
                                        }
                                        Key.DirectionRight -> {
                                            sendRawData("\u001B[1;5C")
                                            return@onPreviewKeyEvent true
                                        }
                                        Key.DirectionLeft -> {
                                            sendRawData("\u001B[1;5D")
                                            return@onPreviewKeyEvent true
                                        }
                                        Key.Backspace -> {
                                            sendRawData("\u0017")
                                            return@onPreviewKeyEvent true
                                        }
                                        else -> Unit
                                    }
                                }
                            }
                            if (ev.isAltPressed && !ev.isCtrlPressed) {
                                when (ev.key) {
                                    Key.DirectionUp -> {
                                        sendRawData("\u001B[1;3A")
                                        return@onPreviewKeyEvent true
                                    }
                                    Key.DirectionDown -> {
                                        sendRawData("\u001B[1;3B")
                                        return@onPreviewKeyEvent true
                                    }
                                    Key.DirectionRight -> {
                                        sendRawData("\u001B[1;3C")
                                        return@onPreviewKeyEvent true
                                    }
                                    Key.DirectionLeft -> {
                                        sendRawData("\u001B[1;3D")
                                        return@onPreviewKeyEvent true
                                    }
                                    Key.Backspace -> {
                                        sendRawData("\u001B\u007F")
                                        return@onPreviewKeyEvent true
                                    }
                                    else -> {
                                        val uc = ev.nativeKeyEvent.unicodeChar
                                        if (uc in 0x20..0x7E) {
                                            sendRawData("\u001B${uc.toChar()}")
                                            return@onPreviewKeyEvent true
                                        }
                                    }
                                }
                            }
                            when (ev.key) {
                                Key.Escape -> {
                                    sendRawData("\u001B")
                                    true
                                }
                                Key.Tab -> {
                                    sendRawData(if (ev.isShiftPressed) "\u001B[Z" else "\t")
                                    true
                                }
                                Key.Enter, Key.NumPadEnter -> {
                                    val pending = imeField.text.removePrefix(" ")
                                    imeField = TextFieldValue(" ", TextRange(1))
                                    sendRawData(if (pending.isNotEmpty()) "$pending\r" else "\r")
                                    true
                                }
                                Key.Backspace -> {
                                    if (imeField.composition == null && imeField.text.length <= 1) {
                                        sendRawData("\u007F")
                                        true
                                    } else {
                                        false
                                    }
                                }
                                Key.Delete -> {
                                    sendRawData("\u001B[3~")
                                    true
                                }
                                Key.Insert -> {
                                    sendRawData("\u001B[2~")
                                    true
                                }
                                Key.DirectionUp -> {
                                    sendRawData("\u001B[A")
                                    true
                                }
                                Key.DirectionDown -> {
                                    sendRawData("\u001B[B")
                                    true
                                }
                                Key.DirectionRight -> {
                                    sendRawData("\u001B[C")
                                    true
                                }
                                Key.DirectionLeft -> {
                                    sendRawData("\u001B[D")
                                    true
                                }
                                Key.MoveHome -> {
                                    sendRawData("\u001B[H")
                                    true
                                }
                                Key.MoveEnd -> {
                                    sendRawData("\u001B[F")
                                    true
                                }
                                Key.PageUp -> {
                                    sendRawData("\u001B[5~")
                                    true
                                }
                                Key.PageDown -> {
                                    sendRawData("\u001B[6~")
                                    true
                                }
                                Key.F1 -> {
                                    sendRawData("\u001BOP")
                                    true
                                }
                                Key.F2 -> {
                                    sendRawData("\u001BOQ")
                                    true
                                }
                                Key.F3 -> {
                                    sendRawData("\u001BOR")
                                    true
                                }
                                Key.F4 -> {
                                    sendRawData("\u001BOS")
                                    true
                                }
                                Key.F5 -> {
                                    sendRawData("\u001B[15~")
                                    true
                                }
                                Key.F6 -> {
                                    sendRawData("\u001B[17~")
                                    true
                                }
                                Key.F7 -> {
                                    sendRawData("\u001B[18~")
                                    true
                                }
                                Key.F8 -> {
                                    sendRawData("\u001B[19~")
                                    true
                                }
                                Key.F9 -> {
                                    sendRawData("\u001B[20~")
                                    true
                                }
                                Key.F10 -> {
                                    sendRawData("\u001B[21~")
                                    true
                                }
                                Key.F11 -> {
                                    sendRawData("\u001B[23~")
                                    true
                                }
                                Key.F12 -> {
                                    sendRawData("\u001B[24~")
                                    true
                                }
                                else -> false
                            }
                        }
                )

                when {
                    loadingSessions && sessions.isEmpty() -> {
                        CircularProgressIndicator(
                            color = TermMuted,
                            strokeWidth = 1.8.dp,
                            modifier = Modifier
                                .size(22.dp)
                                .align(Alignment.Center)
                        )
                    }

                    activeSessionId == null -> {
                        Column(
                            modifier = Modifier.align(Alignment.Center),
                            horizontalAlignment = Alignment.CenterHorizontally,
                            verticalArrangement = Arrangement.spacedBy(10.dp)
                        ) {
                            Text(
                                text = loadError ?: words("无活跃终端会话", "No open terminal"),
                                color = TermMuted,
                                fontFamily = FontFamily.Monospace,
                                fontSize = 13.sp
                            )
                            TextButton(
                                onClick = {
                                    scope.launch {
                                        if (loadError != null) {
                                            refreshSessionList(autoCreateIfEmpty = true)
                                        } else {
                                            createAndAttachSession()
                                        }
                                    }
                                }
                            ) {
                                Text(
                                    text = if (loadError != null) words("重试", "Try again") else words("新建终端", "New terminal"),
                                    color = TermAccent,
                                    fontFamily = FontFamily.Monospace,
                                    fontSize = 13.sp
                                )
                            }
                        }
                    }

                    else -> {
                        CompositionLocalProvider(androidx.compose.ui.platform.LocalLayoutDirection provides androidx.compose.ui.unit.LayoutDirection.Ltr) {
                        LazyColumn(
                            state = listState,
                            contentPadding = PaddingValues(horizontal = 8.dp, vertical = 6.dp),
                            modifier = Modifier.fillMaxSize()
                        ) {
                            items(
                                items = activeState.lines,
                                key = { it.id }
                            ) { line ->
                                Text(
                                    text = line.content,
                                    color = TermFg,
                                    fontFamily = FontFamily.Monospace,
                                    fontSize = DEFAULT_FONT_SP.sp,
                                    lineHeight = (DEFAULT_FONT_SP * 1.32f).sp,
                                    style = androidx.compose.ui.text.TextStyle(textDirection = androidx.compose.ui.text.style.TextDirection.Ltr),
                                    modifier = Modifier.fillMaxWidth()
                                )
                            }
                            if (!activeState.alive) {
                                item(key = "exit_notice") {
                                    Text(
                                        text = "[process exited${activeState.exitCode?.let { " ($it)" } ?: ""}]",
                                        color = TermMuted,
                                        fontFamily = FontFamily.Monospace,
                                        fontSize = 12.sp,
                                        modifier = Modifier.padding(top = 6.dp)
                                    )
                                }
                            }
                            item(key = "bottom_anchor") {
                                Spacer(modifier = Modifier.height(6.dp))
                            }
                        }
                        }

                        // Subtle CJK IME composing preview pill (only visible during active pre-edit)
                        val composingPreview = imeField.text.removePrefix(" ")
                        if (composingPreview.isNotEmpty()) {
                            Surface(
                                color = TermTabActive.copy(alpha = 0.94f),
                                shape = Corner.small,
                                border = BorderStroke(0.5.dp, TermBorder),
                                modifier = Modifier
                                    .align(Alignment.BottomStart)
                                    .padding(8.dp)
                            ) {
                                Text(
                                    text = composingPreview,
                                    color = TermFg,
                                    fontFamily = FontFamily.Monospace,
                                    fontSize = 12.sp,
                                    modifier = Modifier.padding(horizontal = 8.dp, vertical = 4.dp)
                                )
                            }
                        }

                        if (!stickToBottom && activeState.lines.isNotEmpty()) {
                            Surface(
                                color = TermTabActive.copy(alpha = 0.92f),
                                shape = CircleShape,
                                border = BorderStroke(0.5.dp, TermBorder),
                                modifier = Modifier
                                    .align(Alignment.BottomEnd)
                                    .padding(10.dp)
                                    .size(32.dp)
                                    .clickable {
                                        stickToBottom = true
                                        val targetIdx = if (activeState.alive) activeState.lines.size else activeState.lines.size + 1
                                        scope.launch { listState.scrollToItem(targetIdx) }
                                    }
                            ) {
                                Box(contentAlignment = Alignment.Center) {
                                    Text(
                                        text = "↓",
                                        color = TermFg,
                                        fontFamily = FontFamily.Monospace,
                                        fontSize = 14.sp
                                    )
                                }
                            }
                        }
                    }
                }
            }

            HorizontalDivider(color = TermBorder, thickness = 0.5.dp)

            // Single-row Coder Keybar docked directly above soft keyboard (always LTR so arrows stay physical).
            CompositionLocalProvider(androidx.compose.ui.platform.LocalLayoutDirection provides androidx.compose.ui.unit.LayoutDirection.Ltr) {
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .background(TermBarBg)
                    .horizontalScroll(rememberScrollState())
                    .padding(horizontal = 6.dp, vertical = 5.dp),
                horizontalArrangement = Arrangement.spacedBy(5.dp),
                verticalAlignment = Alignment.CenterVertically
            ) {
                TerminalKeyButton("Esc") { sendRawData("\u001B") }
                TerminalKeyButton("Tab") { sendRawData("\t") }
                TerminalKeyButton("Ctrl", active = stickyCtrl) { stickyCtrl = !stickyCtrl }
                TerminalKeyButton("^C", tint = TermRed) {
                    stickyCtrl = false
                    sendRawData("\u0003")
                }
                TerminalKeyButton("←") { sendRawData("\u001B[D") }
                TerminalKeyButton("↑") { sendRawData("\u001B[A") }
                TerminalKeyButton("↓") { sendRawData("\u001B[B") }
                TerminalKeyButton("→") { sendRawData("\u001B[C") }
                TerminalKeyButton("/") { sendWithStickyCtrl("/") }
                TerminalKeyButton("|") { sendWithStickyCtrl("|") }
                TerminalKeyButton("~") { sendWithStickyCtrl("~") }
                TerminalKeyButton(words("粘贴", "Paste")) {
                    val cm = context.getSystemService(Context.CLIPBOARD_SERVICE) as? ClipboardManager
                    val clip = cm?.primaryClip
                    val txt = if (clip != null && clip.itemCount > 0) {
                        clip.getItemAt(0)?.coerceToText(context)?.toString().orEmpty()
                    } else {
                        ""
                    }
                    if (txt.isNotEmpty()) {
                        sendRawData(txt.replace("\r\n", "\r").replace('\n', '\r'))
                    }
                }
            }
            }
        }
    }

    pendingDeleteSession?.let { sess ->
        AlertDialog(
            onDismissRequest = { pendingDeleteSession = null },
            containerColor = TermBarBg,
            titleContentColor = TermFg,
            textContentColor = TermMuted,
            title = { Text(words("终止终端会话？", "End this terminal?")) },
            text = {
                Column(Modifier.verticalScroll(rememberScrollState())) {
                    Text(words("将结束电脑上的「${sess.title.ifBlank { sess.shell }}」进程。按返回可保留后台运行。", "This ends “${sess.title.ifBlank { sess.shell }}” on the computer. Go back to keep it running."))
                }
            },
            confirmButton = {
                TextButton(
                    onClick = {
                        pendingDeleteSession = null
                        scope.launch {
                            withContext(Dispatchers.IO) {
                                NativeCore.terminalDeleteSession(baseUrl, trustToken, sess.id)
                            }
                            sessionStates = sessionStates - sess.id
                            refreshSessionList(autoCreateIfEmpty = false)
                        }
                    }
                ) {
                    Text(words("终止", "End"), color = TermRed)
                }
            },
            dismissButton = {
                TextButton(onClick = { pendingDeleteSession = null }) {
                    Text(words("取消", "Cancel"), color = TermMuted)
                }
            }
        )
    }
}

@Composable
private fun TerminalKeyButton(
    label: String,
    active: Boolean = false,
    tint: Color? = null,
    onClick: () -> Unit
) {
    val bg = when {
        active -> TermAccent
        else -> TermKeyBg
    }
    val fg = when {
        active -> Color.White
        tint != null -> tint
        else -> TermFg
    }
    Surface(
        color = bg,
        shape = Corner.small,
        border = BorderStroke(0.5.dp, if (active) TermAccent else TermBorder),
        modifier = Modifier
            .height(32.dp)
            .clickable(onClick = onClick)
    ) {
        Box(
            contentAlignment = Alignment.Center,
            modifier = Modifier.padding(horizontal = 10.dp)
        ) {
            Text(
                text = label,
                color = fg,
                fontFamily = FontFamily.Monospace,
                fontSize = 12.sp,
                fontWeight = FontWeight.Medium,
                maxLines = 1
            )
        }
    }
}

private fun hardwareCtrlKeyToByte(key: Key): String? = when (key) {
    Key.Spacebar -> "\u0000"
    Key.A -> "\u0001"
    Key.B -> "\u0002"
    Key.C -> "\u0003"
    Key.D -> "\u0004"
    Key.E -> "\u0005"
    Key.F -> "\u0006"
    Key.G -> "\u0007"
    Key.H -> "\u0008"
    Key.I -> "\u0009"
    Key.J -> "\u000A"
    Key.K -> "\u000B"
    Key.L -> "\u000C"
    Key.M -> "\u000D"
    Key.N -> "\u000E"
    Key.O -> "\u000F"
    Key.P -> "\u0010"
    Key.Q -> "\u0011"
    Key.R -> "\u0012"
    Key.S -> "\u0013"
    Key.T -> "\u0014"
    Key.U -> "\u0015"
    Key.V -> "\u0016"
    Key.W -> "\u0017"
    Key.X -> "\u0018"
    Key.Y -> "\u0019"
    Key.Z -> "\u001A"
    Key.LeftBracket -> "\u001B"
    Key.Backslash -> "\u001C"
    Key.RightBracket -> "\u001D"
    Key.Six -> "\u001E"
    Key.Minus -> "\u001F"
    else -> null
}

/**
 * Zero-dependency RFC 6455 binary/text WebSocket client over [java.net.Socket]
 * matching FastDesk Sidecar's `/v1/terminal/sessions/{id}/ws` contract.
 */
private class FastDeskTerminalWebSocket(
    val sessionId: String,
    private val baseUrl: String,
    private val trustToken: String,
    private val onBinary: (ByteArray) -> Unit,
    private val onText: (String) -> Unit
) {
    private val closed = AtomicBoolean(false)
    private val connected = AtomicBoolean(false)
    private val writeLock = Any()
    private val random = SecureRandom()

    @Volatile
    private var socket: Socket? = null
    @Volatile
    private var input: BufferedInputStream? = null
    @Volatile
    private var output: OutputStream? = null

    val isOpen: Boolean
        get() = connected.get() && !closed.get()

    fun connect(): Boolean {
        if (closed.get()) return false
        return try {
            val uri = URI(baseUrl.trim())
            val host = uri.host?.takeIf { it.isNotBlank() } ?: "127.0.0.1"
            val useTls = uri.scheme.equals("https", ignoreCase = true) ||
                uri.scheme.equals("wss", ignoreCase = true)
            val port = when {
                uri.port > 0 -> uri.port
                useTls -> 443
                else -> 80
            }
            if (port <= 0) return false

            val rawSocket = Socket()
            socket = rawSocket
            if (closed.get()) {
                runCatching { rawSocket.close() }
                return false
            }
            rawSocket.tcpNoDelay = true
            rawSocket.connect(InetSocketAddress(host, port), WS_CONNECT_TIMEOUT_MS)
            rawSocket.soTimeout = WS_CONNECT_TIMEOUT_MS

            val activeSocket = if (useTls) {
                (SSLSocketFactory.getDefault() as SSLSocketFactory)
                    .createSocket(rawSocket, host, port, true)
            } else {
                rawSocket
            }

            socket = activeSocket
            val inStream = BufferedInputStream(activeSocket.getInputStream(), 16 * 1024)
            val outStream = activeSocket.getOutputStream()
            input = inStream
            output = outStream

            val basePath = uri.rawPath?.trimEnd('/').orEmpty()
            val encodedSid = URLEncoder.encode(sessionId, "UTF-8").replace("+", "%20")
            val trimmedToken = trustToken.trim().replace("\r", "").replace("\n", "")
            val wsPath = if (trimmedToken.isNotEmpty()) {
                val encodedTok = URLEncoder.encode(trimmedToken, "UTF-8").replace("+", "%20")
                "$basePath/v1/terminal/sessions/$encodedSid/ws?token=$encodedTok"
            } else {
                "$basePath/v1/terminal/sessions/$encodedSid/ws"
            }

            val keyBytes = ByteArray(16)
            random.nextBytes(keyBytes)
            val secKey = Base64.encodeToString(keyBytes, Base64.NO_WRAP)
            val expectedAccept = computeAcceptKey(secKey)

            val reqBuilder = StringBuilder(256)
                .append("GET ").append(wsPath).append(" HTTP/1.1\r\n")
                .append("Host: ").append(host).append(':').append(port).append("\r\n")
                .append("Upgrade: websocket\r\n")
                .append("Connection: Upgrade\r\n")
                .append("Sec-WebSocket-Key: ").append(secKey).append("\r\n")
                .append("Sec-WebSocket-Version: 13\r\n")
            if (trimmedToken.isNotEmpty()) {
                reqBuilder
                    .append("X-FastDesk-Token: ").append(trimmedToken).append("\r\n")
                    .append("Authorization: Bearer ").append(trimmedToken).append("\r\n")
            }
            reqBuilder.append("\r\n")

            val reqBytes = reqBuilder.toString().toByteArray(Charsets.US_ASCII)
            synchronized(writeLock) {
                outStream.write(reqBytes)
                outStream.flush()
            }

            val headerBytes = readHttpResponseHeaders(inStream)
            val headerText = String(headerBytes, Charsets.ISO_8859_1)
            val lines = headerText.split("\r\n")
            val statusLine = lines.firstOrNull().orEmpty()
            if (!statusLine.startsWith("HTTP/1.", ignoreCase = true) || !statusLine.contains(" 101")) {
                close()
                return false
            }

            var acceptHeader: String? = null
            for (i in 1 until lines.size) {
                val line = lines[i]
                val colon = line.indexOf(':')
                if (colon > 0) {
                    val name = line.substring(0, colon).trim()
                    if (name.equals("Sec-WebSocket-Accept", ignoreCase = true)) {
                        acceptHeader = line.substring(colon + 1).trim()
                        break
                    }
                }
            }
            if (acceptHeader != expectedAccept) {
                close()
                return false
            }

            activeSocket.soTimeout = WS_SOCKET_READ_TIMEOUT_MS
            connected.set(true)
            true
        } catch (_: Exception) {
            close()
            false
        }
    }

    fun runReadLoop() {
        val inStream = input ?: return
        var fragOpcode = 0
        var fragBuf: ByteArrayOutputStream? = null

        try {
            while (!closed.get()) {
                val b0 = inStream.read()
                if (b0 == -1) break
                val b1 = inStream.read()
                if (b1 == -1) break

                val fin = (b0 and 0x80) != 0
                val opcode = b0 and 0x0F
                val masked = (b1 and 0x80) != 0
                val len7 = b1 and 0x7F

                val payloadLen: Long = when {
                    len7 < 126 -> len7.toLong()
                    len7 == 126 -> {
                        val h = readUnsignedByte(inStream)
                        val l = readUnsignedByte(inStream)
                        ((h shl 8) or l).toLong()
                    }
                    else -> {
                        var acc = 0L
                        for (i in 0 until 8) {
                            acc = (acc shl 8) or readUnsignedByte(inStream).toLong()
                        }
                        acc
                    }
                }
                if (payloadLen < 0L || payloadLen > 4L * 1024L * 1024L) {
                    break
                }

                val maskKey = if (masked) {
                    ByteArray(4).also { readFully(inStream, it) }
                } else {
                    null
                }

                val payload = ByteArray(payloadLen.toInt())
                if (payload.isNotEmpty()) {
                    readFully(inStream, payload)
                    if (maskKey != null) {
                        for (i in payload.indices) {
                            payload[i] = (payload[i].toInt() xor maskKey[i and 3].toInt()).toByte()
                        }
                    }
                }

                when (opcode) {
                    0x8 -> { // Close
                        sendFrame(0x8, ByteArray(0))
                        break
                    }
                    0x9 -> { // Ping -> reply with Pong echoing payload
                        sendFrame(0xA, payload)
                    }
                    0xA -> { // Pong
                        // Keepalive acknowledged
                    }
                    0x1, 0x2 -> { // Text or Binary
                        if (fin && fragBuf == null) {
                            dispatchDataFrame(opcode, payload)
                        } else {
                            fragOpcode = opcode
                            val acc = ByteArrayOutputStream(payload.size.coerceAtLeast(256))
                            acc.write(payload)
                            fragBuf = acc
                            if (fin) {
                                dispatchDataFrame(fragOpcode, acc.toByteArray())
                                fragBuf = null
                                fragOpcode = 0
                            }
                        }
                    }
                    0x0 -> { // Continuation
                        val acc = fragBuf
                        if (acc != null) {
                            acc.write(payload)
                            if (acc.size() > 4 * 1024 * 1024) break
                            if (fin) {
                                dispatchDataFrame(fragOpcode, acc.toByteArray())
                                fragBuf = null
                                fragOpcode = 0
                            }
                        }
                    }
                }
            }
        } catch (_: IOException) {
            // Connection closed or timed out; caller handles cleanup/reconnect
        } finally {
            close()
        }
    }

    private fun dispatchDataFrame(opcode: Int, payload: ByteArray) {
        if (opcode == 0x2) {
            onBinary(payload)
        } else if (opcode == 0x1) {
            onText(String(payload, Charsets.UTF_8))
        }
    }

    fun sendBinary(payload: ByteArray): Boolean = sendFrame(0x2, payload)

    fun sendText(text: String): Boolean = sendFrame(0x1, text.toByteArray(Charsets.UTF_8))

    fun sendResize(cols: Int, rows: Int): Boolean =
        sendText("""{"type":"resize","cols":$cols,"rows":$rows}""")

    fun sendPing(): Boolean = sendText("""{"type":"ping"}""")

    private fun sendFrame(opcode: Int, payload: ByteArray): Boolean {
        if (!isOpen) return false
        val outStream = output ?: return false
        return try {
            val len = payload.size
            val headerLen = when {
                len < 126 -> 2
                len <= 0xFFFF -> 4
                else -> 10
            }
            val frame = ByteArray(headerLen + 4 + len)
            frame[0] = (0x80 or (opcode and 0x0F)).toByte()
            var pos = 1
            when {
                len < 126 -> {
                    frame[pos++] = (0x80 or len).toByte()
                }
                len <= 0xFFFF -> {
                    frame[pos++] = (0x80 or 126).toByte()
                    frame[pos++] = ((len ushr 8) and 0xFF).toByte()
                    frame[pos++] = (len and 0xFF).toByte()
                }
                else -> {
                    frame[pos++] = (0x80 or 127).toByte()
                    val lenLong = len.toLong()
                    for (shift in 56 downTo 0 step 8) {
                        frame[pos++] = ((lenLong ushr shift) and 0xFFL).toByte()
                    }
                }
            }

            val mask = ByteArray(4)
            random.nextBytes(mask)
            frame[pos++] = mask[0]
            frame[pos++] = mask[1]
            frame[pos++] = mask[2]
            frame[pos++] = mask[3]

            for (i in 0 until len) {
                frame[pos + i] = (payload[i].toInt() xor mask[i and 3].toInt()).toByte()
            }

            synchronized(writeLock) {
                if (closed.get()) return false
                outStream.write(frame)
                outStream.flush()
            }
            true
        } catch (_: IOException) {
            close()
            false
        }
    }

    fun close() {
        if (!closed.compareAndSet(false, true)) return
        connected.set(false)
        runCatching { socket?.close() }
        socket = null
        input = null
        output = null
    }

    fun closeAsync() {
        if (!closed.compareAndSet(false, true)) return
        connected.set(false)
        val sock = socket
        socket = null
        input = null
        output = null
        if (sock != null) {
            Thread({ runCatching { sock.close() } }, "fastdesk-ws-close").apply {
                isDaemon = true
                start()
            }
        }
    }

    private fun computeAcceptKey(secKey: String): String {
        val sha1 = MessageDigest.getInstance("SHA-1")
        val digest = sha1.digest((secKey + WS_GUID).toByteArray(Charsets.US_ASCII))
        return Base64.encodeToString(digest, Base64.NO_WRAP)
    }

    private fun readHttpResponseHeaders(inStream: InputStream): ByteArray {
        val out = ByteArrayOutputStream(512)
        var state = 0
        while (out.size() < 16 * 1024) {
            val b = inStream.read()
            if (b == -1) throw EOFException("EOF during WebSocket handshake")
            out.write(b)
            state = when {
                state == 0 && b == '\r'.code -> 1
                state == 1 && b == '\n'.code -> 2
                state == 2 && b == '\r'.code -> 3
                state == 3 && b == '\n'.code -> return out.toByteArray()
                b == '\r'.code -> 1
                else -> 0
            }
        }
        throw IOException("WebSocket handshake header too large")
    }

    private fun readUnsignedByte(inStream: InputStream): Int {
        val b = inStream.read()
        if (b == -1) throw EOFException("EOF in WebSocket frame")
        return b and 0xFF
    }

    private fun readFully(inStream: InputStream, dest: ByteArray) {
        var offset = 0
        while (offset < dest.size) {
            val n = inStream.read(dest, offset, dest.size - offset)
            if (n < 0) throw EOFException("Unexpected EOF in WebSocket payload")
            offset += n
        }
    }
}

/**
 * Stateful UTF-8 stream decoder that preserves incomplete trailing multi-byte sequences
 * split across arbitrary 4 KiB PTY / WebSocket binary frame boundaries.
 */
private class Utf8StreamDecoder {
    private val decoder = Charsets.UTF_8.newDecoder()
        .onMalformedInput(CodingErrorAction.REPLACE)
        .onUnmappableCharacter(CodingErrorAction.REPLACE)
    private var leftover = ByteArray(0)

    fun reset() {
        decoder.reset()
        leftover = ByteArray(0)
    }

    fun decode(bytes: ByteArray): String {
        if (bytes.isEmpty()) return ""
        val combined = if (leftover.isEmpty()) {
            bytes
        } else {
            ByteArray(leftover.size + bytes.size).also {
                System.arraycopy(leftover, 0, it, 0, leftover.size)
                System.arraycopy(bytes, 0, it, leftover.size, bytes.size)
            }
        }
        val inBuf = ByteBuffer.wrap(combined)
        val outBuf = CharBuffer.allocate(combined.size + 4)
        decoder.decode(inBuf, outBuf, false)
        outBuf.flip()

        leftover = if (inBuf.hasRemaining() && inBuf.remaining() <= 4) {
            ByteArray(inBuf.remaining()).also { inBuf.get(it) }
        } else {
            ByteArray(0)
        }
        return outBuf.toString()
    }
}

private fun trimSnapshotTailUtf8(bytes: ByteArray, maxBytes: Int): ByteArray {
    if (bytes.size <= maxBytes) return bytes
    var start = bytes.size - maxBytes
    // Advance past UTF-8 continuation bytes (10xxxxxx)
    while (start < bytes.size && (bytes[start].toInt() and 0xC0) == 0x80) {
        start++
    }
    // Snap forward to the next newline within the first 2 KiB for a clean line start
    val searchLimit = (start + 2048).coerceAtMost(bytes.size)
    for (i in start until searchLimit) {
        if (bytes[i] == '\n'.code.toByte()) {
            start = i + 1
            break
        }
    }
    return if (start < bytes.size) bytes.copyOfRange(start, bytes.size) else ByteArray(0)
}

private val DefaultSpanStyle = SpanStyle()

private val Ansi16Palette = arrayOf(
    Color(0xFF525B66), // 0 black (brightened for #0b0d10 legibility)
    Color(0xFFFF7B72), // 1 red
    Color(0xFF3FB950), // 2 green
    Color(0xFFD29922), // 3 yellow
    Color(0xFF58A6FF), // 4 blue
    Color(0xFFBC8CFF), // 5 magenta
    Color(0xFF39C5CF), // 6 cyan
    Color(0xFFB1BAC4), // 7 white
    Color(0xFF6E7681), // 8 bright black
    Color(0xFFFFA198), // 9 bright red
    Color(0xFF56D364), // 10 bright green
    Color(0xFFE3B341), // 11 bright yellow
    Color(0xFF79C0FF), // 12 bright blue
    Color(0xFFD2A8FF), // 13 bright magenta
    Color(0xFF56D4DD), // 14 bright cyan
    Color(0xFFF0F6FC)  // 15 bright white
)

private fun ansi256Color(code: Int): Color {
    val c = code.coerceIn(0, 255)
    if (c < 16) return Ansi16Palette[c]
    if (c >= 232) {
        val gray = 8 + (c - 232) * 10
        return Color(gray, gray, gray)
    }
    val idx = c - 16
    val r = idx / 36
    val g = (idx % 36) / 6
    val b = idx % 6
    fun chan(v: Int) = if (v == 0) 0 else 55 + v * 40
    return Color(chan(r), chan(g), chan(b))
}

/**
 * Incremental, bounded ANSI/SGR terminal buffer (~400 lines / ~38 KB).
 * Committed lines are frozen into immutable [TerminalRenderLine] instances once
 * so Compose LazyColumn skips unchanged history at 60-120fps under heavy output.
 */
private class AnsiTerminalModel {
    private val committedLines = ArrayDeque<TerminalRenderLine>(MAX_TERMINAL_LINES + 4)
    private var committedChars = 0
    private var nextLineId = 1L

    private var curChars = CharArray(128)
    private var curStyles = arrayOfNulls<SpanStyle>(128)
    private var curLen = 0
    private var cursorCol = 0
    private var curLineId = nextLineId++
    private var curLineDirty = true
    private var cachedCurLine = TerminalRenderLine(curLineId, AnnotatedString(""), 0)

    private var fg: Color? = null
    private var bg: Color? = null
    private var bold = false
    private var dim = false
    private var italic = false
    private var underline = false
    private var reverse = false
    private var cachedStyle: SpanStyle = DefaultSpanStyle

    private var pendingEscape = ""

    fun reset() {
        committedLines.clear()
        committedChars = 0
        curLen = 0
        cursorCol = 0
        curLineId = nextLineId++
        curLineDirty = true
        cachedCurLine = TerminalRenderLine(curLineId, AnnotatedString(""), 0)
        resetAttributes()
        pendingEscape = ""
    }

    private fun resetAttributes() {
        fg = null
        bg = null
        bold = false
        dim = false
        italic = false
        underline = false
        reverse = false
        cachedStyle = DefaultSpanStyle
    }

    private fun rebuildCachedStyle() {
        val effFg = if (reverse) (bg ?: TermBg) else fg
        val effBg = if (reverse) (fg ?: TermFg) else bg
        cachedStyle = if (effFg == null && effBg == null && !bold && !italic && !underline && !dim) {
            DefaultSpanStyle
        } else {
            val resolvedFg = when {
                effFg != null -> if (dim) effFg.copy(alpha = 0.65f) else effFg
                dim -> TermFg.copy(alpha = 0.62f)
                else -> Color.Unspecified
            }
            SpanStyle(
                color = resolvedFg,
                background = effBg ?: Color.Unspecified,
                fontWeight = if (bold) FontWeight.Bold else null,
                fontStyle = if (italic) FontStyle.Italic else null,
                textDecoration = if (underline) TextDecoration.Underline else null
            )
        }
    }

    private fun ensureCurCapacity(minCap: Int) {
        if (minCap <= curChars.size) return
        val newCap = maxOf(minCap, curChars.size * 2).coerceAtMost(MAX_LINE_COLS)
        curChars = curChars.copyOf(newCap)
        curStyles = curStyles.copyOf(newCap)
    }

    private fun putChar(ch: Char) {
        if (cursorCol >= MAX_LINE_COLS) return
        ensureCurCapacity(cursorCol + 1)
        while (curLen < cursorCol) {
            curChars[curLen] = ' '
            curStyles[curLen] = DefaultSpanStyle
            curLen++
        }
        curChars[cursorCol] = ch
        curStyles[cursorCol] = cachedStyle
        cursorCol++
        if (cursorCol > curLen) {
            curLen = cursorCol
        }
        curLineDirty = true
    }

    private fun buildCurrentAnnotatedString(): AnnotatedString {
        if (curLen == 0) return AnnotatedString("")
        var allDefault = true
        for (i in 0 until curLen) {
            val st = curStyles[i]
            if (st != null && st != DefaultSpanStyle) {
                allDefault = false
                break
            }
        }
        if (allDefault) {
            return AnnotatedString(String(curChars, 0, curLen))
        }
        return buildAnnotatedString {
            var runStart = 0
            var runStyle = curStyles[0] ?: DefaultSpanStyle
            for (i in 1..curLen) {
                val st = if (i < curLen) (curStyles[i] ?: DefaultSpanStyle) else null
                if (i == curLen || st != runStyle) {
                    val seg = String(curChars, runStart, i - runStart)
                    if (runStyle == DefaultSpanStyle) {
                        append(seg)
                    } else {
                        pushStyle(runStyle)
                        append(seg)
                        pop()
                    }
                    if (i < curLen) {
                        runStart = i
                        runStyle = st ?: DefaultSpanStyle
                    }
                }
            }
        }
    }

    private fun commitLine() {
        val rendered = buildCurrentAnnotatedString()
        val line = TerminalRenderLine(curLineId, rendered, curLen)
        committedLines.addLast(line)
        committedChars += curLen + 1
        while (
            committedLines.size >= MAX_TERMINAL_LINES ||
            (committedChars > MAX_TERMINAL_CHARS && committedLines.size > 1)
        ) {
            val dropped = committedLines.removeFirst()
            committedChars -= (dropped.charCount + 1)
        }
        curLen = 0
        cursorCol = 0
        curLineId = nextLineId++
        curLineDirty = true
    }

    fun snapshotLines(): List<TerminalRenderLine> {
        if (curLineDirty) {
            cachedCurLine = TerminalRenderLine(curLineId, buildCurrentAnnotatedString(), curLen)
            curLineDirty = false
        }
        val out = ArrayList<TerminalRenderLine>(committedLines.size + 1)
        out.addAll(committedLines)
        out.add(cachedCurLine)
        return out
    }

    fun toCombinedAnnotatedString(): AnnotatedString {
        val lines = snapshotLines()
        return buildAnnotatedString {
            lines.forEachIndexed { idx, line ->
                append(line.content)
                if (idx < lines.lastIndex) {
                    append('\n')
                }
            }
        }
    }

    fun append(chunk: String) {
        if (chunk.isEmpty()) return
        val input = if (pendingEscape.isEmpty()) chunk else (pendingEscape + chunk)
        pendingEscape = ""

        var i = 0
        val len = input.length
        while (i < len) {
            val c = input[i]
            when {
                c == '\u001B' -> {
                    if (i + 1 >= len) {
                        pendingEscape = "\u001B"
                        break
                    }
                    when (input[i + 1]) {
                        '[' -> {
                            var j = i + 2
                            var found = false
                            while (j < len && j - i <= 96) {
                                if (input[j].code in 0x40..0x7E) {
                                    found = true
                                    break
                                }
                                j++
                            }
                            if (!found) {
                                if (len - i <= 96) {
                                    pendingEscape = input.substring(i)
                                    break
                                }
                                i = j
                                continue
                            }
                            val finalCh = input[j]
                            val paramStr = input.substring(i + 2, j)
                            handleCsi(paramStr, finalCh)
                            i = j + 1
                        }
                        ']' -> {
                            var j = i + 2
                            var terminated = false
                            var nextIdx = j
                            while (j < len && j - i <= 512) {
                                if (input[j] == '\u0007') {
                                    terminated = true
                                    nextIdx = j + 1
                                    break
                                }
                                if (input[j] == '\u001B' && j + 1 < len && input[j + 1] == '\\') {
                                    terminated = true
                                    nextIdx = j + 2
                                    break
                                }
                                j++
                            }
                            if (!terminated) {
                                if (len - i <= 512) {
                                    pendingEscape = input.substring(i)
                                    break
                                }
                                i = j
                            } else {
                                i = nextIdx
                            }
                        }
                        'P', '^', '_' -> {
                            var j = i + 2
                            var terminated = false
                            var nextIdx = j
                            while (j < len && j - i <= 512) {
                                if (input[j] == '\u001B' && j + 1 < len && input[j + 1] == '\\') {
                                    terminated = true
                                    nextIdx = j + 2
                                    break
                                }
                                j++
                            }
                            if (!terminated) {
                                if (len - i <= 512) {
                                    pendingEscape = input.substring(i)
                                    break
                                }
                                i = j
                            } else {
                                i = nextIdx
                            }
                        }
                        '(', ')', '*', '+' -> {
                            if (i + 2 >= len) {
                                pendingEscape = input.substring(i)
                                break
                            }
                            i += 3
                        }
                        else -> {
                            i += 2
                        }
                    }
                }
                c == '\r' -> {
                    if (i + 1 < len && input[i + 1] == '\n') {
                        commitLine()
                        i += 2
                    } else {
                        cursorCol = 0
                        i++
                    }
                }
                c == '\n' -> {
                    commitLine()
                    i++
                }
                c == '\b' -> {
                    if (cursorCol > 0) cursorCol--
                    i++
                }
                c == '\t' -> {
                    val spaces = 4 - (cursorCol % 4)
                    repeat(spaces) { putChar(' ') }
                    i++
                }
                c.code < 0x20 || c.code == 0x7F -> {
                    i++
                }
                else -> {
                    putChar(c)
                    i++
                }
            }
        }
    }

    private fun handleCsi(paramStr: String, finalCh: Char) {
        if (paramStr.isNotEmpty() && paramStr[0] in "<=>?") return
        when (finalCh) {
            'm' -> applySgr(paramStr)
            'J' -> {
                val mode = paramStr.toIntOrNull() ?: 0
                if (mode == 2 || mode == 3) {
                    committedLines.clear()
                    committedChars = 0
                    curLen = 0
                    cursorCol = 0
                    curLineId = nextLineId++
                    curLineDirty = true
                } else if (mode == 0 && cursorCol < curLen) {
                    curLen = cursorCol
                    curLineDirty = true
                }
            }
            'K' -> {
                val mode = paramStr.toIntOrNull() ?: 0
                when (mode) {
                    0 -> if (cursorCol < curLen) {
                        curLen = cursorCol
                        curLineDirty = true
                    }
                    1 -> {
                        val end = cursorCol.coerceAtMost(curLen)
                        for (k in 0 until end) {
                            curChars[k] = ' '
                            curStyles[k] = DefaultSpanStyle
                        }
                        if (end > 0) curLineDirty = true
                    }
                    2 -> {
                        curLen = 0
                        cursorCol = 0
                        curLineDirty = true
                    }
                }
            }
            'G' -> {
                val col = ((paramStr.toIntOrNull() ?: 1) - 1).coerceIn(0, MAX_LINE_COLS - 1)
                cursorCol = col
            }
            'C' -> {
                val n = (paramStr.toIntOrNull() ?: 1).coerceAtLeast(1)
                cursorCol = (cursorCol + n).coerceAtMost(MAX_LINE_COLS - 1)
            }
            'D' -> {
                val n = (paramStr.toIntOrNull() ?: 1).coerceAtLeast(1)
                cursorCol = (cursorCol - n).coerceAtLeast(0)
            }
            'P' -> {
                val n = (paramStr.toIntOrNull() ?: 1).coerceAtLeast(1)
                if (cursorCol < curLen) {
                    val removeCount = n.coerceAtMost(curLen - cursorCol)
                    val remaining = curLen - (cursorCol + removeCount)
                    if (remaining > 0) {
                        System.arraycopy(curChars, cursorCol + removeCount, curChars, cursorCol, remaining)
                        System.arraycopy(curStyles, cursorCol + removeCount, curStyles, cursorCol, remaining)
                    }
                    curLen -= removeCount
                    curLineDirty = true
                }
            }
            'X' -> {
                val n = (paramStr.toIntOrNull() ?: 1).coerceAtLeast(1)
                val end = (cursorCol + n).coerceAtMost(curLen)
                for (k in cursorCol until end) {
                    curChars[k] = ' '
                    curStyles[k] = DefaultSpanStyle
                }
                if (end > cursorCol) curLineDirty = true
            }
            'H', 'f' -> {
                if (paramStr.isEmpty()) {
                    cursorCol = 0
                } else {
                    val parts = paramStr.split(';')
                    val col = if (parts.size >= 2) (parts[1].toIntOrNull() ?: 1) - 1 else 0
                    cursorCol = col.coerceIn(0, MAX_LINE_COLS - 1)
                }
            }
        }
    }

    private fun applySgr(paramsRaw: String) {
        if (paramsRaw.isEmpty()) {
            resetAttributes()
            return
        }
        val nums = paramsRaw.replace(':', ';').split(';').map { it.toIntOrNull() ?: 0 }
        var p = 0
        while (p < nums.size) {
            when (val code = nums[p]) {
                0 -> resetAttributes()
                1 -> bold = true
                2 -> dim = true
                3 -> italic = true
                4 -> underline = true
                7 -> reverse = true
                22 -> {
                    bold = false
                    dim = false
                }
                23 -> italic = false
                24 -> underline = false
                27 -> reverse = false
                in 30..37 -> fg = Ansi16Palette[code - 30 + if (bold) 8 else 0]
                39 -> fg = null
                in 40..47 -> bg = Ansi16Palette[code - 40]
                49 -> bg = null
                in 90..97 -> fg = Ansi16Palette[code - 90 + 8]
                in 100..107 -> bg = Ansi16Palette[code - 100 + 8]
                38 -> {
                    if (p + 2 < nums.size && nums[p + 1] == 5) {
                        fg = ansi256Color(nums[p + 2])
                        p += 2
                    } else if (p + 4 < nums.size && nums[p + 1] == 2) {
                        fg = Color(
                            nums[p + 2].coerceIn(0, 255),
                            nums[p + 3].coerceIn(0, 255),
                            nums[p + 4].coerceIn(0, 255)
                        )
                        p += 4
                    }
                }
                48 -> {
                    if (p + 2 < nums.size && nums[p + 1] == 5) {
                        bg = ansi256Color(nums[p + 2])
                        p += 2
                    } else if (p + 4 < nums.size && nums[p + 1] == 2) {
                        bg = Color(
                            nums[p + 2].coerceIn(0, 255),
                            nums[p + 3].coerceIn(0, 255),
                            nums[p + 4].coerceIn(0, 255)
                        )
                        p += 4
                    }
                }
            }
            p++
        }
        rebuildCachedStyle()
    }
}

internal fun parseAnsiToAnnotatedString(input: String): AnnotatedString {
    val model = AnsiTerminalModel()
    model.append(input)
    return model.toCombinedAnnotatedString()
}
