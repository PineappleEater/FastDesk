package com.fastdesk.mobile

import android.view.HapticFeedbackConstants
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.outlined.RotateRight
import androidx.compose.material.icons.automirrored.outlined.VolumeOff
import androidx.compose.material.icons.automirrored.outlined.VolumeUp
import androidx.compose.material.icons.outlined.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.layout.LayoutCoordinates
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.paneTitle
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.LineHeightStyle
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import kotlin.math.roundToInt

internal enum class StreamPanel(private val zh: String, private val en: String) {
    DISPLAY("显示", "Display"), CONTROLS("控制中心", "Control center"), INPUT("操作", "Input");

    val title: String get() = words(zh, en)
}

/** The five controls of a running desktop: horizontal at the bottom in portrait and
 * vertical (top-to-bottom) floating beside the orb in landscape, in the same order. */
@Composable
internal fun StreamDock(
    landscape: Boolean, ready: Boolean, open: StreamPanel?, toggle: (StreamPanel) -> Unit,
    rotate: () -> Unit, keyboard: () -> Unit,
    onAnchor: (String, LayoutCoordinates) -> Unit = { _, _ -> },
    modifier: Modifier = Modifier
) {
    val view = LocalView.current
    val scheme = MaterialTheme.colorScheme
    fun press(action: () -> Unit) {
        view.performHapticFeedback(HapticFeedbackConstants.KEYBOARD_TAP)
        action()
    }
    val item: @Composable (Modifier, ImageVector, String, Boolean, () -> Unit) -> Unit = { slot, icon, title, active, action ->
        val color = if (active) scheme.primary else scheme.onSurface
        Column(slot.alpha(if (ready) 1f else .38f).clip(Corner.medium)
            .clickable(ready, role = Role.Button) { press(action) }
            .semantics { contentDescription = title; selected = active }.padding(horizontal = 2.dp),
            horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.Center) {
            Icon(icon, null, Modifier.size(if (landscape) 20.dp else 22.dp), tint = color)
            if (!landscape) FitText(title, MaterialTheme.typography.labelMedium, color = color)
        }
    }
    val center: @Composable (Modifier) -> Unit = { slot ->
        val active = open == StreamPanel.CONTROLS
        val circleMax = if (landscape) 36.dp else 48.dp
        Box(slot, contentAlignment = Alignment.Center) {
            Box(Modifier.sizeIn(maxWidth = circleMax, maxHeight = circleMax).aspectRatio(1f)
                .onGloballyPositioned { onAnchor("dock.controls", it) }
                .clip(CircleShape)
                .background(if (active) scheme.primary else scheme.onSurface.copy(alpha = .12f))
                .clickable(role = Role.Button) { press { toggle(StreamPanel.CONTROLS) } }
                .semantics { contentDescription = StreamPanel.CONTROLS.title; selected = active },
                contentAlignment = Alignment.Center) {
                Icon(Icons.Outlined.Tune, null, Modifier.size(if (landscape) 18.dp else 22.dp), tint = if (active) scheme.onPrimary else scheme.onSurface)
            }
        }
    }
    val items: @Composable (Modifier) -> Unit = { slot ->
        item(slot.onGloballyPositioned { onAnchor("dock.display", it) }, Icons.Outlined.DesktopWindows, StreamPanel.DISPLAY.title, open == StreamPanel.DISPLAY) { toggle(StreamPanel.DISPLAY) }
        if (!landscape) {
            item(slot.onGloballyPositioned { onAnchor("dock.rotate", it) }, Icons.AutoMirrored.Outlined.RotateRight, words("旋转", "Rotate"), false, rotate)
        }
        center(slot)
        item(slot.onGloballyPositioned { onAnchor("dock.input", it) }, Icons.Outlined.TouchApp, StreamPanel.INPUT.title, open == StreamPanel.INPUT) { toggle(StreamPanel.INPUT) }
        if (!landscape) {
            item(slot.onGloballyPositioned { onAnchor("dock.keyboard", it) }, Icons.Outlined.Keyboard, words("键盘", "Keyboard"), false, keyboard)
        }
    }
    // Like the navigation bar of the system, the bar keeps its size. The panels follow the text size.
    val density = LocalDensity.current
    CompositionLocalProvider(LocalDensity provides Density(density.density, density.fontScale.coerceAtMost(1f))) {
        if (landscape) {
            Column(modifier.glass(CircleShape).padding(vertical = 2.dp), horizontalAlignment = Alignment.CenterHorizontally) {
                items(Modifier.fillMaxWidth().weight(1f))
            }
        } else {
            Row(modifier.glass(CircleShape).padding(horizontal = 4.dp)) {
                items(Modifier.weight(1f).fillMaxHeight())
            }
        }
    }
}

private val LocalFilterAnchorReporter = staticCompositionLocalOf<((LayoutCoordinates) -> Unit)?> { null }

/** One layer beside the bar. It is as tall as its content and scrolls only when the window is short. */
@Composable
internal fun PanelSurface(
    title: String,
    scrollToEndToken: Int = 0,
    bottomClearanceDp: Float = 0f,
    modifier: Modifier = Modifier,
    content: @Composable ColumnScope.() -> Unit
) {
    val scrollState = rememberScrollState()
    val density = LocalDensity.current
    var contentCoords by remember { mutableStateOf<LayoutCoordinates?>(null) }
    var filterCoords by remember { mutableStateOf<LayoutCoordinates?>(null) }
    LaunchedEffect(scrollToEndToken, bottomClearanceDp) {
        if (scrollToEndToken > 0) {
            delay(80)
            val root = contentCoords
            val target = filterCoords
            if (root != null && target != null && root.isAttached && target.isAttached) {
                val relTop = root.localBoundingBoxOf(target, clipBounds = false).top
                val padPx = with(density) { 12.dp.roundToPx() }
                scrollState.animateScrollTo((relTop.roundToInt() - padPx).coerceIn(0, scrollState.maxValue))
            }
        }
    }
    val onReportFilter = remember { { coords: LayoutCoordinates -> filterCoords = coords } }
    CompositionLocalProvider(
        LocalContentColor provides MaterialTheme.colorScheme.onSurface,
        LocalFilterAnchorReporter provides onReportFilter
    ) {
        Column(modifier.fillMaxWidth().remoteSurface(Corner.large).semantics { paneTitle = title }
            .verticalScroll(scrollState)
            .onGloballyPositioned { contentCoords = it }
            .padding(start = 16.dp, top = 16.dp, end = 16.dp, bottom = 16.dp + bottomClearanceDp.coerceAtLeast(0f).dp),
            verticalArrangement = Arrangement.spacedBy(14.dp), content = content)
    }
}

