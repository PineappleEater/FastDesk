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
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.outlined.RotateRight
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
import androidx.compose.ui.graphics.vector.ImageVector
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
    const val KEY_COMPLETED = "remote.tutorial.v2.completed"
}

private val TutorialCyan = Color(0xFF70C7FF)
private val TutorialAmber = Color(0xFFFFC257)
private val TutorialMint = Color(0xFF70E6AD)
private val TutorialViolet = Color(0xFFB89EFF)
private val TutorialCoral = Color(0xFFFF8A7A)
private val TutorialCardBg = Color(0xF01A2130)
private val TutorialBtnFill = Color(0xFF85D1FF)
private val TutorialBtnInk = Color(0xFF0D1F3D)

private data class LiveTarget(
    val rect: Rect,
    val label: String,
    val color: Color,
    val cornerDp: Float,
    val slotOffset: Float = 0f,
    val showScrollDot: Boolean = false
)

private fun drawCurvedArrow(
    scope: androidx.compose.ui.graphics.drawscope.DrawScope,
    arrow: TutorialArrow,
    color: Color,
    progress: Float,
    pulse: Float
) {
    val d = scope.density
    val from = Offset(arrow.from.x * d, arrow.from.y * d)
    val to = Offset(arrow.to.x * d, arrow.to.y * d)
    val ctrlDp = arrow.controlPoint
    val ctrl = Offset(ctrlDp.x * d, ctrlDp.y * d)

    val full = Path().apply {
        moveTo(from.x, from.y)
        quadraticTo(ctrl.x, ctrl.y, to.x, to.y)
    }
    val measure = PathMeasure()
    measure.setPath(full, false)
    val segment = Path()
    measure.getSegment(0f, measure.length * progress.coerceIn(0f, 1f), segment, true)

    scope.drawPath(segment, color.copy(alpha = 0.30f), style = Stroke(width = 7f * d, cap = StrokeCap.Round, join = StrokeJoin.Round))
    scope.drawPath(segment, color, style = Stroke(width = 2.6f * d, cap = StrokeCap.Round, join = StrokeJoin.Round))

    if (progress > 0.78f) {
        val alpha = ((progress - 0.78f) / 0.22f).coerceIn(0f, 1f)
        val angle = atan2(to.y - ctrl.y, to.x - ctrl.x)
        val spread = 0.52f
        val arm = 10.5f * d
        val head = Path().apply {
            moveTo(to.x - arm * cos(angle - spread), to.y - arm * sin(angle - spread))
            lineTo(to.x, to.y)
            lineTo(to.x - arm * cos(angle + spread), to.y - arm * sin(angle + spread))
        }
        scope.drawPath(head, color.copy(alpha = alpha), style = Stroke(width = 2.6f * d, cap = StrokeCap.Round, join = StrokeJoin.Round))
    }
    if (progress > 0.65f) {
        val r = (6.5f + pulse * 4.5f) * d
        scope.drawCircle(color.copy(alpha = 0.85f - pulse * 0.5f), radius = r, center = to, style = Stroke(width = 1.8f * d))
        scope.drawCircle(color, radius = 2.75f * d, center = to)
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
    scope.drawRoundRect(color.copy(alpha = 0.16f), topLeft = Offset(left, top), size = Size(w, h), cornerRadius = cr)
    scope.drawRoundRect(color.copy(alpha = 0.92f), topLeft = Offset(left, top), size = Size(w, h), cornerRadius = cr, style = Stroke(width = 2f * d))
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
    val totalSteps = 7
    var drawn by remember(step) { mutableStateOf(false) }
    LaunchedEffect(step) { drawn = true }
    val progress by animateFloatAsState(if (drawn) 1f else 0f, tween(450), label = "tutorial arrow")
    val infinite = rememberInfiniteTransition(label = "tutorial pulse")
    val pulse by infinite.animateFloat(0f, 1f, infiniteRepeatable(tween(1050, easing = LinearEasing), RepeatMode.Reverse), label = "ring pulse")
    val scrollDemo by infinite.animateFloat(-1f, 1f, infiniteRepeatable(tween(1250), RepeatMode.Reverse), label = "scroll demo")

    if (liveDock != null) {
        LiveTutorialOverlay(
            dock = liveDock,
            landscape = landscape,
            isTablet = isTablet,
            step = step,
            totalSteps = totalSteps,
            progress = progress,
            pulse = pulse,
            scrollDemo = scrollDemo,
            onStep = { step = it },
            onFinish = onFinish
        )
    } else {
        PreviewTutorialOverlay(
            isTablet = isTablet,
            step = step,
            totalSteps = totalSteps,
            progress = progress,
            pulse = pulse,
            scrollDemo = scrollDemo,
            onStep = { step = it },
            onFinish = onFinish
        )
    }
}

@Composable
private fun LiveTutorialOverlay(
    dock: DockLayout,
    landscape: Boolean,
    isTablet: Boolean,
    step: Int,
    totalSteps: Int,
    progress: Float,
    pulse: Float,
    scrollDemo: Float,
    onStep: (Int) -> Unit,
    onFinish: () -> Unit
) {
    val density = LocalDensity.current
    val insets = WindowInsets.safeDrawing
    BoxWithConstraints(
        Modifier
            .fillMaxSize()
            .background(Color.Black.copy(alpha = 0.54f))
    ) {
        val wDp = maxWidth.value
        val hDp = maxHeight.value
        val safeTop = insets.getTop(density) / density.density
        val safeBottom = insets.getBottom(density) / density.density
        val safeLeft = insets.getLeft(density, androidx.compose.ui.unit.LayoutDirection.Ltr) / density.density
        val safeRight = insets.getRight(density, androidx.compose.ui.unit.LayoutDirection.Ltr) / density.density

        val targets = remember(dock, landscape, wDp, hDp, safeTop, safeRight, step) {
            liveTargets(dock, landscape, wDp, hDp, safeTop, safeRight, step)
        }
        val prefW = when {
            step == 6 && landscape -> minOf(640f, wDp - 40f)
            step == 6 -> minOf(460f, wDp - 28f)
            landscape -> minOf(392f, maxOf(252f, wDp * 0.45f))
            else -> minOf(410f, wDp - 30f)
        }
        val prefH = when {
            step == 6 && landscape -> minOf(322f, hDp - 68f)
            step == 6 -> minOf(560f, hDp - 104f)
            landscape -> minOf(if (step == 0 || step == 4 || step == 5) 278f else 238f, maxOf(195f, hDp * 0.72f))
            else -> minOf(if (step == 0 || step == 4 || step == 5) 316f else 264f, maxOf(206f, hDp * 0.39f))
        }
        val cardRect = TutorialCardLayout.place(
            width = wDp,
            height = hDp,
            safeTop = safeTop,
            safeBottom = safeBottom,
            safeLeading = safeLeft,
            safeTrailing = safeRight,
            landscape = landscape,
            avoid = targets.map { it.rect },
            preferredWidth = prefW,
            preferredHeight = prefH
        )
        val arrows = targets.map { TutorialCardLayout.arrowAnchor(cardRect, it.rect, it.slotOffset) }

        Canvas(Modifier.fillMaxSize()) {
            val d = density.density
            targets.forEach { t ->
                drawSpotlight(this, t.rect, t.color, t.cornerDp)
                if (t.showScrollDot) {
                    val span = minOf(84f, maxOf(20f, t.rect.height * 0.30f))
                    drawCircle(t.color, radius = 5f * d, center = Offset(t.rect.center.x * d, (t.rect.center.y + scrollDemo * span) * d))
                }
            }
            targets.zip(arrows).forEach { (t, a) ->
                drawCurvedArrow(this, a, t.color, progress, pulse)
            }
        }

        targets.zip(arrows).forEach { (t, a) ->
            val dist = hypot(a.to.x - a.from.x, a.to.y - a.from.y)
            val pillW = (t.label.length * 11f + 20f).coerceIn(54f, 108f)
            val pillRect = Rect(a.midpoint.x - pillW * 0.5f, a.midpoint.y - 12f, a.midpoint.x + pillW * 0.5f, a.midpoint.y + 12f)
            if (dist >= 64f && !cardRect.overlaps(pillRect) && !t.rect.overlaps(pillRect)) {
                Box(
                    Modifier
                        .offset(x = pillRect.left.dp, y = pillRect.top.dp)
                        .widthIn(min = 48.dp)
                ) {
                    TutorialTag(t.label, t.color)
                }
            }
        }

        TopBar(
            step = step,
            totalSteps = totalSteps,
            compact = landscape,
            onStep = onStep,
            onFinish = onFinish,
            modifier = Modifier
                .fillMaxWidth()
                .padding(
                    start = maxOf(16f, safeLeft + 10f).dp,
                    end = maxOf(16f, safeRight + 10f).dp,
                    top = maxOf(8f, safeTop + 4f).dp
                )
        )

        TutorialCard(
            step = step,
            totalSteps = totalSteps,
            isTablet = isTablet,
            compact = landscape,
            onStep = onStep,
            onFinish = onFinish,
            modifier = Modifier
                .offset(x = cardRect.left.dp, y = cardRect.top.dp)
                .size(cardRect.width.dp, cardRect.height.dp)
        )
    }
}

private fun liveTargets(
    dock: DockLayout,
    landscape: Boolean,
    w: Float,
    h: Float,
    safeTop: Float,
    safeRight: Float,
    step: Int
): List<LiveTarget> = when (step) {
    0 -> dock.barItemRect(3, landscape)?.let {
        listOf(LiveTarget(Rect(it.left - 3f, it.top - 3f, it.right + 3f, it.bottom + 3f), words("操作模式", "Input"), TutorialCyan, 14f))
    } ?: dock.fold?.let {
        listOf(LiveTarget(Rect(it.left - 5f, it.top - 5f, it.right + 5f, it.bottom + 5f), words("展开后选操作", "Open for Input"), TutorialCyan, 27f))
    } ?: emptyList()

    1 -> if (landscape) {
        val bezelW = maxOf(44f, dock.leftBezel)
        val lTop = dock.leftKey ?: Rect(0f, 0f, bezelW, h * 0.5f)
        val lBot = dock.rightKey ?: Rect(0f, h * 0.5f, bezelW, h)
        listOf(
            LiveTarget(lTop, words("左键", "Left"), TutorialCyan, 10f, slotOffset = -18f),
            LiveTarget(lBot, words("右键", "Right"), TutorialAmber, 10f, slotOffset = 18f)
        )
    } else {
        val stripH = minOf(58f, maxOf(42f, dock.canvas.height * 0.13f))
        val y = maxOf(dock.canvas.top + 12f, dock.canvas.bottom - stripH - 4f)
        val gap = 8f
        val halfW = maxOf(48f, (dock.canvas.width - 24f - gap) * 0.5f)
        listOf(
            LiveTarget(Rect(12f, y, 12f + halfW, y + stripH), words("左键", "Left"), TutorialCyan, 14f, slotOffset = -20f),
            LiveTarget(Rect(12f + halfW + gap, y, 12f + halfW * 2f + gap, y + stripH), words("右键", "Right"), TutorialAmber, 14f, slotOffset = 20f)
        )
    }

    2 -> if (landscape) {
        val bezelW = maxOf(44f, dock.rightBezel)
        val strip = dock.rightScroll ?: Rect(w - bezelW, 0f, w, h)
        listOf(LiveTarget(strip, words("惯性滚动", "Inertia scroll"), TutorialMint, 10f, showScrollDot = true))
    } else {
        val stripH = minOf(220f, maxOf(120f, dock.canvas.height * 0.36f))
        val x = maxOf(12f, dock.canvas.right - 42f)
        val y = maxOf(dock.canvas.top + 20f, dock.canvas.bottom - stripH - 12f)
        listOf(LiveTarget(Rect(x, y, x + 34f, y + stripH), words("惯性滚动", "Scroll"), TutorialMint, 14f, showScrollDot = true))
    }

    3 -> buildList {
        dock.fold?.let {
            add(LiveTarget(Rect(it.left - 5f, it.top - 5f, it.right + 5f, it.bottom + 5f), words("悬浮球", "Orb"), TutorialCyan, 27f, slotOffset = -12f))
        } ?: dock.bar?.let {
            add(LiveTarget(Rect(it.left - 4f, it.top - 4f, it.right + 4f, it.bottom + 4f), words("快捷栏", "Dock"), TutorialCyan, 28f))
        }
        val all = dock.allDisplays ?: Rect(maxOf(10f, w - maxOf(safeRight, 8f) - 46f), maxOf(safeTop, 8f) + 6f, maxOf(10f, w - maxOf(safeRight, 8f) - 2f), maxOf(safeTop, 8f) + 50f)
        add(LiveTarget(Rect(all.left - 5f, all.top - 5f, all.right + 5f, all.bottom + 5f), words("全部显示器", "Displays"), TutorialAmber, 27f, slotOffset = 12f))
    }

    4 -> dock.barItemRect(0, landscape)?.let {
        listOf(LiveTarget(Rect(it.left - 3f, it.top - 3f, it.right + 3f, it.bottom + 3f), words("显示与滤镜", "Display & filters"), TutorialViolet, 14f))
    } ?: dock.fold?.let {
        listOf(LiveTarget(Rect(it.left - 5f, it.top - 5f, it.right + 5f, it.bottom + 5f), words("显示设置", "Display"), TutorialViolet, 27f))
    } ?: emptyList()

    5 -> dock.barItemRect(2, landscape)?.let {
        listOf(LiveTarget(Rect(it.left - 3f, it.top - 3f, it.right + 3f, it.bottom + 3f), words("控制中心", "Control Center"), TutorialCoral, 24f))
    } ?: dock.fold?.let {
        listOf(LiveTarget(Rect(it.left - 5f, it.top - 5f, it.right + 5f, it.bottom + 5f), words("控制中心", "Controls"), TutorialCoral, 27f))
    } ?: emptyList()

    else -> emptyList()
}

@Composable
private fun PreviewTutorialOverlay(
    isTablet: Boolean,
    step: Int,
    totalSteps: Int,
    progress: Float,
    pulse: Float,
    scrollDemo: Float,
    onStep: (Int) -> Unit,
    onFinish: () -> Unit
) {
    BoxWithConstraints(
        Modifier
            .fillMaxSize()
            .background(Brush.linearGradient(listOf(Color(0xFF0F1724), Color(0xFF141F33))))
            .displayCutoutPadding()
            .navigationBarsPadding()
    ) {
        val wide = maxWidth > maxHeight
        val maxW = maxWidth
        val maxH = maxHeight
        Column(
            Modifier
                .fillMaxSize()
                .padding(horizontal = 16.dp, vertical = 10.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp)
        ) {
            TopBar(step = step, totalSteps = totalSteps, compact = wide, onStep = onStep, onFinish = onFinish)
            when {
                step == 6 -> Box(Modifier.fillMaxWidth().weight(1f), contentAlignment = Alignment.Center) {
                    TutorialCard(
                        step = step,
                        totalSteps = totalSteps,
                        isTablet = isTablet,
                        compact = wide,
                        onStep = onStep,
                        onFinish = onFinish,
                        modifier = Modifier
                            .widthIn(max = if (wide) 680.dp else 480.dp)
                            .heightIn(max = (maxH - 86.dp).coerceAtLeast(220.dp))
                            .fillMaxWidth()
                    )
                }
                wide -> Row(
                    Modifier.fillMaxWidth().weight(1f),
                    horizontalArrangement = Arrangement.spacedBy(16.dp),
                    verticalAlignment = Alignment.CenterVertically
                ) {
                    Box(Modifier.weight(1f).fillMaxHeight(), contentAlignment = Alignment.Center) {
                        PreviewTutorialStage(
                            isTablet = isTablet,
                            step = step,
                            progress = progress,
                            pulse = pulse,
                            scrollDemo = scrollDemo,
                            maxW = maxW * 0.50f,
                            maxH = (maxH - 86.dp).coerceAtLeast(160.dp)
                        )
                    }
                    TutorialCard(
                        step = step,
                        totalSteps = totalSteps,
                        isTablet = isTablet,
                        compact = true,
                        onStep = onStep,
                        onFinish = onFinish,
                        modifier = Modifier
                            .widthIn(max = minOf(400.dp, maxW * 0.44f))
                            .heightIn(max = (maxH - 86.dp).coerceAtLeast(210.dp))
                            .fillMaxWidth()
                    )
                }
                else -> Column(
                    Modifier.fillMaxWidth().weight(1f),
                    horizontalAlignment = Alignment.CenterHorizontally,
                    verticalArrangement = Arrangement.spacedBy(12.dp)
                ) {
                    PreviewTutorialStage(
                        isTablet = isTablet,
                        step = step,
                        progress = progress,
                        pulse = pulse,
                        scrollDemo = scrollDemo,
                        maxW = maxW - 36.dp,
                        maxH = (maxH * 0.34f).coerceAtLeast(165.dp)
                    )
                    TutorialCard(
                        step = step,
                        totalSteps = totalSteps,
                        isTablet = isTablet,
                        compact = false,
                        onStep = onStep,
                        onFinish = onFinish,
                        modifier = Modifier
                            .widthIn(max = 460.dp)
                            .weight(1f, fill = false)
                            .heightIn(max = (maxH * 0.52f).coerceAtLeast(220.dp))
                            .fillMaxWidth()
                    )
                    Spacer(Modifier.weight(0.2f))
                }
            }
        }
    }
}

@Composable
private fun TopBar(
    step: Int,
    totalSteps: Int,
    compact: Boolean,
    onStep: (Int) -> Unit,
    onFinish: () -> Unit,
    modifier: Modifier = Modifier
) {
    Row(modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
        Row(horizontalArrangement = Arrangement.spacedBy(5.dp), verticalAlignment = Alignment.CenterVertically) {
            for (i in 0 until totalSteps) {
                Box(
                    Modifier
                        .clickable(role = Role.Button) { onStep(i) }
                        .padding(vertical = 8.dp)
                ) {
                    Box(
                        Modifier
                            .height(7.dp)
                            .width(if (i == step) 20.dp else 7.dp)
                            .clip(CircleShape)
                            .background(if (i == step) TutorialCyan else Color.White.opacity(0.28f))
                    )
                }
            }
            Text(
                "${step + 1} / $totalSteps",
                color = Color.White.copy(alpha = 0.78f),
                fontSize = 12.sp,
                fontWeight = FontWeight.SemiBold,
                modifier = Modifier.padding(start = 4.dp)
            )
        }
        Spacer(Modifier.weight(1f))
        Box(
            Modifier
                .clip(CircleShape)
                .background(Color.White.copy(alpha = 0.16f))
                .border(1.dp, Color.White.copy(alpha = 0.26f), CircleShape)
                .clickable(role = Role.Button, onClick = onFinish)
                .padding(horizontal = if (compact) 14.dp else 16.dp, vertical = if (compact) 7.dp else 9.dp)
        ) {
            Text(words("跳过", "Skip"), color = Color.White, style = MaterialTheme.typography.labelLarge)
        }
    }
}

private fun Color.opacity(alpha: Float): Color = copy(alpha = alpha)

@Composable
private fun TutorialCard(
    step: Int,
    totalSteps: Int,
    isTablet: Boolean,
    compact: Boolean,
    onStep: (Int) -> Unit,
    onFinish: () -> Unit,
    modifier: Modifier = Modifier
) {
    val (title, detail) = stepCopy(step, isTablet)
    Column(
        modifier
            .clip(Corner.large)
            .background(TutorialCardBg)
            .border(1.dp, Color.White.copy(alpha = 0.18f), Corner.large)
            .padding(if (compact) 12.dp else 15.dp),
        verticalArrangement = Arrangement.spacedBy(if (compact) 7.dp else 9.dp)
    ) {
        Text(
            title,
            color = Color.White,
            style = if (compact) MaterialTheme.typography.titleSmall else MaterialTheme.typography.titleMedium,
            fontWeight = FontWeight.SemiBold,
            maxLines = 2
        )
        Column(
            Modifier
                .weight(1f, fill = true)
                .fillMaxWidth()
                .verticalScroll(rememberScrollState()),
            verticalArrangement = Arrangement.spacedBy(if (compact) 7.dp else 9.dp)
        ) {
            Text(
                detail,
                color = Color.White.copy(alpha = 0.86f),
                style = if (compact) MaterialTheme.typography.bodySmall else MaterialTheme.typography.bodyMedium
            )
            when (step) {
                0 -> InputModesStrip(compact)
                1 -> Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                    MiniBadge(Icons.Outlined.TouchApp, words("左上角 = 左键", "Upper-left = Left"), TutorialCyan, compact, Modifier.weight(1f))
                    MiniBadge(Icons.Outlined.Mouse, words("左下角 = 右键", "Lower-left = Right"), TutorialAmber, compact, Modifier.weight(1f))
                }
                2 -> Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                    MiniBadge(Icons.Outlined.SwipeVertical, words("120 Hz 惯性", "120 Hz inertia"), TutorialMint, compact, Modifier.weight(1f))
                    MiniBadge(Icons.Outlined.SwapVert, words("连滑加速 · 轻触停", "Flick boost"), TutorialMint, compact, Modifier.weight(1f))
                }
                4 -> DisplayFiltersStrip(compact)
                5 -> ControlCenterStrip(compact)
                6 -> GestureCardsGrid(isTablet, compact)
            }
        }
        Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
            if (step > 0) {
                Box(
                    Modifier
                        .clip(CircleShape)
                        .background(Color.White.copy(alpha = 0.14f))
                        .clickable(role = Role.Button) { onStep(step - 1) }
                        .padding(horizontal = if (compact) 14.dp else 16.dp, vertical = if (compact) 7.dp else 9.dp)
                ) {
                    Text(words("上一步", "Back"), color = Color.White, style = MaterialTheme.typography.labelLarge)
                }
            }
            Spacer(Modifier.weight(1f))
            Box(
                Modifier
                    .clip(CircleShape)
                    .background(TutorialBtnFill)
                    .clickable(role = Role.Button) { if (step + 1 < totalSteps) onStep(step + 1) else onFinish() }
                    .padding(horizontal = if (compact) 16.dp else 20.dp, vertical = if (compact) 7.dp else 9.dp)
            ) {
                Text(
                    if (step + 1 < totalSteps) words("下一步", "Next") else words("开始使用", "Get started"),
                    color = TutorialBtnInk,
                    style = MaterialTheme.typography.labelLarge,
                    fontWeight = FontWeight.SemiBold
                )
            }
        }
    }
}

