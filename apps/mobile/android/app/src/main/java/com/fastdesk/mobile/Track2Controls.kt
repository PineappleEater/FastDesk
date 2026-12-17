package com.fastdesk.mobile

import android.os.Build
import android.view.HapticFeedbackConstants
import android.view.MotionEvent
import android.view.View
import android.widget.Magnifier
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectDragGestures
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.outlined.HelpOutline
import androidx.compose.material.icons.automirrored.outlined.Send
import androidx.compose.material.icons.outlined.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.layout.positionInWindow
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.onClick
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.viewinterop.AndroidView
import kotlinx.coroutines.withTimeoutOrNull
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put
import kotlin.math.roundToInt

internal val StreamBarColor = Color(0xFF131B28)
internal val StreamAccentColor = Color(0xFF81AEFF)
internal val StreamTopHeight = 48.dp
internal val StreamDeckHeight = 46.dp

@Composable
internal fun StreamTool(icon: ImageVector, label: String, active: Boolean = false, onClick: () -> Unit) {
    IconButton(
        onClick = onClick,
        modifier = Modifier.size(44.dp).then(
            if (active) Modifier.border(1.dp, StreamAccentColor, RoundedCornerShape(12.dp))
            else Modifier
        )
    ) { Icon(icon, label, tint = if (active) StreamAccentColor else Color.White, modifier = Modifier.size(21.dp)) }
}