// Control center

internal enum class PowerAction(val wire: String, private val zh: String, private val en: String) {
    SLEEP("sleep", "睡眠", "Sleep"), RESTART("reboot", "重启", "Restart");

    val button: String get() = words(zh, en)
    val done: String get() = if (this == SLEEP) words("电脑即将睡眠", "The computer is going to sleep")
        else words("电脑正在重启", "The computer is restarting")
    val question: String get() = if (this == SLEEP) words("让电脑睡眠？", "Put the computer to sleep?")
        else words("重启电脑？", "Restart the computer?")
    val message: String get() = if (this == SLEEP) words("电脑睡眠后连接会断开，之后可以在设备列表里唤醒它。",
        "The connection ends when the computer sleeps. You can wake it from the device list.")
        else words("电脑会马上重启，没保存的文档可能丢失。", "The computer restarts at once. Unsaved documents may be lost.")
}

internal enum class StreamTool { TERMINAL, FILES, CLIPBOARD, GESTURES }

@Composable
internal fun ControlPanel(
    peer: PeerDevice, route: String, line: LineStatus?, pickLine: (StreamLine) -> Unit, options: StreamSessionOptions, locked: Boolean,
    core: Boolean, micActive: Boolean, micBusy: Boolean, micDevice: String, micLevel: Float, toggleMic: () -> Unit,
    togglePrivacy: () -> Unit, togglePhoneSound: () -> Unit, toggleComputerSound: () -> Unit,
    lock: () -> Unit, unlock: (askAgain: Boolean) -> Unit, tasks: () -> Unit,
    open: (StreamTool) -> Unit, power: (PowerAction) -> Unit, disconnect: () -> Unit
) {
    val mac = peer.isMacOs()
    val phone = deviceWord()
    val view = LocalView.current
    Column(Modifier.fillMaxWidth().semantics(mergeDescendants = true) { }, horizontalAlignment = Alignment.CenterHorizontally) {
        Text(peer.hostname, style = MaterialTheme.typography.titleMedium, maxLines = 1, overflow = TextOverflow.Ellipsis)
        Text(listOfNotNull(route.ifEmpty { null }, line?.note).joinToString(" · "), style = MaterialTheme.typography.labelMedium,
            color = MaterialTheme.colorScheme.onSurfaceVariant, textAlign = TextAlign.Center)
    }
    // Nothing to choose where the way to the computer is fixed.
    if (line != null) {
        val lines = StreamLine.choices(peer.direct_addrs)
        Segments(lines.map { it.title }, lines.indexOf(line.line), Modifier.semantics { contentDescription = words("线路", "Route") }) { pickLine(lines[it]) }
    }
    if (core) {
        val red = Color(0xFFDB3630)
        val micIcon: @Composable () -> Unit = {
            Box(
                modifier = Modifier
                    .size(36.dp)
                    .graphicsLayer {
                        val s = if (micActive) 1f + micLevel * 0.14f else 1f
                        scaleX = s
                        scaleY = s
                    }
                    .clip(CircleShape)
                    .background(if (micActive) red else MaterialTheme.colorScheme.onSurface.copy(alpha = 0.10f)),
                contentAlignment = Alignment.Center
            ) {
                Icon(
                    if (micActive) Icons.Outlined.Mic else Icons.Outlined.MicNone,
                    contentDescription = null,
                    tint = if (micActive) Color.White else MaterialTheme.colorScheme.onSurface,
                    modifier = Modifier.size(18.dp)
                )
            }
        }
        val micPill: @Composable () -> Unit = {
            if (micBusy) {
                CircularProgressIndicator(Modifier.size(18.dp), strokeWidth = 2.dp)
            } else {
                Box(
                    modifier = Modifier
                        .clip(CircleShape)
                        .background(if (micActive) red else MaterialTheme.colorScheme.onSurface.copy(alpha = 0.10f))
                        .padding(horizontal = 12.dp, vertical = 5.dp),
                    contentAlignment = Alignment.Center
                ) {
                    Text(
                        if (micActive) words("关闭", "Stop") else words("开启", "Start"),
                        style = MaterialTheme.typography.labelSmall.copy(fontWeight = FontWeight.SemiBold),
                        color = if (micActive) Color.White else MaterialTheme.colorScheme.onSurface,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis
                    )
                }
            }
        }
        BoxWithConstraints(
            modifier = Modifier
                .fillMaxWidth()
                .clip(Corner.medium)
                .background(if (micActive) red.copy(alpha = 0.14f) else MaterialTheme.colorScheme.onSurface.copy(alpha = 0.08f))
                .clickable(enabled = !micBusy, role = Role.Button) {
                    view.performHapticFeedback(HapticFeedbackConstants.KEYBOARD_TAP)
                    toggleMic()
                }
                .padding(horizontal = 12.dp, vertical = 10.dp)
        ) {
            if (maxWidth < 210.dp) {
                Column(Modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    if (maxWidth < 120.dp) {
                        Column(Modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                            micIcon()
                            micPill()
                        }
                    } else {
                        Row(
                            Modifier.fillMaxWidth(),
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.SpaceBetween
                        ) {
                            micIcon()
                            micPill()
                        }
                    }
                    Column(Modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(2.dp)) {
                        Text(
                            if (micActive) words("正在接管电脑麦克风", "Using phone as computer mic")
                            else words("接管电脑麦克风", "Use phone as computer mic"),
                            style = MaterialTheme.typography.bodyMedium.copy(fontWeight = FontWeight.Medium),
                            maxLines = 2,
                            overflow = TextOverflow.Ellipsis
                        )
                        Text(
                            if (micActive) micDevice.ifBlank { words("点击关闭并恢复原麦克风", "Tap to stop and restore") }
                            else words("打开后对手机说话即输入到电脑", "Speak into phone as the computer's mic"),
                            style = MaterialTheme.typography.labelSmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                            maxLines = 2,
                            overflow = TextOverflow.Ellipsis
                        )
                    }
                }
            } else {
                Row(
                    Modifier.fillMaxWidth(),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(12.dp)
                ) {
                    micIcon()
                    Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
                        Text(
                            if (micActive) words("正在接管电脑麦克风", "Using phone as computer mic")
                            else words("接管电脑麦克风", "Use phone as computer mic"),
                            style = MaterialTheme.typography.bodyMedium.copy(fontWeight = FontWeight.Medium),
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis
                        )
                        Text(
                            if (micActive) micDevice.ifBlank { words("点击关闭并恢复原麦克风", "Tap to stop and restore") }
                            else words("打开后对手机说话即输入到电脑", "Speak into phone as the computer's mic"),
                            style = MaterialTheme.typography.labelSmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis
                        )
                    }
                    micPill()
                }
            }
        }
    }
    val tiles = listOf<@Composable (Modifier) -> Unit>(
        { PanelTile(Icons.Outlined.VisibilityOff, words("防窥", "Privacy"), it, options.privacyScreen, onClick = togglePrivacy) },
        { PanelTile(speaker(options.localAudioMuted), words("${phone}静音", "Mute $phone"), it, options.localAudioMuted, onClick = togglePhoneSound) },
        { PanelTile(speaker(options.hostAudioMuted), words("电脑静音", "Mute computer"), it, options.hostAudioMuted, onClick = toggleComputerSound) },
        { slot ->
            var menu by remember { mutableStateOf(false) }
            Box(slot) {
                PanelTile(if (locked) Icons.Outlined.LockOpen else Icons.Outlined.Lock,
                    if (locked) words("解锁", "Unlock") else words("锁屏", "Lock"),
                    onHold = if (peer.isWindows()) ({ menu = true }) else null) { if (locked) unlock(false) else lock() }
                DropdownMenu(menu, onDismissRequest = { menu = false }) {
                    DropdownMenuItem(text = { Text(words("解锁", "Unlock")) }, onClick = { menu = false; unlock(false) })
                    DropdownMenuItem(text = { Text(words("重新输入密码", "Enter the password again")) }, onClick = { menu = false; unlock(true) })
                }
            }
        },
        { PanelTile(Icons.Outlined.Terminal, words("终端", "Terminal"), it) { open(StreamTool.TERMINAL) } },
        { PanelTile(Icons.Outlined.Folder, words("文件", "Files"), it) { open(StreamTool.FILES) } },
        { PanelTile(Icons.Outlined.ContentPaste, words("剪贴板", "Clipboard"), it) { open(StreamTool.CLIPBOARD) } },
        { PanelTile(Icons.Outlined.Memory, if (mac) words("活动监视器", "Activity Monitor") else words("任务管理器", "Task Manager"), it, onClick = tasks) }
    )
    // Four equal columns when there is room, two on compact panels / large font, or one when ultra-narrow.
    val fontScale = LocalDensity.current.fontScale
    BoxWithConstraints(Modifier.fillMaxWidth()) {
        val effW = maxWidth.value / fontScale.coerceAtLeast(1f)
        val singleCol = effW < 180f
        val large = fontScale >= 1.4f || effW < 260f
        Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
            if (singleCol) {
                tiles.forEach { it(Modifier.fillMaxWidth()) }
            } else {
                tiles.chunked(if (large) 2 else 4).forEach { row ->
                    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) { row.forEach { it(Modifier.weight(1f)) } }
                }
            }
            val sleep: @Composable (Modifier) -> Unit = { BottomButton(PowerAction.SLEEP.button, it) { power(PowerAction.SLEEP) } }
            val restart: @Composable (Modifier) -> Unit = { BottomButton(PowerAction.RESTART.button, it) { power(PowerAction.RESTART) } }
            val end: @Composable (Modifier) -> Unit = { BottomButton(words("断开", "Disconnect"), it, red = true, onClick = disconnect) }
            if (singleCol) {
                sleep(Modifier.fillMaxWidth())
                restart(Modifier.fillMaxWidth())
                end(Modifier.fillMaxWidth())
            } else if (large) {
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) { sleep(Modifier.weight(1f)); restart(Modifier.weight(1f)) }
                end(Modifier.fillMaxWidth())
            } else {
                val one = (maxWidth - 24.dp) / 4
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    sleep(Modifier.width(one)); end(Modifier.weight(1f)); restart(Modifier.width(one))
                }
            }
        }
    }
}

