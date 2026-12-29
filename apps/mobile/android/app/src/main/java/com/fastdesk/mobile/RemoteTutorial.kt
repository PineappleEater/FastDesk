package com.fastdesk.mobile

import androidx.activity.compose.BackHandler
import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.RepeatMode
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.PathMeasure
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import kotlin.math.atan2
import kotlin.math.cos
import kotlin.math.hypot
import kotlin.math.sin

internal object RemoteTutorialPrefs {
    const val KEY_COMPLETED = "remote.tutorial.completed"
}

private val TutorialCyan = Color(0xFF70C7FF)
private val TutorialAmber = Color(0xFFFFC257)
private val TutorialMint = Color(0xFF70E6AD)

private fun drawCurvedArrow(
    scope: androidx.compose.ui.graphics.drawscope.DrawScope,
    from: Offset,
    to: Offset,
    bend: Float,
    color: Color,
    progress: Float,
    pulse: Float
) {
    val dx = to.x - from.x
    val dy = to.y - from.y
    val len = hypot(dx, dy).coerceAtLeast(1f)
    val nx = -dy / len
    val ny = dx / len
    val ctrl = Offset((from.x + to.x) * 0.5f + nx * bend, (from.y + to.y) * 0.5f + ny * bend)

    val full = Path().apply {
        moveTo(from.x, from.y)
        quadraticTo(ctrl.x, ctrl.y, to.x, to.y)
    }
    val measure = PathMeasure()
    measure.setPath(full, false)
    val segment = Path()
    measure.getSegment(0f, measure.length * progress.coerceIn(0f, 1f), segment, true)

    scope.drawPath(segment, color.copy(alpha = 0.30f), style = Stroke(width = 7f * scope.density, cap = StrokeCap.Round, join = StrokeJoin.Round))
    scope.drawPath(segment, color, style = Stroke(width = 2.6f * scope.density, cap = StrokeCap.Round, join = StrokeJoin.Round))

    if (progress > 0.78f) {
        val alpha = ((progress - 0.78f) / 0.22f).coerceIn(0f, 1f)
        val angle = atan2(to.y - ctrl.y, to.x - ctrl.x)
        val spread = 0.52f
        val arm = 11f * scope.density
        val head = Path().apply {
            moveTo(to.x - arm * cos(angle - spread), to.y - arm * sin(angle - spread))
            lineTo(to.x, to.y)
            lineTo(to.x - arm * cos(angle + spread), to.y - arm * sin(angle + spread))
        }
        scope.drawPath(head, color.copy(alpha = alpha), style = Stroke(width = 2.6f * scope.density, cap = StrokeCap.Round, join = StrokeJoin.Round))
    }
    if (progress > 0.65f) {
        val r = (7f + pulse * 5f) * scope.density
        scope.drawCircle(color.copy(alpha = 0.85f - pulse * 0.5f), radius = r, center = to, style = Stroke(width = 1.8f * scope.density))
        scope.drawCircle(color, radius = 3f * scope.density, center = to)
    }
}

private fun drawSpotlight(
    scope: androidx.compose.ui.graphics.drawscope.DrawScope,
    rect: Rect,
    color: Color,
    cornerDp: Float = 12f
) {
    val d = scope.density
    val left = rect.left * d
    val top = rect.top * d
    val w = (rect.width * d).coerceAtLeast(8f)
    val h = (rect.height * d).coerceAtLeast(8f)
    val cr = CornerRadius(cornerDp * d, cornerDp * d)
    scope.drawRoundRect(color.copy(alpha = 0.14f), topLeft = Offset(left, top), size = Size(w, h), cornerRadius = cr)
    scope.drawRoundRect(color.copy(alpha = 0.86f), topLeft = Offset(left, top), size = Size(w, h), cornerRadius = cr, style = Stroke(width = 2f * d))
}