@Composable
internal fun StreamNavigation(
    hostname: String,
    link: String,
    backLabel: String,
    zoomed: Boolean,
    fullscreen: Boolean,
    onBack: () -> Unit,
    onAi: () -> Unit,
    onReset: () -> Unit,
    onHelp: () -> Unit,
    onFullscreen: () -> Unit,
    aiEnabled: Boolean = true,
    micActive: Boolean = false,
    gamepadCount: Int = 0,
    onMicToggle: (() -> Unit)? = null
) {
    Row(
        Modifier.fillMaxWidth().height(StreamTopHeight).background(StreamBarColor).padding(horizontal = 4.dp),
        verticalAlignment = Alignment.CenterVertically
    ) {
        StreamTool(Icons.Outlined.ChevronLeft, backLabel, onClick = onBack)
        Row(
            Modifier.weight(1f, fill = false).clip(RoundedCornerShape(20.dp))
                .background(Color(0xFF243149)).padding(horizontal = 8.dp, vertical = 5.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(5.dp)
        ) {
            Box(Modifier.size(6.dp).background(Color(0xFF5EE2A0), CircleShape))
            val padSuffix = if (gamepadCount > 0) " · 手柄×$gamepadCount" else ""
            Text("$hostname · $link$padSuffix", color = Color.White, maxLines = 1, overflow = TextOverflow.Ellipsis,
                fontSize = 12.sp)
        }
        Spacer(Modifier.weight(1f))
        if (onMicToggle != null) {
            if (micActive) {
                Row(
                    Modifier.clip(RoundedCornerShape(16.dp))
                        .background(Color(0xFFD32F2F))
                        .clickable(role = Role.Button, onClick = onMicToggle)
                        .semantics { contentDescription = "关闭手机麦克风（正在回传）" }
                        .padding(horizontal = 8.dp, vertical = 5.dp),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(4.dp)
                ) {
                    Box(Modifier.size(6.dp).background(Color.White, CircleShape))
                    Text("麦克风", color = Color.White, fontSize = 11.sp, maxLines = 1)
                }
            } else {
                StreamTool(Icons.Outlined.MicNone, "开启手机麦克风", false, onMicToggle)
            }
        }
        TextButton(
            onClick = onAi,
            modifier = if (aiEnabled) Modifier else Modifier.semantics { contentDescription = "设置 AI 助手授权" },
            contentPadding = PaddingValues(horizontal = 5.dp)
        ) {
            Text("✦ AI", color = if (aiEnabled) StreamAccentColor else Color(0xFF78879E))
        }
        StreamTool(Icons.Outlined.CenterFocusStrong, "复位镜头", zoomed, onReset)
        StreamTool(Icons.AutoMirrored.Outlined.HelpOutline, "手势指南", onClick = onHelp)
        StreamTool(if (fullscreen) Icons.Outlined.FullscreenExit else Icons.Outlined.Fullscreen,
            if (fullscreen) "退出全屏" else "沉浸全屏", onClick = onFullscreen)
    }
}

@Serializable
internal data class PrecisionEvent(
    val kind: String = "none",
    val dx: Float = 0f,
    val dy: Float = 0f,
    val finished: Boolean = false
)

@Composable
private fun PrecisionSurface(
    modifier: Modifier,
    label: String,
    single: Boolean,
    magnetic: Boolean,
    onBegin: () -> Boolean,
    onResult: (PrecisionEvent) -> Unit,
    onLongPress: (() -> Unit)? = null,
    onSecondFinger: (() -> Unit)? = null,
    content: @Composable BoxScope.() -> Unit = {}
) {
    val handle = remember { runCatching { NativeCore.precisionCreate() }.getOrDefault(0L) }
    val currentSingle by rememberUpdatedState(single)
    val currentMagnetic by rememberUpdatedState(magnetic)
    val currentBegin by rememberUpdatedState(onBegin)
    val currentResult by rememberUpdatedState(onResult)
    val currentLongPress by rememberUpdatedState(onLongPress)
    val currentSecondFinger by rememberUpdatedState(onSecondFinger)
    DisposableEffect(handle) {
        onDispose { if (handle != 0L) NativeCore.precisionDestroy(handle) }
    }
    Box(modifier, contentAlignment = Alignment.Center) {
        content()
        AndroidView(factory = { context ->
            View(context).apply {
                contentDescription = label
                val density = resources.displayMetrics.density
                var blocked = false
                var complete = false
                var held = false
                var down = Offset.Zero
                val longPress = Runnable {
                    if (!complete && !blocked && currentLongPress != null) {
                        held = true
                        performHapticFeedback(HapticFeedbackConstants.LONG_PRESS)
                        currentLongPress?.invoke()
                    }
                }
                setOnTouchListener { _, event ->
                    val action = event.actionMasked
                    val count = event.pointerCount.coerceAtLeast(1)
                    val center = if (count >= 2) {
                        Offset((event.getX(0) + event.getX(1)) / (2 * density),
                            (event.getY(0) + event.getY(1)) / (2 * density))
                    } else Offset(event.x / density, event.y / density)
                    val phase = when (action) {
                        MotionEvent.ACTION_DOWN -> {
                            blocked = currentBegin()
                            complete = false
                            held = false
                            down = center
                            if (!blocked && currentLongPress != null) postDelayed(longPress, 320L)
                            "begin"
                        }
                        MotionEvent.ACTION_POINTER_DOWN, MotionEvent.ACTION_MOVE -> {
                            if (count >= 2 || (center - down).getDistance() > 5f) removeCallbacks(longPress)
                            if (!blocked && action == MotionEvent.ACTION_POINTER_DOWN) currentSecondFinger?.invoke()
                            "move"
                        }
                        MotionEvent.ACTION_POINTER_UP, MotionEvent.ACTION_UP -> "end"
                        MotionEvent.ACTION_CANCEL -> "cancel"
                        else -> return@setOnTouchListener true
                    }
                    if (phase == "end" || phase == "cancel") removeCallbacks(longPress)
                    if (blocked || complete) return@setOnTouchListener true
                    if (held && phase == "end") {
                        complete = true
                        if (handle != 0L) {
                            NativeCore.precisionProcess(handle, """{"phase":"cancel","fingers":1,"x":0,"y":0,"time_ms":0,"single":false,"magnet":false}""")
                        }
                        return@setOnTouchListener true
                    }
                    if (phase == "end" || phase == "cancel") complete = true
                    if (handle != 0L) {
                        val request = buildJsonObject {
                            put("phase", phase)
                            put("fingers", count.coerceAtMost(2))
                            put("x", center.x)
                            put("y", center.y)
                            put("time_ms", event.eventTime)
                            put("single", currentSingle)
                            put("magnet", currentMagnetic)
                        }
                        val result = runCatching {
                            NativeCore.json.decodeFromString<PrecisionEvent>(
                                NativeCore.precisionProcess(handle, request.toString())
                            )
                        }.getOrNull()
                        if (result != null) currentResult(result)
                    } else if (phase == "cancel") {
                        currentResult(PrecisionEvent("cancel", finished = true))
                    } else if (phase == "end" && (center - down).getDistance() <= 5f) {
                        currentResult(PrecisionEvent("tap", finished = true))
                    }
                    true
                }
            }
        }, modifier = Modifier.matchParentSize())
    }
}

@Composable
internal fun PrecisionPad(
    modifier: Modifier,
    adjustable: Boolean,
    single: Boolean,
    magnetic: Boolean,
    dragLocked: Boolean,
    onDragHeight: (Float) -> Unit,
    onBegin: () -> Boolean,
    onResult: (PrecisionEvent) -> Unit,
    onCancelInput: () -> Unit,
    onLeft: (Boolean) -> Unit,
    onRight: () -> Unit,
    onScroll: (Float, Float) -> Unit,
    onDragLock: () -> Unit
) {
    val view = LocalView.current
    val density = LocalDensity.current
    val heightAction by rememberUpdatedState(onDragHeight)
    val scrollAction by rememberUpdatedState(onScroll)
    val beginAction by rememberUpdatedState(onBegin)
    val cancelAction by rememberUpdatedState(onCancelInput)
    val rail = Modifier.background(Color(0xFF233049))
    Column(modifier.background(StreamBarColor).padding(5.dp), verticalArrangement = Arrangement.spacedBy(3.dp)) {
        if (adjustable) {
            Box(
                Modifier.fillMaxWidth().height(18.dp).semantics { contentDescription = "调节触控板高度" }
                    .pointerInput(density) {
                        detectDragGestures(
                            onDragCancel = cancelAction,
                            onDrag = { change, drag ->
                                change.consume()
                                heightAction(drag.y / density.density)
                            }
                        )
                    },
                contentAlignment = Alignment.Center
            ) { Box(Modifier.size(38.dp, 4.dp).background(StreamAccentColor, CircleShape)) }
        }
        Row(Modifier.weight(1f), horizontalArrangement = Arrangement.spacedBy(3.dp)) {
            Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(3.dp)) {
                PrecisionSurface(
                    Modifier.weight(1f).fillMaxWidth().background(Color(0xFF202B40), RoundedCornerShape(12.dp)),
                    "精密触控板", single, magnetic, onBegin, onResult, onSecondFinger = onCancelInput
                ) {
                    Text(if (single) "双指左右切窗 · 上下滚动" else "双指轻移选择窗口",
                        color = Color(0xFFB6C7E2), fontSize = 12.sp)
                }
                Row(Modifier.height(34.dp), horizontalArrangement = Arrangement.spacedBy(3.dp)) {
                    PrecisionSurface(
                        Modifier.weight(0.618f).fillMaxHeight().then(rail),
                        "鼠标左键，长按锁定拖拽", false, false, onBegin,
                        onResult = { result ->
                            when (result.kind) {
                                "tap" -> onLeft(false)
                                "double" -> onLeft(true)
                                "cancel" -> onResult(result)
                            }
                        },
                        onLongPress = onDragLock, onSecondFinger = onCancelInput
                    ) { Text("左键", color = Color.White, fontSize = 13.sp) }
                    Box(
                        Modifier.weight(0.382f).fillMaxHeight().then(rail)
                            .clickable(role = Role.Button, onClick = onRight),
                        contentAlignment = Alignment.Center
                    ) { Text("右键", color = Color.White, fontSize = 13.sp) }
                }
            }
            Box(
                Modifier.width(34.dp).fillMaxHeight().then(rail)
                    .semantics { contentDescription = "上下滚动" }
                    .pointerInput(density) {
                        var blocked = false
                        detectDragGestures(onDragStart = { blocked = beginAction() }, onDragCancel = cancelAction) { change, drag ->
                            change.consume()
                            if (!blocked) scrollAction(0f, drag.y / density.density)
                        }
                    },
                contentAlignment = Alignment.Center
            ) { Text("↕", color = StreamAccentColor) }
        }
        Row(Modifier.height(32.dp), horizontalArrangement = Arrangement.spacedBy(3.dp)) {
            Box(
                Modifier.weight(1f).fillMaxHeight().then(rail)
                    .semantics { contentDescription = "左右滚动" }
                    .pointerInput(density) {
                        var blocked = false
                        detectDragGestures(onDragStart = { blocked = beginAction() }, onDragCancel = cancelAction) { change, drag ->
                            change.consume()
                            if (!blocked) scrollAction(drag.x / density.density, 0f)
                        }
                    },
                contentAlignment = Alignment.Center
            ) { Text("↔", color = StreamAccentColor) }
            Box(
                Modifier.width(34.dp).fillMaxHeight()
                    .background(if (dragLocked) Color(0xFF3665AD) else Color(0xFF233049))
                    .clickable(role = Role.Button) {
                        view.performHapticFeedback(HapticFeedbackConstants.CONTEXT_CLICK)
                        onDragLock()
                    },
                contentAlignment = Alignment.Center
            ) { Text("拖", color = Color.White, fontSize = 12.sp) }
        }
    }
}