private fun speaker(muted: Boolean) = if (muted) Icons.AutoMirrored.Outlined.VolumeOff else Icons.AutoMirrored.Outlined.VolumeUp

@Composable
private fun BottomButton(title: String, modifier: Modifier, red: Boolean = false, onClick: () -> Unit) {
    Box(modifier.heightIn(min = 48.dp).clip(Corner.medium)
        .background(if (red) Color(0xFFDB3630) else MaterialTheme.colorScheme.onSurface.copy(alpha = .08f))
        .clickable(role = Role.Button, onClick = onClick).padding(horizontal = 6.dp, vertical = 8.dp),
        contentAlignment = Alignment.Center) {
        FitText(title, MaterialTheme.typography.labelLarge.copy(fontWeight = if (red) FontWeight.SemiBold else FontWeight.Medium),
            color = if (red) Color.White else MaterialTheme.colorScheme.onSurface)
    }
}

// Input

@Composable
internal fun InputPanel(
    landscape: Boolean, mode: TouchControlMode, choose: (TouchControlMode) -> Unit,
    onPointerSpeed: (Float) -> Unit, onScrollSpeed: (Float) -> Unit, follow: FollowStyle?, lastFollow: FollowStyle, onFollow: (FollowStyle?) -> Unit, showGestures: () -> Unit, showTutorial: () -> Unit
) {
    val modes = TouchControlMode.entries
    Segments(modes.map { it.name(landscape) }, modes.indexOf(mode)) { choose(modes[it]) }
    if (mode != TouchControlMode.DIRECT_TOUCH) PointerSpeedRow(onChange = onPointerSpeed)
    ScrollSpeedRow(mode, onChange = onScrollSpeed)
    var styles by remember { mutableStateOf(false) }
    val followTile: @Composable (Modifier) -> Unit = { m ->
        Box(m) {
            PanelTile(Icons.Outlined.Mouse, follow?.title ?: words("跟随鼠标", "Follow the mouse"), on = follow != null,
                onHold = { styles = true }) { onFollow(if (follow == null) lastFollow else null) }
            DropdownMenu(styles, onDismissRequest = { styles = false }) {
                FollowStyle.entries.forEach { style ->
                    DropdownMenuItem(text = {
                        Column {
                            Text(style.title)
                            Text(style.detail, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                        }
                    }, trailingIcon = if (style == follow) ({ Icon(Icons.Outlined.Check, words("已选", "Selected")) }) else null,
                        onClick = { styles = false; onFollow(style) })
                }
            }
        }
    }
    val fs = LocalDensity.current.fontScale.coerceAtLeast(1f)
    BoxWithConstraints(Modifier.fillMaxWidth()) {
        val effW = maxWidth.value / fs
        when {
            effW < 180f -> Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                followTile(Modifier.fillMaxWidth())
                PanelTile(Icons.Outlined.Gesture, words("手势说明", "Gestures"), Modifier.fillMaxWidth(), onClick = showGestures)
                PanelTile(Icons.Outlined.AutoAwesome, words("使用教程", "Tutorial"), Modifier.fillMaxWidth(), onClick = showTutorial)
            }
            fs >= 1.4f || effW < 260f -> Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    followTile(Modifier.weight(1f))
                    PanelTile(Icons.Outlined.Gesture, words("手势说明", "Gestures"), Modifier.weight(1f), onClick = showGestures)
                }
                PanelTile(Icons.Outlined.AutoAwesome, words("使用教程", "Tutorial"), Modifier.fillMaxWidth(), onClick = showTutorial)
            }
            else -> Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                followTile(Modifier.weight(1f))
                PanelTile(Icons.Outlined.Gesture, words("手势说明", "Gestures"), Modifier.weight(1f), onClick = showGestures)
                PanelTile(Icons.Outlined.AutoAwesome, words("使用教程", "Tutorial"), Modifier.weight(1f), onClick = showTutorial)
            }
        }
    }
}