private fun stepCopy(step: Int, isTablet: Boolean): Pair<String, String> = when (step) {
    0 -> words("三种操作模式", "Three input modes") to
        words(
            "在底部/侧边栏点击「操作」随时切换。也可调整指针速度、滚动速度、跟随鼠标。",
            "Open Input in the dock to switch anytime. You can also tune pointer/scroll speed and mouse follow."
        )
    1 -> words("左键与右键位置", "Left & right mouse keys") to
        words(
            "横屏触控板/全屏触控板下，左侧上半区是左键、下半区是右键，按下即触发并有柔光震动；竖屏触控板底部左右键轻点单击、停住 0.19s 震动按住拖动。",
            "In landscape trackpad modes, upper-left bezel is left click and lower-left bezel is right click, firing on press with gentle glow & haptics. In portrait trackpad, tap bottom keys to click or rest 0.19s to hold & drag."
        )
    2 -> words("右侧边缘惯性滚轮", "Right-edge inertia scroll") to
        words(
            "在全屏触控板或横屏右侧黑边上下滑动，模拟电脑双指滚轮 120 Hz 顺滑惯性滚动；连续快滑自动加速，轻触即停。",
            "Slide vertically on the right edge for 120 Hz laptop-style inertia scrolling. Consecutive flicks accelerate naturally; tap gently to stop."
        )
    3 -> words("悬浮球、快捷栏与多屏", "Floating orb, dock & All Displays") to
        words(
            "横屏轻点悬浮球原地展开/收起五项功能栏，按住拖动自动磁吸边缘并避开挖孔；点击边角「全部显示器」查看真实比例排列并秒切，横屏同位置再点即可关闭。",
            "Tap the landscape orb to expand or collapse the 5-button bar in place, or drag it to snap magnetically while dodging the cutout. Tap All Displays for real monitor proportions and instant switching; tap the same spot in landscape to close."
        )
    4 -> words("显示设置、画面滤镜与背景", "Display, filters & edge backdrop") to
        words(
            "在「显示」面板可切换「适应手机 / 原始比例」、独立帧率与码率、4:4:4 清晰彩字、本机 6 种画面滤镜（不影响电脑原屏）及边缘纯黑/灰色背景。",
            "In Display, choose Fit phone or Original, independent FPS & Bitrate, sharper 4:4:4 text, 6 local device-side filters (computer screen unaffected), and Gray or Black edge backdrop."
        )
    5 -> words("控制中心与远控工具", "Control Center & tools") to
        words(
            "点击中央「控制中心」可即时切换线路、接管电脑麦克风（切出后台自动暂停并归还）、开启防窥屏、锁屏解锁及使用文件（含相册）、终端和剪贴板。",
            "Open Control Center to switch routes, take over the computer mic (auto-pauses & restores in background), toggle privacy screen, lock/unlock, and use Files (incl. Photos), Terminal, and Clipboard."
        )
    else -> words("完整手势速查", "Complete gestures") to
        if (isTablet) {
            words(
                "平板支持外接键盘触控板与蓝牙鼠标悬停、滚轮和右键；可从「操作 → 使用教程」或「主页设置 → 通用 → 使用教程」重看。",
                "Tablets support hardware trackpad & Bluetooth mouse hover, scroll, and right click. Replay anytime in Input → Tutorial or Home Settings → General → Tutorial."
            )
        } else {
            words(
                "随时可在「操作 → 使用教程」或「主页设置 → 通用 → 使用教程」重新打开本引导。",
                "Replay this guide anytime in Input → Tutorial or Home Settings → General → Tutorial."
            )
        }
}