@Composable
internal fun VoiceDeck(
    modifier: Modifier,
    pointing: Boolean,
    onVoice: () -> Unit,
    onPoint: () -> Unit,
    onKeyboard: () -> Unit,
    onPad: () -> Unit,
    onWindows: () -> Unit,
    voiceActive: Boolean,
    onVoiceHold: () -> Unit,
    onVoiceRelease: () -> Unit,
    onVoiceCancel: () -> Unit,
    showTools: Boolean = true
) {
    val voiceTap by rememberUpdatedState(onVoice)
    val voiceHold by rememberUpdatedState(onVoiceHold)
    val voiceRelease by rememberUpdatedState(onVoiceRelease)
    val voiceCancel by rememberUpdatedState(onVoiceCancel)
    Row(modifier.height(StreamDeckHeight).background(StreamBarColor).padding(horizontal = 4.dp),
        verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(2.dp)) {
        if (showTools) {
            StreamTool(Icons.Outlined.ViewCarousel, "切换显示方式", onClick = onWindows)
            StreamTool(Icons.Outlined.Keyboard, "打开键盘", onClick = onKeyboard)
        }
        Box(
            Modifier.weight(1f).fillMaxHeight().semantics {
                role = Role.Button
                contentDescription = if (voiceActive) "松开结束录音" else "按住说话"
                onClick { voiceTap(); true }
            }.pointerInput(Unit) {
                detectTapGestures(onPress = {
                    when (withTimeoutOrNull(230L) { tryAwaitRelease() }) {
                        true -> voiceTap()
                        false -> Unit
                        null -> {
                            voiceHold()
                            try {
                                if (tryAwaitRelease()) voiceRelease() else voiceCancel()
                            } catch (cancelled: kotlinx.coroutines.CancellationException) {
                                voiceCancel()
                                throw cancelled
                            }
                        }
                    }
                })
            }, contentAlignment = Alignment.Center
        ) {
            Text(if (voiceActive) "松开发送" else "按住说话", color = StreamAccentColor, fontSize = 12.sp, maxLines = 1)
        }
        TextButton(onClick = onPoint, modifier = Modifier.weight(1.25f), contentPadding = PaddingValues(1.dp)) {
            Text(if (pointing) "取消指点" else "指哪说哪", color = StreamAccentColor,
                fontSize = 12.sp, maxLines = 1)
        }
        if (showTools) StreamTool(Icons.Outlined.TouchApp, "收起或展开触控板", onClick = onPad)
    }
}