@Composable
internal fun RemoteTutorialDialog(onFinish: () -> Unit) {
    Dialog(
        onDismissRequest = onFinish,
        properties = DialogProperties(usePlatformDefaultWidth = false, decorFitsSystemWindows = false)
    ) {
        RemoteTutorialOverlay(liveDock = null, landscape = false, onFinish = onFinish)
    }
}

@Composable
internal fun RemoteTutorialOverlay(
    liveDock: DockLayout?,
    landscape: Boolean,
    onFinish: () -> Unit
) {
    BackHandler { onFinish() }
    val isTablet = LocalConfiguration.current.smallestScreenWidthDp >= 600
    var step by remember { mutableIntStateOf(0) }
    val totalSteps = 4
    var drawn by remember(step) { mutableStateOf(false) }
    LaunchedEffect(step) { drawn = true }
    val progress by animateFloatAsState(if (drawn) 1f else 0f, tween(480), label = "tutorial arrow")
    val infinite = rememberInfiniteTransition(label = "tutorial pulse")
    val pulse by infinite.animateFloat(0f, 1f, infiniteRepeatable(tween(1050, easing = LinearEasing), RepeatMode.Reverse), label = "ring pulse")
    val scrollDemo by infinite.animateFloat(-1f, 1f, infiniteRepeatable(tween(1250), RepeatMode.Reverse), label = "scroll demo")

    val (title, detail) = when (step) {
        0 -> if (liveDock != null && !landscape) {
            words("画面触控与触控板", "Direct touch & trackpad") to
                words(
                    "轻点屏幕点击，单指滑动滚页；切到横屏「全屏触控板」后，左上角是左键、左下角是右键，右侧边缘上下惯性滚动。",
                    "Tap to click and slide one finger to scroll. In landscape Full Trackpad mode, upper-left is left click, lower-left is right click, and the right bezel scrolls smoothly."
                )
        } else {
            words("横屏侧边键与惯性滚轮", "Edge mouse keys & scroll bezel") to
                words(
                    "横屏时左侧上半区是左键、下半区是右键，按下即触发；右侧边缘上下滑动就像电脑双指滚轮一样带惯性。",
                    "In landscape, upper-left bezel is left click and lower-left bezel is right click, firing on press. Slide the right bezel up and down with trackpad-style inertia."
                )
        }
        1 -> if (liveDock != null && !landscape) {
            words("底部快捷栏", "Quick control dock") to
                words(
                    "依次是：显示设置、旋转横屏、控制中心（切线路与麦克风）、操作模式（切换触控板）、键盘。",
                    "Display settings, rotate to landscape, Control Center (routes & mic), Input modes (trackpad), and Keyboard."
                )
        } else {
            words("悬浮球与快捷栏", "Floating orb & quick dock") to
                words(
                    "轻点悬浮球原地展开或收起五项功能栏；按住拖动会自动磁吸到任意边缘，避开挖孔与画面。",
                    "Tap the floating orb to expand or collapse the 5-button toolbar in place. Drag to snap magnetically to any edge without blocking the desktop."
                )
        }
        2 -> words("一键切换全部显示器", "All displays at a glance") to
            words(
                "多屏电脑点击边角「全部显示器」按钮即可看到真实排列比例并秒切；横屏时点击同一位置就能直接关闭。",
                "Tap the corner All Displays button to view the real monitor layout and switch instantly. In landscape, tap the same spot again to close."
            )
        else -> words("常用多指手势", "Essential gestures") to
            if (isTablet) {
                words("平板也支持外接键盘触控板与蓝牙鼠标悬停、滚轮和右键。", "Tablets also support hardware trackpad and Bluetooth mouse hover, scroll, and right click.")
            } else {
                words("随时可在「主页设置 → 通用 → 使用教程」重新打开本引导。", "Replay this guide anytime in Home Settings → General → Tutorial.")
            }
    }

    Box(
        Modifier
            .fillMaxSize()
            .background(
                if (liveDock != null) Brush.verticalGradient(listOf(Color.Black.copy(alpha = 0.64f), Color.Black.copy(alpha = 0.64f)))
                else Brush.linearGradient(listOf(Color(0xFF0F1724), Color(0xFF141F33)))
            )
    ) {
        if (liveDock != null) {
            LiveTutorialCanvas(liveDock, landscape, step, progress, pulse, scrollDemo)
        } else {
            PreviewTutorialStage(isTablet, step, progress, pulse, scrollDemo)
        }

        Column(
            Modifier
                .fillMaxSize()
                .displayCutoutPadding()
                .navigationBarsPadding()
                .padding(horizontal = 18.dp, vertical = 12.dp)
        ) {
            Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
                Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                    for (i in 0 until totalSteps) {
                        Box(
                            Modifier
                                .height(7.dp)
                                .width(if (i == step) 22.dp else 7.dp)
                                .clip(CircleShape)
                                .background(if (i == step) TutorialCyan else Color.White.copy(alpha = 0.28f))
                        )
                    }
                }
                Spacer(Modifier.weight(1f))
                Box(
                    Modifier
                        .clip(CircleShape)
                        .background(Color.White.copy(alpha = 0.16f))
                        .border(1.dp, Color.White.copy(alpha = 0.25f), CircleShape)
                        .clickable(role = Role.Button, onClick = onFinish)
                        .padding(horizontal = 16.dp, vertical = 9.dp)
                ) {
                    Text(words("跳过", "Skip"), color = Color.White, style = MaterialTheme.typography.labelLarge)
                }
            }

            Spacer(Modifier.weight(1f))

            if (step == 3) {
                GestureDemoGrid(Modifier.fillMaxWidth().padding(bottom = 12.dp))
            }

            Column(
                Modifier
                    .widthIn(max = 460.dp)
                    .align(Alignment.CenterHorizontally)
                    .clip(Corner.large)
                    .background(Color(0xEB1A2130))
                    .border(1.dp, Color.White.copy(alpha = 0.16f), Corner.large)
                    .padding(16.dp),
                verticalArrangement = Arrangement.spacedBy(10.dp)
            ) {
                Text(title, color = Color.White, style = MaterialTheme.typography.titleMedium, fontWeight = FontWeight.SemiBold)
                Text(detail, color = Color.White.copy(alpha = 0.86f), style = MaterialTheme.typography.bodyMedium)
                Row(Modifier.fillMaxWidth().padding(top = 2.dp), verticalAlignment = Alignment.CenterVertically) {
                    if (step > 0) {
                        Box(
                            Modifier
                                .clip(CircleShape)
                                .background(Color.White.copy(alpha = 0.14f))
                                .clickable(role = Role.Button) { step -= 1 }
                                .padding(horizontal = 18.dp, vertical = 10.dp)
                        ) {
                            Text(words("上一步", "Back"), color = Color.White, style = MaterialTheme.typography.labelLarge)
                        }
                    }
                    Spacer(Modifier.weight(1f))
                    Box(
                        Modifier
                            .clip(CircleShape)
                            .background(Color(0xFF85D1FF))
                            .clickable(role = Role.Button) {
                                if (step + 1 < totalSteps) step += 1 else onFinish()
                            }
                            .padding(horizontal = 22.dp, vertical = 10.dp)
                    ) {
                        Text(
                            if (step + 1 < totalSteps) words("下一步", "Next") else words("开始使用", "Get started"),
                            color = Color(0xFF0D1F3D),
                            style = MaterialTheme.typography.labelLarge,
                            fontWeight = FontWeight.SemiBold
                        )
                    }
                }
            }
        }
    }
}