@Composable
internal fun GestureGuide(onDismiss: () -> Unit) {
    AlertDialog(
        onDismissRequest = onDismiss, shape = Corner.large,
        title = { Text(words("手势说明", "Gestures")) },
        text = { GestureText(Modifier.verticalScroll(rememberScrollState())) },
        confirmButton = { TextButton(onClick = onDismiss) { Text(words("完成", "Done")) } }
    )
}

@Composable
internal fun GestureText(modifier: Modifier = Modifier) {
    val sections = listOf(
        words("画面：像平板", "Picture: like a tablet") to
            words("轻点哪里就点哪里，单指滑动滚页。长按后松手是右键。双指捏合放大，放大后双指移动画面。",
                "Tap to click there and slide one finger to scroll. Hold and lift to right-click. Pinch to zoom, then move the enlarged picture with two fingers."),
        words("触控板：像电脑", "Pad: like a laptop") to
            words("单指在竖线左侧移动鼠标、轻点单击、双指滑动滚页；竖线右侧整列可全高上下滑滚页（横屏最右黑边也可滚动，并同步点亮滚动区对应高度）。在画面区单指只滚页，双指缩放和挪动放大的画面。左右键也是触控板的一部分，手指可以直接滑过。停在键上不动，震动后就是按下：抬手松开，继续滑动或移动另一根手指就是拖动。竖屏的键在触控板底部；横屏时左上角边缘为左键，左下角边缘为右键。",
                "Slide left of the divider to move the pointer, tap to click, and slide two fingers to scroll; slide full-height right of the divider to scroll (in landscape, the rightmost bezel also scrolls and lights the matching height inside the card). On the picture, one finger only scrolls and two fingers zoom and pan when enlarged. The mouse keys are part of the pad, so a finger can slide across them. Rest it on a key until it vibrates to press the button. Lift to release, or slide on or move another finger to drag. In portrait the keys are at the bottom of the pad; in landscape, upper-left bezel is left click and lower-left bezel is right click."),
        words("全屏触控板", "Full trackpad") to
            words("整个屏幕都是触控板。沿屏幕右侧边缘上下滑动滚页，双指捏合放大，放大后双指移动画面。",
                "The whole screen is the pad. Slide along the right edge to scroll. Pinch to zoom, then move the picture with two fingers."),
        words("画面和触控板都可以", "On both") to
            words("点两下双击。点一下后马上再按住，就是按住左键，可以拖动或选字，抬手松开。双指轻点是右键，三指轻点切换键盘。",
                "Tap twice to double-click. Tap, then touch again and hold, to keep the left button down for dragging or selecting. Lift to release. Tap with two fingers to right-click, or with three for the keyboard."),
        words("三指滑动：屏幕任意位置", "Three fingers: anywhere on the screen") to
            words("上滑显示所有窗口，下滑返回。\nWindows：下滑显示桌面，左右滑切换窗口，手指不抬起可以继续选。四指左右滑切换虚拟桌面。\nMac：下滑显示当前 App 的窗口，左右滑切换桌面和全屏 App。",
                "Swipe up to see all windows and down to go back.\nWindows: swipe down for the desktop and sideways to switch windows. Keep the fingers down to choose another one. Four fingers sideways switch desktops.\nMac: swipe down for the windows of the app and sideways to switch desktops and full-screen apps.")
    )
    Column(modifier, verticalArrangement = Arrangement.spacedBy(14.dp)) {
        sections.forEach { (title, text) ->
            Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
                Text(title, style = MaterialTheme.typography.titleSmall)
                Text(text, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
            }
        }
    }
}