@Composable
internal fun WindowPickerOverlay(modifier: Modifier, window: MobileWindow, bounds: Rect) {
    Box(modifier) {
        Canvas(Modifier.fillMaxSize()) {
            val x = bounds.left.coerceIn(0f, size.width)
            val y = bounds.top.coerceIn(0f, size.height)
            val right = bounds.right.coerceIn(x, size.width)
            val bottom = bounds.bottom.coerceIn(y, size.height)
            val shade = Color.Black.copy(alpha = 0.56f)
            drawRect(shade, size = Size(size.width, y))
            drawRect(shade, topLeft = Offset(0f, bottom), size = Size(size.width, size.height - bottom))
            drawRect(shade, topLeft = Offset(0f, y), size = Size(x, bottom - y))
            drawRect(shade, topLeft = Offset(right, y), size = Size(size.width - right, bottom - y))
            drawRect(StreamAccentColor, topLeft = Offset(x, y), size = Size(right - x, bottom - y),
                style = Stroke(2.dp.toPx()))
        }
        Surface(Modifier.align(Alignment.BottomCenter).padding(bottom = 10.dp),
            shape = RoundedCornerShape(18.dp), color = StreamBarColor) {
            Text(window.title, Modifier.padding(horizontal = 14.dp, vertical = 6.dp),
                color = Color.White, maxLines = 1, overflow = TextOverflow.Ellipsis)
        }
    }
}