@Composable
private fun InputModesStrip(compact: Boolean) {
    val items = listOf(
        Triple(Icons.Outlined.TouchApp, words("直接触控", "Direct"), words("点哪点哪", "Tap to click")),
        Triple(Icons.Outlined.Mouse, words("触控板", "Trackpad"), words("下/侧控鼠", "Laptop pad")),
        Triple(Icons.Outlined.SwipeVertical, words("全屏触控板", "Full pad"), words("侧边滚轮", "Edge scroll"))
    )
    Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(6.dp)) {
        items.forEach { (icon, title, sub) ->
            Column(
                Modifier
                    .weight(1f)
                    .clip(RoundedCornerShape(10.dp))
                    .background(Color.White.copy(alpha = 0.09f))
                    .border(1.dp, TutorialCyan.copy(alpha = 0.28f), RoundedCornerShape(10.dp))
                    .padding(if (compact) 7.dp else 8.dp),
                verticalArrangement = Arrangement.spacedBy(3.dp)
            ) {
                Icon(icon, null, tint = TutorialCyan, modifier = Modifier.size(if (compact) 14.dp else 16.dp))
                Text(title, color = Color.White, fontSize = if (compact) 10.sp else 11.sp, fontWeight = FontWeight.SemiBold, maxLines = 1, overflow = TextOverflow.Ellipsis)
                Text(sub, color = Color.White.copy(alpha = 0.72f), fontSize = if (compact) 9.sp else 10.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
            }
        }
    }
}