// Display

private val RESOLUTIONS = listOf(3024 to 1890, 2560 to 1600, 1920 to 1200, 1920 to 1080, 1280 to 720)
private val FIT_LIMITS = listOf(
    Triple(1120, "超大字", "Largest text"),
    Triple(1440, "大字", "Large text"),
    Triple(2400, "标准 Retina", "Standard Retina"),
    Triple(2560, "清晰 Retina", "Sharp Retina"),
    Triple(3024, "超清 Retina", "Ultra Retina")
)

@Composable
internal fun DisplayPanel(
    peer: PeerDevice, core: Boolean, guest: Boolean, activeDisplay: String?, zoom: Float, switching: Boolean,
    baseUrl: String, trustToken: String,
    options: StreamSessionOptions, onOptions: ((StreamSessionOptions) -> StreamSessionOptions) -> Unit,
    fitWindow: Boolean, onFitWindow: (Boolean) -> Unit,
    backdrop: StreamBackdrop = StreamBackdrop.GRAY, onBackdrop: (StreamBackdrop) -> Unit = {},
    fittedSize: DesktopSize?,
    setZoom: (Float) -> Unit, fill: () -> Unit,
    showAll: (CoreDisplaysSnapshotResp) -> Unit, select: (RemoteDisplayInfo) -> Unit, notice: (String) -> Unit,
    onAnchor: (String, LayoutCoordinates) -> Unit = { _, _ -> }
) {
    val context = LocalContext.current
    val prefs = remember { context.getSharedPreferences("fastdesk_mobile", android.content.Context.MODE_PRIVATE) }
    val scope = rememberCoroutineScope()
    var snapshot by remember { mutableStateOf<CoreDisplaysSnapshotResp?>(null) }
    var scales by remember { mutableStateOf(listOf(100, 125, 150, 175, 200)) }
    val supportsVirtual = core && snapshot?.supports_virtual_display != false
    val supportsPrivacy = core && (snapshot?.supports_privacy_screen ?: peer.isWindows())
    val canFit = supportsVirtual && options.displayMode.isVirtualMode()

    fun persist(next: StreamSessionOptions) {
        prefs.edit()
            .putString("remote.quality", next.preset.name)
            .putInt("remote.fps", next.fps)
            .putInt("remote.bitrateKbps", next.bitrateKbps)
            .putBoolean("remote.chroma444", next.chroma444)
            .putInt("remote.resolutionWidth", next.width)
            .putInt("remote.resolutionHeight", next.height)
            .apply()
    }

    suspend fun refresh() {
        if (!core) return
        val next = withContext(Dispatchers.IO) {
            runCatching { NativeCore.json.decodeFromString(CoreDisplaysSnapshotResp.serializer(), NativeCore.coreGetDisplays()) }.getOrNull()
        }?.takeIf { it.ok && it.active } ?: return
        snapshot = next
        onOptions {
            it.copy(displayMode = DisplayModeOption.fromWire(next.display_mode), privacyScreen = next.privacy_screen,
                activeDisplayId = next.active_display_id.ifBlank { it.activeDisplayId }, dpiPercent = next.dpi_percent ?: it.dpiPercent)
        }
    }

    suspend fun call(request: () -> String): GenericOkResp? = withContext(Dispatchers.IO) {
        runCatching { NativeCore.json.decodeFromString(GenericOkResp.serializer(), request()) }.getOrNull()
    }

    fun physicalDisplay(): RemoteDisplayInfo? {
        val real = snapshot?.displays?.filter { !it.is_virtual }.orEmpty()
        return real.firstOrNull { it.id == options.activeDisplayId }
            ?: real.firstOrNull { it.is_primary }
            ?: real.firstOrNull()
    }

    fun use(
        mode: DisplayModeOption,
        target: String = "",
        fit: Boolean = fitWindow,
        onFailure: () -> Unit = {},
        then: () -> Unit = {}
    ) {
        val before = options
        val ownPhysical = physicalDisplay()
        val size = if (mode.isVirtualMode()) {
            fittedSize?.takeIf { fit } ?: DesktopSize(options.width, options.height)
        } else if (!fit && ownPhysical != null && ownPhysical.width >= 640 && ownPhysical.height >= 480) {
            DesktopSize(maxOf(options.width, ownPhysical.width), maxOf(options.height, ownPhysical.height))
        } else {
            DesktopSize(options.width, options.height)
        }
        val safeTarget = if (mode.isVirtualMode()) "" else {
            val candidate = target.ifEmpty { before.activeDisplayId }
            if (snapshot?.displays?.firstOrNull { it.id == candidate }?.is_virtual == true) ownPhysical?.id.orEmpty()
            else candidate
        }
        val dpi = if (mode.isVirtualMode()) before.dpiPercent else 0
        onOptions { it.copy(displayMode = mode, privacyScreen = mode.hidesPhysicalDisplays()) }
        scope.launch {
            val done = call {
                NativeCore.coreSetDisplay(mode.wireValue, safeTarget, size.width, size.height, before.fps, dpi)
            }
            if (done?.ok == true) {
                refresh()
                then()
            } else {
                onOptions { it.copy(displayMode = before.displayMode, privacyScreen = before.privacyScreen) }
                onFailure()
                notice(done?.error ?: words("显示器没有切换", "Could not change the display"))
            }
        }
    }

    LaunchedEffect(core, activeDisplay) { refresh() }
    LaunchedEffect(core) {
        if (!peer.isWindows()) return@LaunchedEffect
        val scale = withContext(Dispatchers.IO) {
            runCatching {
                NativeCore.json.decodeFromString(DisplayScaleResp.serializer(), NativeCore.sidecarGetDisplayScale(baseUrl, trustToken))
            }.getOrNull()
        }?.takeIf { it.ok } ?: return@LaunchedEffect
        onOptions { it.copy(dpiPercent = scale.percent) }
        if (scale.available.isNotEmpty()) scales = scale.available.filter { it in 100..250 }
    }

    snapshot?.takeIf { it.displays.isNotEmpty() }?.let { shown ->
        DisplayCards(shown, guest, core, switching, showAll, select,
            virtual = if (supportsVirtual && !guest && !options.displayMode.isVirtualMode()) ({ use(DisplayModeOption.SUPER_SCREEN) }) else null,
            useOwn = { display ->
                // In place of the virtual display, not beside it. "Both" stays a choice in the menu below.
                use(DisplayModeOption.PHYSICAL, display.id, then = {
                    // Windows may number the displays anew.
                    val now = snapshot
                    val same = now?.visibleDisplays?.let { all -> all.firstOrNull { it.id == display.id } ?: all.firstOrNull { it.name == display.name } }
                    if (same != null && same.id != now.active_display_id) select(same)
                })
            }) { display, enabled ->
            scope.launch {
                val done = call { NativeCore.coreSetDisplayEnabled(display.id, enabled) }
                if (done?.ok == true) {
                    delay(300)
                    refresh()
                } else notice(done?.error ?: words("显示器没有切换", "Could not change the display"))
            }
        }
    }
    val phone = deviceWord()
    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        // The picture can only take the shape of this device on the virtual display, and that one is
        // then the only display: the computer's own are dark until the session ends.
        if (supportsVirtual) Segments(listOf(words("适应$phone", "Fit $phone"), words("原始比例", "Original")), if (canFit && fitWindow) 0 else 1) {
            val wantFit = it == 0
            val previousFit = fitWindow
            onFitWindow(wantFit)
            if (wantFit) {
                use(DisplayModeOption.SUPER_SCREEN, fit = true, onFailure = { onFitWindow(previousFit) })
            } else if (options.displayMode.isVirtualMode()) {
                use(DisplayModeOption.PHYSICAL, target = physicalDisplay()?.id.orEmpty(), fit = false, onFailure = { onFitWindow(previousFit) })
            }
        }
        val small = androidx.compose.ui.platform.LocalConfiguration.current.smallestScreenWidthDp < 600
        Segments(StreamPreset.entries.map { it.title }, StreamPreset.entries.indexOf(options.preset)) { index ->
            val picked = StreamPreset.entries[index]
            if (picked == StreamPreset.CUSTOM) {
                val next = options.copy(preset = StreamPreset.CUSTOM)
                persist(next)
                onOptions { next }
            } else {
                val next = options.withPreset(picked, small)
                persist(next)
                onOptions { next }
                if (core && next.width == options.width && next.height == options.height && next.chroma444 == options.chroma444 && next.fps != options.fps) {
                    val safeTarget = if (next.displayMode.isVirtualMode()) "" else next.activeDisplayId
                    val dpi = if (next.displayMode.isVirtualMode()) next.dpiPercent else 0
                    scope.launch {
                        call { NativeCore.coreSetDisplay(next.displayMode.wireValue, safeTarget, next.width, next.height, next.fps, dpi) }
                    }
                }
            }
        }
        Column(Modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(6.dp)) {
            Text(words("帧率 (fps)", "Frame rate (fps)"), style = MaterialTheme.typography.bodyMedium, maxLines = 1)
            Segments(
                StreamQualityChoices.fpsOptions.map { "$it" },
                StreamQualityChoices.fpsOptions.indexOf(options.fps).coerceAtLeast(0)
            ) { index ->
                val nextFps = StreamQualityChoices.fpsOptions[index]
                val next = options.copy(preset = StreamPreset.CUSTOM, fps = nextFps)
                persist(next)
                onOptions { next }
                if (core) {
                    val size = if (next.displayMode.isVirtualMode()) {
                        fittedSize?.takeIf { fitWindow } ?: DesktopSize(next.width, next.height)
                    } else {
                        DesktopSize(next.width, next.height)
                    }
                    val safeTarget = if (next.displayMode.isVirtualMode()) "" else next.activeDisplayId
                    val dpi = if (next.displayMode.isVirtualMode()) next.dpiPercent else 0
                    scope.launch {
                        val done = call {
                            NativeCore.coreSetDisplay(next.displayMode.wireValue, safeTarget, size.width, size.height, nextFps, dpi)
                        }
                        if (done?.ok != true) {
                            notice(done?.error ?: words("帧率没有切换", "Could not change the frame rate"))
                        }
                    }
                }
            }
        }
        PanelMenu(
            words("码率", "Bitrate"),
            StreamQualityChoices.bitrateOptions.map { StreamQualityChoices.bitrateLabel(it) },
            StreamQualityChoices.bitrateOptions.indexOf(options.bitrateKbps).coerceAtLeast(0),
            value = StreamQualityChoices.bitrateLabel(options.bitrateKbps)
        ) { index ->
            val next = options.copy(preset = StreamPreset.CUSTOM, bitrateKbps = StreamQualityChoices.bitrateOptions[index])
            persist(next)
            onOptions { next }
        }
    }
    ValueSlider(words("缩放", "Zoom"), String.format(java.util.Locale.ROOT, "%.1f×", zoom)) { spoken ->
        BoxWithConstraints(Modifier.fillMaxWidth()) {
            if (maxWidth < 190.dp) {
                Column(Modifier.fillMaxWidth()) {
                    Slider(value = zoom.coerceIn(1f, 5f), onValueChange = setZoom, valueRange = 1f..5f, modifier = spoken.fillMaxWidth())
                    Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceEvenly) {
                        IconButton(onClick = { setZoom(1f) }) { Icon(Icons.Outlined.ZoomInMap, words("显示完整画面", "Show the whole picture"), Modifier.size(20.dp)) }
                        IconButton(onClick = fill) { Icon(Icons.Outlined.ZoomOutMap, words("填满", "Fill the screen"), Modifier.size(20.dp)) }
                    }
                }
            } else {
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(4.dp)) {
                    IconButton(onClick = { setZoom(1f) }) { Icon(Icons.Outlined.ZoomInMap, words("显示完整画面", "Show the whole picture"), Modifier.size(20.dp)) }
                    Slider(value = zoom.coerceIn(1f, 5f), onValueChange = setZoom, valueRange = 1f..5f, modifier = spoken.weight(1f))
                    IconButton(onClick = fill) { Icon(Icons.Outlined.ZoomOutMap, words("填满", "Fill the screen"), Modifier.size(20.dp)) }
                }
            }
        }
    }
    HorizontalDivider()
    Column(Modifier.fillMaxWidth()) {
        if (core) {
            val modes = DisplayModeOption.entries.filter {
                (!it.isVirtualMode() || supportsVirtual) && (it != DisplayModeOption.PHYSICAL_PRIVACY || supportsPrivacy)
            }
            if (modes.size > 1) {
                PanelMenu(words("使用的显示器", "Display to use"), modes.map { it.title }, modes.indexOf(options.displayMode)) { index ->
                    use(modes[index])
                }
            }
        }
        if (canFit && fitWindow) {
            val currentLimit = maxOf(options.width, options.height)
            val selectedIdx = FIT_LIMITS.indices.minByOrNull { kotlin.math.abs(FIT_LIMITS[it].first - currentLimit) } ?: 2
            val currentLabel = fittedSize?.let { "${it.width} × ${it.height}" } ?: "${currentLimit}p"
            PanelMenu(
                words("分辨率 / 文字大小", "Resolution & text size"),
                FIT_LIMITS.map { (lim, zh, en) -> "${words(zh, en)} · ${lim}p" },
                selectedIdx,
                value = currentLabel
            ) { index ->
                val lim = FIT_LIMITS[index].first
                onOptions {
                    it.copy(preset = StreamPreset.CUSTOM, width = lim, height = (lim * 9 / 16).coerceAtLeast(480))
                        .also(::persist)
                }
            }
        } else {
            PanelMenu(words("分辨率", "Resolution"), RESOLUTIONS.map { "${it.first} × ${it.second}" },
                RESOLUTIONS.indexOf(options.width to options.height), value = "${options.width} × ${options.height}") { index ->
                onOptions {
                    it.copy(preset = StreamPreset.CUSTOM, width = RESOLUTIONS[index].first, height = RESOLUTIONS[index].second)
                        .also(::persist)
                }
            }
        }
        if (peer.isWindows()) {
            PanelMenu(words("电脑上的文字大小", "Text size on the computer"), scales.map { "$it%" },
                scales.indexOf(options.dpiPercent), value = "${options.dpiPercent}%") { index ->
                val before = options.dpiPercent
                onOptions { it.copy(dpiPercent = scales[index]) }
                scope.launch {
                    val done = withContext(Dispatchers.IO) {
                        runCatching {
                            NativeCore.json.decodeFromString(DisplayScaleResp.serializer(),
                                NativeCore.sidecarSetDisplayScale(baseUrl, trustToken, scales[index]))
                        }.getOrNull()
                    }
                    if (done?.ok != true) {
                        onOptions { it.copy(dpiPercent = before) }
                        notice(done?.error ?: words("文字大小没有切换", "Could not change the text size"))
                    }
                }
            }
        }
        if (PictureFilter.available) {
            val reportFilter = LocalFilterAnchorReporter.current
            Column(Modifier.fillMaxWidth().onGloballyPositioned {
                reportFilter?.invoke(it)
                onAnchor("display.filter", it)
            }) {
                FilterRows()
            }
        }
        PanelMenu(
            words("边缘背景", "Edge backdrop"),
            StreamBackdrop.entries.map { it.title },
            StreamBackdrop.entries.indexOf(backdrop).coerceAtLeast(0),
            value = backdrop.title
        ) { index ->
            onBackdrop(StreamBackdrop.entries[index])
        }
        Row(Modifier.fillMaxWidth().heightIn(min = 48.dp), verticalAlignment = Alignment.CenterVertically) {
            val label = words("彩色文字更清楚", "Sharper colored text")
            Text(label, Modifier.weight(1f), style = MaterialTheme.typography.bodyMedium)
            Switch(options.chroma444, onCheckedChange = { on ->
                onOptions { it.copy(preset = StreamPreset.CUSTOM, chroma444 = on).also(::persist) }
            },
                modifier = Modifier.semantics { contentDescription = label })
        }
        TextButton(onClick = {
            scope.launch(Dispatchers.IO) { if (core) NativeCore.coreForceIdr() else NativeCore.streamRequestIdr() }
        }, modifier = Modifier.fillMaxWidth().heightIn(min = 48.dp),
            colors = ButtonDefaults.textButtonColors(contentColor = MaterialTheme.colorScheme.onSurface)) {
            Icon(Icons.Outlined.Refresh, null, Modifier.size(18.dp))
            Spacer(Modifier.width(8.dp))
            Text(words("刷新画面", "Refresh the picture"), style = MaterialTheme.typography.bodyMedium)
        }
    }
}