@Composable
internal fun SelectionOverlay(
    modifier: Modifier,
    bounds: Rect,
    onAction: (String) -> Unit,
    onHandle: (String, Offset) -> Unit,
    onCancel: () -> Unit,
    aiEnabled: Boolean
) {
    val view = LocalView.current
    val density = LocalDensity.current
    var origin by remember { mutableStateOf(Offset.Zero) }
    var magnifier by remember { mutableStateOf<Magnifier?>(null) }
    val handleAction by rememberUpdatedState(onHandle)
    val cancelAction by rememberUpdatedState(onCancel)
    DisposableEffect(Unit) { onDispose { if (Build.VERSION.SDK_INT >= 28) magnifier?.dismiss() } }
    BoxWithConstraints(modifier.onGloballyPositioned { origin = it.positionInWindow() }) {
        val handleSize = with(density) { 44.dp.toPx() }
        val maxX = with(density) { maxWidth.toPx() }
        val maxY = with(density) { maxHeight.toPx() }
        val toolbarWidth = minOf(maxWidth, 276.dp)
        val toolbarPx = with(density) { toolbarWidth.toPx() }
        Row(
            Modifier.offset { IntOffset(
                (bounds.center.x - toolbarPx / 2f).coerceIn(0f, (maxX - toolbarPx).coerceAtLeast(0f)).roundToInt(),
                (bounds.top - handleSize).coerceIn(0f, (maxY - handleSize).coerceAtLeast(0f)).roundToInt()
            ) }.width(toolbarWidth).height(42.dp).clip(RoundedCornerShape(12.dp)).background(StreamBarColor),
            horizontalArrangement = Arrangement.SpaceEvenly, verticalAlignment = Alignment.CenterVertically
        ) {
            for ((action, label) in listOf("cut" to "剪切", "copy" to "复制", "all" to "全选", "ask" to "✦ 问 AI")) {
                TextButton(onClick = { onAction(action) }, enabled = action != "ask" || aiEnabled, contentPadding = PaddingValues(3.dp)) {
                    Text(label, color = Color.White, fontSize = 13.sp)
                }
            }
        }
        for ((key, point) in listOf("start" to bounds.topLeft, "end" to bounds.bottomRight)) {
            val latestPoint by rememberUpdatedState(point)
            Box(
                Modifier.offset { IntOffset(
                    (point.x - handleSize / 2).coerceIn(0f, (maxX - handleSize).coerceAtLeast(0f)).roundToInt(),
                    (point.y - handleSize / 2).coerceIn(0f, (maxY - handleSize).coerceAtLeast(0f)).roundToInt()
                ) }.size(44.dp).semantics { contentDescription = if (key == "start") "选区起点" else "选区终点" }
                    .pointerInput(key) {
                        var target = Offset.Zero
                        detectDragGestures(
                            onDragStart = {
                                target = latestPoint
                                if (Build.VERSION.SDK_INT >= 29) {
                                    magnifier = Magnifier.Builder(view).setInitialZoom(2.6f).setDefaultSourceToMagnifierOffset(0, with(density) { -88.dp.roundToPx() }).build()
                                }
                            },
                            onDragEnd = { if (Build.VERSION.SDK_INT >= 28) magnifier?.dismiss() },
                            onDragCancel = {
                                if (Build.VERSION.SDK_INT >= 28) magnifier?.dismiss()
                                cancelAction()
                            }
                        ) { change, delta ->
                            change.consume()
                            target += delta
                            handleAction(key, target)
                            if (Build.VERSION.SDK_INT >= 28) {
                                val coordinates = IntArray(2).also(view::getLocationInWindow)
                                val source = origin + target - Offset(coordinates[0].toFloat(), coordinates[1].toFloat())
                                magnifier?.show(source.x, source.y)
                            }
                        }
                    }, contentAlignment = Alignment.Center
            ) {
                val shape = if (key == "start") RoundedCornerShape(8.dp, 0.dp, 8.dp, 8.dp)
                    else RoundedCornerShape(8.dp, 8.dp, 8.dp, 0.dp)
                Box(Modifier.size(14.dp).background(StreamAccentColor, shape))
            }
        }
    }
}