@Composable
private fun DisplayFiltersStrip(compact: Boolean) {
    val filters = listOf(
        words("原画", "Orig") to Color(0xFFD8D8D8),
        words("锐化", "Sharp") to TutorialCyan,
        words("暖色", "Warm") to TutorialAmber,
        words("深色", "Dark") to Color(0xFF5C6B8F),
        words("鲜艳", "Vivid") to TutorialCoral,
        words("单色", "Mono") to Color(0xFF858585)
    )
    Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
        Row(
            Modifier.fillMaxWidth().horizontalScroll(rememberScrollState()),
            horizontalArrangement = Arrangement.spacedBy(5.dp)
        ) {
            filters.forEach { (name, tint) ->
                Row(
                    Modifier
                        .clip(CircleShape)
                        .background(Color.White.copy(alpha = 0.10f))
                        .border(1.dp, tint.copy(alpha = 0.55f), CircleShape)
                        .padding(horizontal = 7.dp, vertical = 4.dp),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(4.dp)
                ) {
                    Box(Modifier.size(7.dp).clip(CircleShape).background(tint))
                    Text(name, color = Color.White, fontSize = if (compact) 10.sp else 11.sp, fontWeight = FontWeight.SemiBold)
                }
            }
        }
        Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(5.dp)) {
            MiniBadge(Icons.Outlined.Brightness6, words("背景：灰色 / 纯黑", "Backdrop: Gray/Black"), TutorialViolet, compact, Modifier.weight(1f))
            MiniBadge(Icons.Outlined.HighQuality, "30/60/120/144 fps", TutorialCyan, compact, Modifier.weight(1f))
        }
        Text(
            words("滤镜强度 25%–100% · 支持自定义码率与 4:4:4 彩字", "Filter strength 25%–100% · Custom bitrate & 4:4:4 text"),
            color = Color.White.copy(alpha = 0.70f),
            fontSize = if (compact) 9.5.sp else 10.5.sp,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis
        )
    }
}