@Composable
private fun LiveTutorialCanvas(
    dock: DockLayout,
    landscape: Boolean,
    step: Int,
    progress: Float,
    pulse: Float,
    scrollDemo: Float
) {
    val density = LocalDensity.current.density
    Canvas(Modifier.fillMaxSize()) {
        val w = size.width
        val h = size.height
        val cardTopY = (h - (if (landscape) 175f else 220f) * density).coerceAtLeast(140f * density)
        when (step) {
            0 -> if (landscape) {
                val bezelW = maxOf(44f, dock.leftBezel)
                val hDp = h / density
                val wDp = w / density
                val lTop = dock.leftKey ?: Rect(0f, 0f, bezelW, hDp * 0.5f)
                val lBot = dock.rightKey ?: Rect(0f, hDp * 0.5f, bezelW, hDp)
                val rStrip = dock.rightScroll ?: Rect(wDp - bezelW, 0f, wDp, hDp)
                drawSpotlight(this, lTop, TutorialCyan, 10f)
                drawSpotlight(this, lBot, TutorialAmber, 10f)
                drawSpotlight(this, rStrip, TutorialMint, 10f)
                drawCurvedArrow(this, Offset(minOf(w * 0.34f, (lTop.right + 70f) * density), maxOf(68f * density, lTop.center.y * density - 12f * density)), Offset((lTop.center.x + 6f) * density, lTop.center.y * density), -24f * density, TutorialCyan, progress, pulse)
                drawCurvedArrow(this, Offset(minOf(w * 0.34f, (lBot.right + 70f) * density), minOf(h * 0.62f, lBot.center.y * density - 20f * density)), Offset((lBot.center.x + 6f) * density, minOf(h - 32f * density, lBot.center.y * density)), 26f * density, TutorialAmber, progress, pulse)
                drawCurvedArrow(this, Offset(maxOf(w * 0.66f, (rStrip.left - 62f) * density), h * 0.42f), Offset((rStrip.center.x - 4f) * density, h * 0.46f), -26f * density, TutorialMint, progress, pulse)
                drawCircle(TutorialMint, radius = 5f * density, center = Offset(rStrip.center.x * density, h * 0.48f + scrollDemo * minOf(90f * density, h * 0.22f)))
            } else {
                drawSpotlight(this, Rect(dock.canvas.left + 16f, dock.canvas.top + 16f, dock.canvas.right - 16f, dock.canvas.bottom - 16f), TutorialCyan, 18f)
                drawCurvedArrow(this, Offset(w * 0.5f, cardTopY), Offset(w * 0.5f, dock.canvas.center.y * density), 48f * density, TutorialCyan, progress, pulse)
            }
            1 -> {
                val fold = dock.fold
                val bar = dock.bar
                if (fold != null) {
                    drawSpotlight(this, Rect(fold.left - 5f, fold.top - 5f, fold.right + 5f, fold.bottom + 5f), TutorialCyan, 27f)
                    drawCurvedArrow(this, Offset(w * 0.5f, cardTopY - 12f * density), Offset(fold.center.x * density, fold.center.y * density), if (fold.center.x * density < w * 0.5f) -56f * density else 56f * density, TutorialCyan, progress, pulse)
                } else if (bar != null) {
                    drawSpotlight(this, Rect(bar.left - 4f, bar.top - 4f, bar.right + 4f, bar.bottom + 4f), TutorialCyan, 28f)
                    drawCurvedArrow(this, Offset(w * 0.30f, cardTopY - 18f * density), Offset(bar.center.x * density, (bar.top - 4f) * density), -46f * density, TutorialCyan, progress, pulse)
                }
            }
            2 -> {
                val wDp = w / density
                val target = dock.allDisplays ?: Rect(wDp - 58f, 18f, wDp - 14f, 62f)
                drawSpotlight(this, Rect(target.left - 5f, target.top - 5f, target.right + 5f, target.bottom + 5f), TutorialAmber, 27f)
                val tipY = (target.center.y + if (target.center.y * density < h * 0.5f) 20f else -20f) * density
                drawCurvedArrow(this, Offset(w * 0.52f, minOf(cardTopY - 10f * density, h * 0.58f)), Offset(target.center.x * density, tipY), if (target.center.x * density > w * 0.5f) 58f * density else -58f * density, TutorialAmber, progress, pulse)
            }
        }
    }
}