@Composable
private fun FilterRows() {
    val context = LocalContext.current
    val prefs = remember { context.getSharedPreferences("fastdesk_mobile", android.content.Context.MODE_PRIVATE) }
    val looks = PictureLook.entries
    PanelMenu(words("画面滤镜", "Display filter"), looks.map { it.title }, looks.indexOf(PictureFilter.look)) {
        PictureFilter.choose(prefs, look = looks[it])
    }
    if (PictureFilter.look != PictureLook.ORIGINAL) {
        val strength = PictureFilter.strength
        ValueSlider(words("滤镜强度", "Filter intensity"), "${(strength * 100).roundToInt()}%") { spoken ->
            Slider(value = strength, onValueChange = { PictureFilter.choose(prefs, strength = it) }, valueRange = 0.25f..1f, steps = 14,
                colors = SliderDefaults.colors(activeTickColor = Color.Transparent, inactiveTickColor = Color.Transparent), modifier = spoken)
        }
    }
}

@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun DisplayCards(
    snapshot: CoreDisplaysSnapshotResp, guest: Boolean, core: Boolean, switching: Boolean,
    showAll: (CoreDisplaysSnapshotResp) -> Unit, select: (RemoteDisplayInfo) -> Unit,
    virtual: (() -> Unit)?, useOwn: (RemoteDisplayInfo) -> Unit, enable: (RemoteDisplayInfo, Boolean) -> Unit
) {
    BoxWithConstraints(Modifier.fillMaxWidth().alpha(if (switching) .5f else 1f)) {
        val span = maxWidth
        Row(Modifier.horizontalScroll(rememberScrollState()).widthIn(min = span),
            horizontalArrangement = Arrangement.spacedBy(12.dp, Alignment.CenterHorizontally)) {
            snapshot.displays.forEach { display ->
                val active = display.id == snapshot.active_display_id
                val optional = core && snapshot.displays.size > 1 && !display.is_primary
                var menu by remember(display.id) { mutableStateOf(false) }
                Box(Modifier.alpha(if (display.enabled) 1f else .5f)) {
                    DisplayCard(if (display.is_virtual) Icons.Outlined.ScreenshotMonitor else Icons.Outlined.DesktopWindows,
                        display.name.ifBlank { display.id },
                        if (display.enabled) "${display.width} × ${display.height}" else words("已停用", "Off"), active,
                        Modifier.combinedClickable(enabled = !switching && display.id.isNotEmpty(), role = Role.Button,
                            onLongClick = if (optional) ({ menu = true }) else null) {
                            if (!display.enabled) {
                                if (core && !display.is_virtual) useOwn(display) else enable(display, true)
                            } else if (!active) select(display)
                        })
                    DropdownMenu(menu, onDismissRequest = { menu = false }) {
                        DropdownMenuItem(text = {
                            Text(if (display.enabled) words("停用这台显示器", "Turn this display off") else words("启用这台显示器", "Turn this display on"))
                        }, onClick = { menu = false; enable(display, !display.enabled) })
                    }
                }
            }
            if (virtual != null) Box(Modifier.alpha(.5f)) {
                DisplayCard(Icons.Outlined.ScreenshotMonitor, words("虚拟显示器", "Virtual"), words("已停用", "Off"), false,
                    Modifier.clickable(!switching, role = Role.Button, onClick = virtual))
            }
            val count = snapshot.visibleDisplays.size
            if (!guest && count > 1) DisplayCard(Icons.Outlined.GridView, words("全部", "All"),
                words("$count 台显示器", "$count displays"), false, Modifier.clickable(!switching, role = Role.Button) { showAll(snapshot) })
        }
    }
}