@Composable
private fun ControlCenterStrip(compact: Boolean) {
    val rows = listOf(
        listOf(
            Triple(Icons.Outlined.Lan, words("自动 / 直连 / 中继", "Auto / Direct / Relay"), TutorialCyan),
            Triple(Icons.Outlined.Mic, words("远程麦克风", "Remote mic"), TutorialCoral)
        ),
        listOf(
            Triple(Icons.Outlined.VisibilityOff, words("防窥 / 锁屏解锁", "Privacy / Lock"), TutorialAmber),
            Triple(Icons.Outlined.Folder, words("文件 · 终端 · 剪贴板", "Files · Term · Clip"), TutorialMint)
        )
    )
    Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
        rows.forEach { pair ->
            Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                pair.forEach { (icon, text, tint) ->
                    MiniBadge(icon, text, tint, compact, Modifier.weight(1f))
                }
            }
        }
    }
}

private data class GestureCardSpec(val icon: ImageVector, val title: String, val sub: String, val tint: Color)

@Composable
private fun GestureCardsGrid(isTablet: Boolean, compact: Boolean) {
    val items = listOf(
        GestureCardSpec(Icons.Outlined.TouchApp, words("单击 / 双击 / 长按", "Tap / Double / Hold"), words("点击与双击；直接触控长按右键", "Click, double-click; hold right-click"), TutorialCyan),
        GestureCardSpec(Icons.Outlined.Gesture, words("双击按住拖动", "Double-tap hold drag"), words("点一下再按住震动，拖窗口或选字", "Tap then hold w/ haptic to drag"), TutorialAmber),
        GestureCardSpec(Icons.Outlined.Swipe, words("双指轻点 & 滑动", "2-finger tap & scroll"), words("双指轻点右键，双指滑动滚页", "Right click & smooth scroll"), TutorialMint),
        GestureCardSpec(Icons.Outlined.Pinch, words("双指捏合缩放", "2-finger pinch zoom"), words("捏合放大画面，放大后双指平移", "Pinch to zoom, drag to pan"), TutorialViolet),
        GestureCardSpec(Icons.Outlined.Keyboard, words("三指轻点", "3-finger tap"), words("随时呼出或收起系统键盘", "Toggle keyboard anytime"), TutorialCoral),
        GestureCardSpec(
            Icons.Outlined.GridView,
            words("三指滑动（任意处）", "3-finger swipe"),
            words(
                if (isTablet) "上滑多任务；Mac 切桌面 / Win 切窗口" else "上滑多任务；Mac 桌面 / Win 窗口 / 四指切桌面",
                "Up overview; spaces & windows"
            ),
            TutorialCyan
        )
    )
    val cols = if (compact) 3 else 2
    Column(verticalArrangement = Arrangement.spacedBy(if (compact) 7.dp else 8.dp)) {
        items.chunked(cols).forEach { row ->
            Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(if (compact) 7.dp else 8.dp)) {
                row.forEach { spec ->
                    Column(
                        Modifier
                            .weight(1f)
                            .clip(RoundedCornerShape(11.dp))
                            .background(Color.White.copy(alpha = 0.09f))
                            .border(1.dp, spec.tint.copy(alpha = 0.28f), RoundedCornerShape(11.dp))
                            .padding(if (compact) 8.dp else 10.dp),
                        verticalArrangement = Arrangement.spacedBy(4.dp)
                    ) {
                        Icon(spec.icon, null, tint = spec.tint, modifier = Modifier.size(if (compact) 16.dp else 18.dp))
                        Text(spec.title, color = Color.White, fontSize = if (compact) 10.sp else 11.sp, fontWeight = FontWeight.SemiBold, maxLines = 1, overflow = TextOverflow.Ellipsis)
                        Text(spec.sub, color = Color.White.copy(alpha = 0.74f), fontSize = if (compact) 9.sp else 10.sp, maxLines = 2, overflow = TextOverflow.Ellipsis)
                    }
                }
            }
        }
    }
}