@Composable
internal fun FocusRadar(modifier: Modifier, focus: MobileBounds?, label: String) {
    Row(modifier.clip(RoundedCornerShape(10.dp)).background(StreamBarColor).padding(6.dp),
        verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
        Canvas(Modifier.size(38.dp, 28.dp).border(1.dp, StreamAccentColor)) {
            if (focus != null) drawRect(StreamAccentColor,
                topLeft = Offset(focus.x * size.width, focus.y * size.height),
                size = Size(focus.w * size.width, focus.h * size.height))
        }
        Text(label, color = Color.White, maxLines = 1, fontSize = 11.sp)
    }
}

@Composable
internal fun MobileAgentPanel(
    modifier: Modifier,
    state: MobileAgentState,
    onSend: (String) -> Unit,
    onStart: () -> Unit,
    onVoice: () -> Unit
) {
    var draft by remember { mutableStateOf("") }
    Column(modifier.background(StreamBarColor).padding(14.dp), verticalArrangement = Arrangement.spacedBy(7.dp)) {
        Text("AI 控机", color = Color.White, fontSize = 20.sp)
        state.quote?.takeIf { it.isNotBlank() }?.let { quote ->
            Surface(color = Color(0xFF243149), shape = RoundedCornerShape(10.dp)) {
                Row(Modifier.fillMaxWidth().padding(8.dp), verticalAlignment = Alignment.CenterVertically) {
                    Text(quote, Modifier.weight(1f), color = Color.White, fontSize = 13.sp,
                        maxLines = 3, overflow = TextOverflow.Ellipsis)
                    StreamTool(Icons.Outlined.Close, "移除引用") { state.quote = null }
                }
            }
        }
        val scroll = rememberScrollState()
        LaunchedEffect(state.messages.size) { scroll.animateScrollTo(scroll.maxValue) }
        Column(Modifier.weight(1f).verticalScroll(scroll), verticalArrangement = Arrangement.spacedBy(9.dp)) {
            for ((mine, message) in state.messages) {
                Surface(Modifier.align(if (mine) Alignment.End else Alignment.Start),
                    color = if (mine) Color(0xFF26477A) else Color(0xFF202B40), shape = RoundedCornerShape(10.dp)) {
                    Text(message, Modifier.padding(horizontal = 12.dp, vertical = 8.dp), color = Color.White)
                }
            }
            if (state.busy || state.response.state == "thinking") CircularProgressIndicator(Modifier.size(21.dp), strokeWidth = 2.dp)
        }
        if (state.response.state == "ready" || state.response.state == "paused") {
            Button(onClick = onStart, enabled = !state.busy && !state.pausing) {
                Text(if (state.response.state == "paused") "继续操作" else "返回桌面并执行")
            }
        }
        Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(5.dp),
            verticalAlignment = Alignment.CenterVertically) {
            OutlinedTextField(draft, { draft = it }, Modifier.weight(1f), maxLines = 3,
                label = { Text("给 AI 的指令", color = Color(0xFFB6C7E2)) },
                colors = OutlinedTextFieldDefaults.colors(focusedTextColor = Color.White, unfocusedTextColor = Color.White))
            StreamTool(Icons.Outlined.Mic, "语音输入", onClick = onVoice)
            IconButton(enabled = draft.isNotBlank() && !state.busy && !state.polling && !state.pausing, onClick = {
                onSend(draft.trim())
                draft = ""
            }) { Icon(Icons.AutoMirrored.Outlined.Send, "发送给 AI", tint = StreamAccentColor) }
        }
    }
}