@Composable
private fun PreviewTutorialStage(
    isTablet: Boolean,
    step: Int,
    progress: Float,
    pulse: Float,
    scrollDemo: Float
) {
    if (step >= 3) return
    BoxWithConstraints(Modifier.fillMaxSize().padding(top = 68.dp, bottom = 190.dp), contentAlignment = Alignment.Center) {
        val stageW = minOf(maxWidth - 32.dp, if (isTablet) 520.dp else 400.dp)
        val stageH = minOf(maxHeight.coerceAtLeast(170.dp), if (isTablet) 290.dp else 210.dp)
        val bezelDp = if (isTablet) 36f else 42f
        val d = LocalDensity.current.density
        Box(
            Modifier
                .size(stageW, stageH)
                .clip(RoundedCornerShape(if (isTablet) 22.dp else 28.dp))
                .background(Color(0xFF232936))
                .border(2.dp, Color.White.copy(alpha = 0.24f), RoundedCornerShape(if (isTablet) 22.dp else 28.dp))
        ) {
            Box(
                Modifier
                    .fillMaxSize()
                    .padding(horizontal = bezelDp.dp, vertical = 9.dp)
                    .clip(RoundedCornerShape(10.dp))
                    .background(Brush.linearGradient(listOf(Color(0xFF294775), Color(0xFF1F3357))))
            )
            Canvas(Modifier.fillMaxSize()) {
                val w = size.width / d
                val h = size.height / d
                val orb = Offset(bezelDp * 0.5f * d, 34f * d)
                val allBtn = Offset((w - bezelDp * 0.5f) * d, 34f * d)
                drawCircle(Color.White.copy(alpha = 0.20f), radius = 14f * d, center = orb)
                drawCircle(Color.White.copy(alpha = 0.20f), radius = 14f * d, center = allBtn)
                when (step) {
                    0 -> {
                        val lTop = Rect(4f, 6f, bezelDp - 2f, h * 0.5f - 2f)
                        val lBot = Rect(4f, h * 0.5f + 2f, bezelDp - 2f, h - 6f)
                        val rStrip = Rect(w - bezelDp + 2f, 6f, w - 4f, h - 6f)
                        drawSpotlight(this, lTop, TutorialCyan, 14f)
                        drawSpotlight(this, lBot, TutorialAmber, 14f)
                        drawSpotlight(this, rStrip, TutorialMint, 14f)
                        drawCurvedArrow(this, Offset(w * 0.34f * d, lTop.center.y * d), Offset((lTop.center.x + 6f) * d, lTop.center.y * d), -18f * d, TutorialCyan, progress, pulse)
                        drawCurvedArrow(this, Offset(w * 0.34f * d, lBot.center.y * d), Offset((lBot.center.x + 6f) * d, lBot.center.y * d), 18f * d, TutorialAmber, progress, pulse)
                        drawCurvedArrow(this, Offset(w * 0.66f * d, h * 0.5f * d), Offset((rStrip.center.x - 4f) * d, h * 0.5f * d), -20f * d, TutorialMint, progress, pulse)
                        drawCircle(TutorialMint, radius = 5f * d, center = Offset(rStrip.center.x * d, (h * 0.52f + scrollDemo * h * 0.25f) * d))
                    }
                    1 -> {
                        drawSpotlight(this, Rect(bezelDp * 0.5f - 18f, 16f, bezelDp * 0.5f + 18f, 52f), TutorialCyan, 18f)
                        drawCurvedArrow(this, Offset(w * 0.45f * d, h * 0.66f * d), Offset(orb.x + 12f * d, orb.y + 12f * d), -34f * d, TutorialCyan, progress, pulse)
                    }
                    2 -> {
                        drawSpotlight(this, Rect(w - bezelDp * 0.5f - 18f, 16f, w - bezelDp * 0.5f + 18f, 52f), TutorialAmber, 18f)
                        drawCurvedArrow(this, Offset(w * 0.55f * d, h * 0.68f * d), Offset(allBtn.x - 10f * d, allBtn.y + 12f * d), 34f * d, TutorialAmber, progress, pulse)
                    }
                }
            }
            if (step == 0) {
                TutorialTag(words("左键", "Left"), TutorialCyan, Modifier.align(Alignment.TopStart).padding(start = (bezelDp + 44f).dp, top = (stageH * 0.20f)))
                TutorialTag(words("右键", "Right"), TutorialAmber, Modifier.align(Alignment.BottomStart).padding(start = (bezelDp + 44f).dp, bottom = (stageH * 0.20f)))
                TutorialTag(words("惯性滚动", "Scroll"), TutorialMint, Modifier.align(Alignment.CenterEnd).padding(end = (bezelDp + 38f).dp))
            } else if (step == 1) {
                TutorialTag(words("轻点展开 / 拖动吸附", "Tap or drag to snap"), TutorialCyan, Modifier.align(Alignment.BottomCenter).padding(bottom = 26.dp))
            } else if (step == 2) {
                TutorialTag(words("打开 / 横屏同位置关闭", "Open / tap again to close"), TutorialAmber, Modifier.align(Alignment.BottomCenter).padding(bottom = 26.dp))
            }
        }
    }
}