@Composable
private fun MiniBadge(icon: ImageVector, text: String, tint: Color, compact: Boolean, modifier: Modifier = Modifier) {
    Row(
        modifier
            .clip(RoundedCornerShape(9.dp))
            .background(Color.White.copy(alpha = 0.09f))
            .border(1.dp, tint.copy(alpha = 0.32f), RoundedCornerShape(9.dp))
            .padding(horizontal = 8.dp, vertical = if (compact) 5.dp else 6.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(5.dp)
    ) {
        Icon(icon, null, tint = tint, modifier = Modifier.size(if (compact) 12.dp else 13.dp))
        Text(text, color = Color.White.copy(alpha = 0.92f), fontSize = if (compact) 10.sp else 11.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
    }
}

@Composable
private fun PreviewTutorialStage(
    isTablet: Boolean,
    step: Int,
    progress: Float,
    pulse: Float,
    scrollDemo: Float,
    maxW: androidx.compose.ui.unit.Dp,
    maxH: androidx.compose.ui.unit.Dp
) {
    val stageW = minOf(maxW, if (isTablet) 480.dp else 396.dp)
    val stageH = minOf(maxH, stageW * 0.56f)
    val bezelDp = (stageW.value * 0.11f).coerceIn(32f, 42f)
    val d = LocalDensity.current.density
    val w = stageW.value
    val h = stageH.value
    val dockLeft = w * 0.24f
    val dockW = w * 0.52f
    val dockTop = h - 34f
    val slotW = (dockW - 8f) / 5f

    Box(
        Modifier
            .size(stageW, stageH)
            .clip(RoundedCornerShape(if (isTablet) 20.dp else 26.dp))
            .background(Color(0xFF232936))
            .border(2.dp, Color.White.copy(alpha = 0.24f), RoundedCornerShape(if (isTablet) 20.dp else 26.dp))
    ) {
        Box(
            Modifier
                .fillMaxSize()
                .padding(horizontal = bezelDp.dp, vertical = 9.dp)
                .clip(RoundedCornerShape(9.dp))
                .background(
                    if (step == 4) {
                        Brush.horizontalGradient(listOf(Color(0xFF294775), Color(0xFF6B4D38), Color(0xFF333338)))
                    } else {
                        Brush.linearGradient(listOf(Color(0xFF294775), Color(0xFF1F3357)))
                    }
                )
        )
        if (step == 0 || step == 4 || step == 5) {
            Row(
                Modifier
                    .offset(x = dockLeft.dp, y = dockTop.dp)
                    .size(dockW.dp, 24.dp)
                    .clip(CircleShape)
                    .background(Color.Black.copy(alpha = 0.55f))
                    .border(1.dp, Color.White.copy(alpha = 0.20f), CircleShape)
                    .padding(horizontal = 4.dp),
                verticalAlignment = Alignment.CenterVertically
            ) {
                listOf(
                    Icons.Outlined.DesktopWindows,
                    Icons.AutoMirrored.Outlined.RotateRight,
                    Icons.Outlined.Tune,
                    Icons.Outlined.TouchApp,
                    Icons.Outlined.Keyboard
                ).forEachIndexed { idx, icon ->
                    val active = (step == 4 && idx == 0) || (step == 5 && idx == 2) || (step == 0 && idx == 3)
                    Box(Modifier.weight(1f), contentAlignment = Alignment.Center) {
                        Icon(icon, null, tint = if (active) TutorialCyan else Color.White.copy(alpha = 0.75f), modifier = Modifier.size(12.dp))
                    }
                }
            }
        }
        Canvas(Modifier.fillMaxSize()) {
            val orb = Offset(bezelDp * 0.5f, 30f)
            val allBtn = Offset(w - bezelDp * 0.5f, 30f)
            drawCircle(Color.White.copy(alpha = 0.20f), radius = 12f * d, center = Offset(orb.x * d, orb.y * d))
            drawCircle(Color.White.copy(alpha = 0.20f), radius = 12f * d, center = Offset(allBtn.x * d, allBtn.y * d))
            when (step) {
                0 -> {
                    val slot = Rect(dockLeft + 4f + slotW * 3f, dockTop, dockLeft + 4f + slotW * 4f, dockTop + 24f)
                    drawSpotlight(this, slot, TutorialCyan, 10f)
                    drawCurvedArrow(this, TutorialArrow(Offset(w * 0.5f, h * 0.58f), Offset(slot.center.x, slot.top - 3f), 18f), TutorialCyan, progress, pulse)
                }
                1 -> {
                    val lTop = Rect(4f, 6f, bezelDp - 2f, h * 0.5f - 2f)
                    val lBot = Rect(4f, h * 0.5f + 2f, bezelDp - 2f, h - 6f)
                    drawSpotlight(this, lTop, TutorialCyan, 12f)
                    drawSpotlight(this, lBot, TutorialAmber, 12f)
                    drawCurvedArrow(this, TutorialArrow(Offset(w * 0.34f, lTop.center.y), Offset(lTop.right + 2f, lTop.center.y), -16f), TutorialCyan, progress, pulse)
                    drawCurvedArrow(this, TutorialArrow(Offset(w * 0.34f, lBot.center.y), Offset(lBot.right + 2f, lBot.center.y), 16f), TutorialAmber, progress, pulse)
                }
                2 -> {
                    val rStrip = Rect(w - bezelDp + 2f, 6f, w - 4f, h - 6f)
                    drawSpotlight(this, rStrip, TutorialMint, 12f)
                    drawCurvedArrow(this, TutorialArrow(Offset(w * 0.70f, h * 0.50f), Offset(rStrip.left - 2f, h * 0.50f), -18f), TutorialMint, progress, pulse)
                    drawCircle(TutorialMint, radius = 4.5f * d, center = Offset(rStrip.center.x * d, (h * 0.50f + scrollDemo * h * 0.24f) * d))
                }
                3 -> {
                    drawSpotlight(this, Rect(orb.x - 16f, orb.y - 16f, orb.x + 16f, orb.y + 16f), TutorialCyan, 16f)
                    drawSpotlight(this, Rect(allBtn.x - 16f, allBtn.y - 16f, allBtn.x + 16f, allBtn.y + 16f), TutorialAmber, 16f)
                    drawCurvedArrow(this, TutorialArrow(Offset(w * 0.36f, h * 0.72f), Offset(orb.x + 12f, orb.y + 12f), -26f), TutorialCyan, progress, pulse)
                    drawCurvedArrow(this, TutorialArrow(Offset(w * 0.64f, h * 0.72f), Offset(allBtn.x - 12f, allBtn.y + 12f), 26f), TutorialAmber, progress, pulse)
                }
                4 -> {
                    val slot = Rect(dockLeft + 4f, dockTop, dockLeft + 4f + slotW, dockTop + 24f)
                    drawSpotlight(this, slot, TutorialViolet, 10f)
                    drawCurvedArrow(this, TutorialArrow(Offset(w * 0.44f, h * 0.58f), Offset(slot.center.x, slot.top - 3f), -18f), TutorialViolet, progress, pulse)
                }
                5 -> {
                    val slot = Rect(dockLeft + 4f + slotW * 2f, dockTop, dockLeft + 4f + slotW * 3f, dockTop + 24f)
                    drawSpotlight(this, slot, TutorialCoral, 10f)
                    drawCurvedArrow(this, TutorialArrow(Offset(w * 0.50f, h * 0.56f), Offset(slot.center.x, slot.top - 3f), 16f), TutorialCoral, progress, pulse)
                }
            }
        }
        when (step) {
            1 -> {
                TutorialTag(words("左键", "Left"), TutorialCyan, Modifier.align(Alignment.TopStart).padding(start = (w * 0.36f).dp, top = (h * 0.20f).dp))
                TutorialTag(words("右键", "Right"), TutorialAmber, Modifier.align(Alignment.BottomStart).padding(start = (w * 0.36f).dp, bottom = (h * 0.20f).dp))
            }
            2 -> TutorialTag(words("惯性滚动", "Scroll"), TutorialMint, Modifier.align(Alignment.CenterEnd).padding(end = (w * 0.32f).dp))
            3 -> TutorialTag(words("悬浮球 / 多屏切换", "Orb / All Displays"), TutorialCyan, Modifier.align(Alignment.BottomCenter).padding(bottom = 14.dp))
        }
    }
}

@Composable
private fun TutorialTag(text: String, color: Color, modifier: Modifier = Modifier) {
    Text(
        text,
        color = Color.White,
        fontSize = 10.5.sp,
        fontWeight = FontWeight.SemiBold,
        maxLines = 1,
        modifier = modifier
            .clip(CircleShape)
            .background(Color(0xF0141E2E))
            .border(1.2.dp, color.copy(alpha = 0.84f), CircleShape)
            .padding(horizontal = 9.dp, vertical = 4.dp)
    )
}