@Composable
private fun DisplayCard(icon: ImageVector, name: String, detail: String, active: Boolean, modifier: Modifier) {
    val scheme = MaterialTheme.colorScheme
    Column(Modifier.width((112 * LocalDensity.current.fontScale.coerceIn(1f, 1.7f)).dp).clip(Corner.medium).then(modifier).semantics(mergeDescendants = true) { selected = active },
        horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(4.dp)) {
        Box(Modifier.fillMaxWidth().height(60.dp).clip(Corner.medium).background(scheme.onSurface.copy(alpha = .08f))
            .then(if (active) Modifier.border(2.dp, scheme.primary, Corner.medium) else Modifier), contentAlignment = Alignment.Center) {
            Icon(icon, null, Modifier.size(26.dp))
        }
        // Latin and Chinese names take the same height, so that the sizes below them line up.
        val line = MaterialTheme.typography.labelMedium.copy(lineHeight = 18.sp,
            lineHeightStyle = LineHeightStyle(LineHeightStyle.Alignment.Center, LineHeightStyle.Trim.None))
        Text(name, style = line, maxLines = 1, overflow = TextOverflow.Ellipsis,
            fontWeight = if (active) FontWeight.SemiBold else FontWeight.Medium)
        FitText(detail, line, color = scheme.onSurfaceVariant)
    }
}