@Composable
private fun TutorialTag(text: String, color: Color, modifier: Modifier = Modifier) {
    Text(
        text,
        color = Color.White,
        fontSize = 11.sp,
        fontWeight = FontWeight.SemiBold,
        modifier = modifier
            .clip(CircleShape)
            .background(Color(0xEB141E2E))
            .border(1.2.dp, color.copy(alpha = 0.8f), CircleShape)
            .padding(horizontal = 10.dp, vertical = 4.dp)
    )
}

@Composable
private fun GestureDemoGrid(modifier: Modifier = Modifier) {
    val items = listOf(
        Triple(Icons.Outlined.TouchApp, words("单击 / 双击按住拖动", "Tap / Double-tap hold"), words("选中文字或拖动窗口", "Select text or drag")),
        Triple(Icons.Outlined.Pinch, words("双指轻点 & 捏合", "Two-finger tap & pinch"), words("右键与缩放画面", "Right click & zoom")),
        Triple(Icons.Outlined.Keyboard, words("三指轻点", "Three-finger tap"), words("唤出或收起键盘", "Toggle keyboard")),
        Triple(Icons.Outlined.Swipe, words("三指滑动", "Three-finger swipe"), words("切换桌面或窗口", "Switch spaces & windows"))
    )
    Column(modifier.widthIn(max = 460.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
        items.chunked(2).forEach { row ->
            Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                row.forEach { (icon, title, sub) ->
                    Column(
                        Modifier
                            .weight(1f)
                            .clip(RoundedCornerShape(14.dp))
                            .background(Color.White.copy(alpha = 0.10f))
                            .border(1.dp, Color.White.copy(alpha = 0.14f), RoundedCornerShape(14.dp))
                            .padding(12.dp),
                        verticalArrangement = Arrangement.spacedBy(5.dp)
                    ) {
                        Icon(icon, null, tint = TutorialCyan, modifier = Modifier.size(20.dp))
                        Text(title, color = Color.White, style = MaterialTheme.typography.labelLarge, maxLines = 1, overflow = TextOverflow.Ellipsis)
                        Text(sub, color = Color.White.copy(alpha = 0.75f), style = MaterialTheme.typography.labelSmall, maxLines = 1, overflow = TextOverflow.Ellipsis)
                    }
                }
            }
        }
    }
}
