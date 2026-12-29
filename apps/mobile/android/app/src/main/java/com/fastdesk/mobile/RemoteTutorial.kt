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
import androidx.compose.ui.geometry.RoundRect
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.PathFillType
import androidx.compose.ui.graphics.PathMeasure
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.layout.LayoutCoordinates
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import kotlinx.coroutines.delay
import kotlin.math.abs
import kotlin.math.atan2
import kotlin.math.cos
import kotlin.math.sin

internal object RemoteTutorialPrefs {
    const val KEY_COMPLETED = "remote.tutorial.v5.completed"
}

/** Live observable state & interaction tokens wired from StreamScreen so the interactive
 * walkthrough advances automatically when the user performs each real action. */
internal data class TutorialLiveContext(
    val panel: StreamPanel?,
    val touchMode: TouchControlMode,
    val backdrop: StreamBackdrop,
    val fps: Int,
    val preset: StreamPreset,
    val bitrateKbps: Int,
    val fitWindow: Boolean,
    val dockFolded: Boolean,
    val orbFractionKey: String,
    val showingOverview: Boolean,
    val zoom: Float,
    val leftClickToken: Int,
    val rightClickToken: Int,
    val scrollToken: Int,
    val filterToken: Int,
    val keyboardToken: Int,
    val measuredFrames: Map<String, Rect> = emptyMap()
)

private enum class TutorialStep {
    WELCOME,
    OPEN_INPUT,
    SWITCH_INPUT_MODE,
    TRY_LEFT_CLICK,
    TRY_RIGHT_CLICK,
    TRY_EDGE_SCROLL,
    TRY_PINCH_ZOOM,
    OPEN_DISPLAY,
    TRY_DISPLAY_LOOK,
    OPEN_AND_EXPLORE_CONTROLS,
    ORB_AND_DISPLAYS,
    GESTURES_AND_DONE
}

private data class TutorialTarget(
    val rect: Rect,
    val cornerDp: Float,
    val slotOffset: Float = 0f,
    val showScrollDot: Boolean = false,
    val isCanvas: Boolean = false
)

private fun drawMinimalArrow(
    scope: androidx.compose.ui.graphics.drawscope.DrawScope,
    arrow: TutorialArrow,
    progress: Float,
    pulse: Float
) {
    val d = scope.density
    val from = Offset(arrow.from.x * d, arrow.from.y * d)
    val to = Offset(arrow.to.x * d, arrow.to.y * d)
    val ctrlDp = arrow.controlPoint
    val ctrl = Offset(ctrlDp.x * d, ctrlDp.y * d)
    val ink = Color.White.copy(alpha = 0.92f)

    val full = Path().apply {
        moveTo(from.x, from.y)
        quadraticTo(ctrl.x, ctrl.y, to.x, to.y)
    }
    val measure = PathMeasure().apply { setPath(full, false) }
    val segment = Path()
    measure.getSegment(0f, measure.length * progress.coerceIn(0f, 1f), segment, true)

    scope.drawPath(segment, Color.Black.copy(alpha = 0.30f), style = Stroke(width = 3.5f * d, cap = StrokeCap.Round, join = StrokeJoin.Round))
    scope.drawPath(segment, ink, style = Stroke(width = 2f * d, cap = StrokeCap.Round, join = StrokeJoin.Round))

    if (progress > 0.78f) {
        val alpha = ((progress - 0.78f) / 0.22f).coerceIn(0f, 1f)
        val angle = atan2(to.y - ctrl.y, to.x - ctrl.x)
        val spread = 0.50f
        val arm = 9f * d
        val head = Path().apply {
            moveTo(to.x - arm * cos(angle - spread), to.y - arm * sin(angle - spread))
            lineTo(to.x, to.y)
            lineTo(to.x - arm * cos(angle + spread), to.y - arm * sin(angle + spread))
        }
        scope.drawPath(head, ink.copy(alpha = alpha), style = Stroke(width = 2f * d, cap = StrokeCap.Round, join = StrokeJoin.Round))
    }
    if (progress > 0.65f) {
        val r = (5f + pulse * 5f) * d
        scope.drawCircle(ink.copy(alpha = 0.85f - pulse * 0.6f), radius = r, center = to, style = Stroke(width = 1.5f * d))
        scope.drawCircle(ink, radius = 2.5f * d, center = to)
    }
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
    liveContext: TutorialLiveContext? = null,
    onClosePanel: () -> Unit = {},
    onSelectFullTrackpad: () -> Unit = {},
    onFinish: () -> Unit
) {
    BackHandler { onFinish() }
    val isTablet = LocalConfiguration.current.smallestScreenWidthDp >= 600
    val haptic = LocalHapticFeedback.current
    val steps = TutorialStep.entries
    var stepIndex by remember { mutableIntStateOf(0) }
    val step = steps[stepIndex]
    var stepCompleted by remember(stepIndex) { mutableStateOf(false) }
    var pendingAdvanceClose by remember { mutableStateOf<Boolean?>(null) }

    // Baselines captured at step entry
    var baseTouchMode by remember { mutableStateOf(liveContext?.touchMode ?: TouchControlMode.DIRECT_TOUCH) }
    var baseLeft by remember { mutableIntStateOf(liveContext?.leftClickToken ?: 0) }
    var baseRight by remember { mutableIntStateOf(liveContext?.rightClickToken ?: 0) }
    var baseScroll by remember { mutableIntStateOf(liveContext?.scrollToken ?: 0) }
    var baseZoom by remember { mutableFloatStateOf(liveContext?.zoom ?: 1f) }
    var baseFilter by remember { mutableIntStateOf(liveContext?.filterToken ?: 0) }
    var baseBackdrop by remember { mutableStateOf(liveContext?.backdrop ?: StreamBackdrop.GRAY) }
    var baseFps by remember { mutableIntStateOf(liveContext?.fps ?: 60) }
    var basePreset by remember { mutableStateOf(liveContext?.preset ?: StreamPreset.BALANCED) }
    var baseBitrate by remember { mutableIntStateOf(liveContext?.bitrateKbps ?: 0) }
    var baseFit by remember { mutableStateOf(liveContext?.fitWindow ?: true) }
    var baseFolded by remember { mutableStateOf(liveContext?.dockFolded ?: false) }
    var baseOrbKey by remember { mutableStateOf(liveContext?.orbFractionKey ?: "") }
    var baseKeyboard by remember { mutableIntStateOf(liveContext?.keyboardToken ?: 0) }
    var overviewWasOpened by remember { mutableStateOf(false) }
    var sawLandscape by remember { mutableStateOf(landscape) }
    var previewMode by remember { mutableIntStateOf(0) }
    var previewFilter by remember { mutableIntStateOf(0) }

    fun complete(closePanel: Boolean = false) {
        if (stepCompleted) return
        stepCompleted = true
        haptic.performHapticFeedback(HapticFeedbackType.LongPress)
        pendingAdvanceClose = closePanel
    }

    LaunchedEffect(stepIndex) {
        pendingAdvanceClose = null
        liveContext?.let { ctx ->
            baseTouchMode = ctx.touchMode
            baseLeft = ctx.leftClickToken
            baseRight = ctx.rightClickToken
            baseScroll = ctx.scrollToken
            baseZoom = ctx.zoom
            baseFilter = ctx.filterToken
            baseBackdrop = ctx.backdrop
            baseFps = ctx.fps
            basePreset = ctx.preset
            baseBitrate = ctx.bitrateKbps
            baseFit = ctx.fitWindow
            baseFolded = ctx.dockFolded
            baseOrbKey = ctx.orbFractionKey
            baseKeyboard = ctx.keyboardToken
            overviewWasOpened = ctx.showingOverview
            sawLandscape = landscape
        }
    }

    LaunchedEffect(pendingAdvanceClose) {
        val shouldClose = pendingAdvanceClose ?: return@LaunchedEffect
        delay(580)
        if (shouldClose) onClosePanel()
        pendingAdvanceClose = null
        if (stepIndex + 1 < steps.size) stepIndex += 1 else onFinish()
    }

    LaunchedEffect(liveContext, stepIndex, landscape) {
        val ctx = liveContext ?: return@LaunchedEffect
        if (stepCompleted) return@LaunchedEffect
        when (step) {
            TutorialStep.OPEN_INPUT -> if (ctx.panel == StreamPanel.INPUT) complete(false)
            TutorialStep.SWITCH_INPUT_MODE -> if (ctx.touchMode != baseTouchMode) complete(true)
            TutorialStep.TRY_LEFT_CLICK -> if (ctx.leftClickToken > baseLeft) complete(false)
            TutorialStep.TRY_RIGHT_CLICK -> if (ctx.rightClickToken > baseRight) complete(false)
            TutorialStep.TRY_EDGE_SCROLL -> if (ctx.scrollToken > baseScroll) complete(false)
            TutorialStep.TRY_PINCH_ZOOM -> if (abs(ctx.zoom - baseZoom) > 0.06f) complete(false)
            TutorialStep.OPEN_DISPLAY -> if (ctx.panel == StreamPanel.DISPLAY) complete(false)
            TutorialStep.TRY_DISPLAY_LOOK -> {
                val changed = ctx.filterToken > baseFilter || ctx.backdrop != baseBackdrop ||
                    ctx.fps != baseFps || ctx.preset != basePreset ||
                    ctx.bitrateKbps != baseBitrate || ctx.fitWindow != baseFit
                if (changed) complete(true)
            }
            TutorialStep.ORB_AND_DISPLAYS -> {
                if (ctx.showingOverview) {
                    overviewWasOpened = true
                } else if (overviewWasOpened) {
                    complete(false)
                } else if (liveDock?.allDisplays == null && landscape && liveDock?.fold != null) {
                    if (ctx.dockFolded != baseFolded || ctx.orbFractionKey != baseOrbKey) complete(false)
                } else if (landscape && !sawLandscape && liveDock?.allDisplays == null && liveDock?.fold != null) {
                    sawLandscape = true
                    complete(false)
                }
            }
            TutorialStep.GESTURES_AND_DONE -> if (ctx.keyboardToken > baseKeyboard) {
                stepCompleted = true
                haptic.performHapticFeedback(HapticFeedbackType.LongPress)
            }
            else -> Unit
        }
    }

    var drawn by remember(stepIndex) { mutableStateOf(false) }
    LaunchedEffect(stepIndex) { drawn = true }
    val progress by animateFloatAsState(if (drawn) 1f else 0f, tween(420), label = "tutorial arrow")
    val infinite = rememberInfiniteTransition(label = "tutorial pulse")
    val pulse by infinite.animateFloat(0f, 1f, infiniteRepeatable(tween(1050, easing = LinearEasing), RepeatMode.Reverse), label = "pulse")
    val scrollDemo by infinite.animateFloat(-1f, 1f, infiniteRepeatable(tween(1250), RepeatMode.Reverse), label = "scroll")

    val onNext: (Boolean) -> Unit = { closePanel ->
        pendingAdvanceClose = null
        if (closePanel) onClosePanel()
        if (stepIndex + 1 < steps.size) stepIndex += 1 else onFinish()
    }
    val onBack: () -> Unit = {
        pendingAdvanceClose = null
        if (stepIndex > 0) {
            if (step == TutorialStep.SWITCH_INPUT_MODE || step == TutorialStep.TRY_DISPLAY_LOOK || step == TutorialStep.OPEN_AND_EXPLORE_CONTROLS) {
                onClosePanel()
            }
            stepIndex -= 1
        }
    }

    if (liveDock != null && liveContext != null) {
        LiveInteractiveOverlay(
            dock = liveDock,
            ctx = liveContext,
            landscape = landscape,
            isTablet = isTablet,
            step = step,
            stepIndex = stepIndex,
            total = steps.size,
            stepCompleted = stepCompleted,
            progress = progress,
            pulse = pulse,
            scrollDemo = scrollDemo,
            previewFilter = previewFilter,
            onPreviewFilter = { previewFilter = it },
            onSelectFullTrackpad = onSelectFullTrackpad,
            onCompleteOverview = { complete(false) },
            onBack = onBack,
            onNext = onNext,
            onFinish = onFinish
        )
    } else {
        PreviewInteractiveOverlay(
            isTablet = isTablet,
            step = step,
            stepIndex = stepIndex,
            total = steps.size,
            stepCompleted = stepCompleted,
            progress = progress,
            pulse = pulse,
            scrollDemo = scrollDemo,
            previewMode = previewMode,
            previewFilter = previewFilter,
            onPreviewMode = { previewMode = it; complete(false) },
            onPreviewFilter = { previewFilter = it; complete(false) },
            onTriggerMock = { complete(false) },
            onBack = onBack,
            onNext = onNext,
            onFinish = onFinish
        )
    }
}

@Composable
private fun LiveInteractiveOverlay(
    dock: DockLayout,
    ctx: TutorialLiveContext,
    landscape: Boolean,
    isTablet: Boolean,
    step: TutorialStep,
    stepIndex: Int,
    total: Int,
    stepCompleted: Boolean,
    progress: Float,
    pulse: Float,
    scrollDemo: Float,
    previewFilter: Int,
    onPreviewFilter: (Int) -> Unit,
    onSelectFullTrackpad: () -> Unit,
    onCompleteOverview: () -> Unit,
    onBack: () -> Unit,
    onNext: (Boolean) -> Unit,
    onFinish: () -> Unit
) {
    if (step == TutorialStep.ORB_AND_DISPLAYS && ctx.showingOverview) {
        Box(Modifier.fillMaxSize().displayCutoutPadding().padding(top = 8.dp, end = 14.dp), contentAlignment = Alignment.TopEnd) {
            Row(
                Modifier
                    .clip(CircleShape)
                    .background(MaterialTheme.colorScheme.surface.copy(alpha = 0.94f))
                    .border(1.dp, MaterialTheme.colorScheme.outlineVariant, CircleShape)
                    .clickable(role = Role.Button, onClick = onCompleteOverview)
                    .padding(horizontal = 14.dp, vertical = 8.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(5.dp)
            ) {
                Icon(Icons.Outlined.Check, null, tint = MaterialTheme.colorScheme.primary, modifier = Modifier.size(14.dp))
                Text(words("已完成，继续", "Done, continue"), color = MaterialTheme.colorScheme.onSurface, style = MaterialTheme.typography.labelMedium)
            }
        }
        return
    }

    val density = LocalDensity.current
    val insets = WindowInsets.safeDrawing
    var overlayCoords by remember { mutableStateOf<LayoutCoordinates?>(null) }
    var measuredCardRect by remember(stepIndex, landscape) { mutableStateOf<Rect?>(null) }
    BoxWithConstraints(Modifier.fillMaxSize().onGloballyPositioned { overlayCoords = it }) {
        val wDp = maxWidth.value
        val hDp = maxHeight.value
        val safeTop = insets.getTop(density) / density.density
        val safeBottom = insets.getBottom(density) / density.density
        val safeLeft = insets.getLeft(density, LayoutDirection.Ltr) / density.density
        val safeRight = insets.getRight(density, LayoutDirection.Ltr) / density.density

        val targets = remember(dock, ctx, landscape, wDp, hDp, step) {
            liveTargets(dock, ctx, landscape, wDp, hDp, step)
        }
        val arrowTargets = targets.filter { !it.isCanvas }
        val hasOpenPanel = ctx.panel != null && (
            step == TutorialStep.SWITCH_INPUT_MODE ||
                step == TutorialStep.TRY_DISPLAY_LOOK ||
                step == TutorialStep.OPEN_AND_EXPLORE_CONTROLS
            )
        val prefW = when {
            step == TutorialStep.GESTURES_AND_DONE && landscape -> minOf(500f, wDp * 0.56f)
            step == TutorialStep.GESTURES_AND_DONE -> minOf(340f, wDp - 40f)
            step == TutorialStep.WELCOME -> minOf(296f, wDp - 60f)
            landscape -> minOf(278f, maxOf(226f, wDp * 0.30f))
            else -> minOf(296f, wDp - 60f)
        }
        val prefH = when {
            step == TutorialStep.GESTURES_AND_DONE && landscape -> minOf(300f, hDp - 72f)
            step == TutorialStep.GESTURES_AND_DONE -> minOf(480f, hDp - 108f)
            step == TutorialStep.WELCOME -> 210f
            landscape -> minOf(if (hasOpenPanel) 236f else 220f, maxOf(160f, hDp * 0.68f))
            else -> minOf(if (hasOpenPanel) 210f else 220f, maxOf(150f, hDp * 0.30f))
        }
        val cardRect = TutorialCardLayout.place(wDp, hDp, safeTop, safeBottom, safeLeft, safeRight, landscape, arrowTargets.map { it.rect }, prefW, prefH)
        val arrowCardRect = measuredCardRect?.takeIf {
            it.width > 10f && it.height > 10f &&
                Rect(cardRect.left - 4f, cardRect.top - 4f, cardRect.right + 4f, cardRect.bottom + 4f).contains(it.center)
        } ?: cardRect
        val arrows = arrowTargets.map { TutorialCardLayout.arrowAnchor(arrowCardRect, it.rect, it.slotOffset) }

        // Touch-passthrough even-odd scrim (NO clickable modifier so taps reach real UI!)
        Canvas(Modifier.fillMaxSize()) {
            val d = density.density
            if (targets.isNotEmpty()) {
                val scrimPath = Path().apply {
                    fillType = PathFillType.EvenOdd
                    addRect(Rect(0f, 0f, size.width, size.height))
                    targets.forEach { t ->
                        val r = t.cornerDp * d
                        addRoundRect(RoundRect(t.rect.left * d, t.rect.top * d, t.rect.right * d, t.rect.bottom * d, CornerRadius(r, r)))
                    }
                }
                drawPath(scrimPath, Color.Black.copy(alpha = 0.40f))
            } else {
                drawRect(Color.Black.copy(alpha = 0.32f))
            }
            targets.forEach { t ->
                if (!t.isCanvas) {
                    val cr = CornerRadius(t.cornerDp * d, t.cornerDp * d)
                    drawRoundRect(
                        Color.White.copy(alpha = 0.88f),
                        topLeft = Offset(t.rect.left * d, t.rect.top * d),
                        size = Size(t.rect.width * d, t.rect.height * d),
                        cornerRadius = cr,
                        style = Stroke(width = 1.5f * d)
                    )
                }
                if (t.showScrollDot) {
                    val span = minOf(76f, maxOf(18f, t.rect.height * 0.28f))
                    drawCircle(Color.White.copy(alpha = 0.92f), radius = 4f * d, center = Offset(t.rect.center.x * d, (t.rect.center.y + scrollDemo * span) * d))
                }
            }
            arrows.forEach { drawMinimalArrow(this, it, progress, pulse) }
        }

        // Top progress + skip chrome (clears bezels & top-right All Displays button)
        val leftClear = if (landscape) maxOf(safeLeft + 8f, dock.leftBezel + 10f) else maxOf(14f, safeLeft + 8f)
        val baseTrail = if (landscape) maxOf(safeRight + 8f, dock.rightBezel + 10f) else maxOf(14f, safeRight + 8f)
        val allBtn = ctx.measuredFrames["dock.allDisplays"] ?: dock.allDisplays
        val rightClear = if (allBtn != null && allBtn.top < 72f && allBtn.right > wDp - 120f) {
            maxOf(baseTrail, (wDp - allBtn.left) + 10f)
        } else {
            baseTrail
        }
        TopChrome(
            stepIndex = stepIndex,
            total = total,
            compact = landscape,
            darkBg = true,
            onFinish = onFinish,
            modifier = Modifier
                .fillMaxWidth()
                .padding(
                    start = leftClear.dp,
                    end = rightClear.dp,
                    top = maxOf(8f, safeTop + 4f).dp
                )
        )

        Box(
            Modifier
                .offset(x = cardRect.left.dp, y = cardRect.top.dp)
                .size(cardRect.width.dp, cardRect.height.dp),
            contentAlignment = Alignment.Center
        ) {
        GuideCard(
            step = step,
            stepIndex = stepIndex,
            total = total,
            ctx = ctx,
            dock = dock,
            landscape = landscape,
            isTablet = isTablet,
            isLive = true,
            compact = landscape,
            stepCompleted = stepCompleted,
            pulse = pulse,
            previewFilter = previewFilter,
            onPreviewFilter = onPreviewFilter,
            onSelectFullTrackpad = onSelectFullTrackpad,
            onBack = onBack,
            onNext = onNext,
            onFinish = onFinish,
            modifier = Modifier
                .fillMaxWidth()
                .heightIn(max = cardRect.height.dp)
                .onGloballyPositioned { coords ->
                    val root = overlayCoords ?: return@onGloballyPositioned
                    if (!root.isAttached || !coords.isAttached) return@onGloballyPositioned
                    val b = root.localBoundingBoxOf(coords, clipBounds = false)
                    val d = density.density.coerceAtLeast(0.1f)
                    if (b.width > 10f && b.height > 10f) {
                        measuredCardRect = Rect(b.left / d, b.top / d, b.right / d, b.bottom / d)
                    }
                }
        )
        }
    }
}

private fun liveTargets(
    dock: DockLayout,
    ctx: TutorialLiveContext,
    landscape: Boolean,
    w: Float,
    h: Float,
    step: TutorialStep
): List<TutorialTarget> {
    val m = ctx.measuredFrames
    fun rectTarget(key: String, fallback: Rect?, inset: Float = -2f, corner: Float = 14f): List<TutorialTarget> {
        val r = m[key] ?: fallback ?: return emptyList()
        return listOf(TutorialTarget(Rect(r.left + inset, r.top + inset, r.right - inset, r.bottom - inset), corner))
    }
    fun circleTarget(key: String, fallback: Rect?, inset: Float = -3f): List<TutorialTarget> {
        val r = m[key] ?: fallback ?: return emptyList()
        val box = Rect(r.left + inset, r.top + inset, r.right - inset, r.bottom - inset)
        return listOf(TutorialTarget(box, minOf(box.width, box.height) * 0.5f))
    }
    fun panelTarget(isDisplay: Boolean, isInput: Boolean): List<TutorialTarget> {
        val r = m["panel.open"] ?: TutorialCardLayout.estimatedOpenPanelRect(dock, landscape, h, isDisplay = isDisplay, isInput = isInput)
        return listOf(TutorialTarget(r, 24f))
    }
    return when (step) {
        TutorialStep.WELCOME, TutorialStep.GESTURES_AND_DONE -> emptyList()
        TutorialStep.OPEN_INPUT -> if (landscape && ctx.dockFolded) circleTarget("dock.orb", dock.fold) else rectTarget("dock.input", dock.barItemRect(3, landscape))
        TutorialStep.SWITCH_INPUT_MODE -> when {
            ctx.panel == StreamPanel.INPUT -> panelTarget(isDisplay = false, isInput = true)
            landscape && ctx.dockFolded -> circleTarget("dock.orb", dock.fold)
            else -> rectTarget("dock.input", dock.barItemRect(3, landscape))
        }
        TutorialStep.TRY_LEFT_CLICK -> when {
            landscape -> listOf(TutorialTarget(m["bezel.leftKey"] ?: dock.leftKey ?: Rect(0f, 0f, maxOf(44f, dock.leftBezel), h * 0.5f), 10f, slotOffset = -10f))
            ctx.touchMode == TouchControlMode.TRACKPAD_RELATIVE -> {
                val stripH = minOf(56f, maxOf(42f, dock.canvas.height * 0.12f))
                val y = maxOf(dock.canvas.top + 12f, dock.canvas.bottom - stripH - 4f)
                val halfW = maxOf(48f, (dock.canvas.width - 24f - 8f) * 0.5f)
                listOf(TutorialTarget(Rect(12f, y, 12f + halfW, y + stripH), 14f, slotOffset = -12f))
            }
            else -> listOf(TutorialTarget(dock.canvas, 0f, isCanvas = true))
        }
        TutorialStep.TRY_RIGHT_CLICK -> when {
            landscape -> listOf(TutorialTarget(m["bezel.rightKey"] ?: dock.rightKey ?: Rect(0f, h * 0.5f, maxOf(44f, dock.leftBezel), h), 10f, slotOffset = 10f))
            ctx.touchMode == TouchControlMode.TRACKPAD_RELATIVE -> {
                val stripH = minOf(56f, maxOf(42f, dock.canvas.height * 0.12f))
                val y = maxOf(dock.canvas.top + 12f, dock.canvas.bottom - stripH - 4f)
                val halfW = maxOf(48f, (dock.canvas.width - 24f - 8f) * 0.5f)
                listOf(TutorialTarget(Rect(12f + halfW + 8f, y, 12f + halfW * 2f + 8f, y + stripH), 14f, slotOffset = 12f))
            }
            else -> listOf(TutorialTarget(dock.canvas, 0f, isCanvas = true))
        }
        TutorialStep.TRY_EDGE_SCROLL -> when {
            landscape -> listOf(TutorialTarget(m["bezel.rightScroll"] ?: dock.rightScroll ?: Rect(w - maxOf(44f, dock.rightBezel), 0f, w, h), 10f, showScrollDot = true))
            else -> {
                val stripH = minOf(210f, maxOf(110f, dock.canvas.height * 0.34f))
                val x = maxOf(12f, dock.canvas.right - 42f)
                val y = maxOf(dock.canvas.top + 20f, dock.canvas.bottom - stripH - 12f)
                listOf(TutorialTarget(Rect(x, y, x + 34f, y + stripH), 14f, showScrollDot = true))
            }
        }
        TutorialStep.TRY_PINCH_ZOOM -> listOf(TutorialTarget(dock.canvas, 0f, isCanvas = true))
        TutorialStep.OPEN_DISPLAY -> if (landscape && ctx.dockFolded) circleTarget("dock.orb", dock.fold) else rectTarget("dock.display", dock.barItemRect(0, landscape))
        TutorialStep.TRY_DISPLAY_LOOK -> when {
            ctx.panel == StreamPanel.DISPLAY -> panelTarget(isDisplay = true, isInput = false)
            landscape && ctx.dockFolded -> circleTarget("dock.orb", dock.fold)
            else -> rectTarget("dock.display", dock.barItemRect(0, landscape))
        }
        TutorialStep.OPEN_AND_EXPLORE_CONTROLS -> when {
            ctx.panel == StreamPanel.CONTROLS -> panelTarget(isDisplay = false, isInput = false)
            landscape && ctx.dockFolded -> circleTarget("dock.orb", dock.fold)
            else -> circleTarget("dock.controls", dock.barItemRect(2, landscape))
        }
        TutorialStep.ORB_AND_DISPLAYS -> when {
            (m["dock.allDisplays"] ?: dock.allDisplays) != null -> circleTarget("dock.allDisplays", dock.allDisplays)
            landscape && (m["dock.orb"] ?: dock.fold) != null -> circleTarget("dock.orb", dock.fold)
            else -> rectTarget("dock.rotate", dock.barItemRect(1, landscape))
        }
    }
}

@Composable
private fun TopChrome(
    stepIndex: Int,
    total: Int,
    compact: Boolean,
    darkBg: Boolean,
    onFinish: () -> Unit,
    modifier: Modifier = Modifier
) {
    Row(modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
        Row(
            Modifier
                .clip(CircleShape)
                .background(if (darkBg) Color.Black.copy(alpha = 0.36f) else Color.White.copy(alpha = 0.14f))
                .padding(horizontal = 12.dp, vertical = 6.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(8.dp)
        ) {
            LinearProgressIndicator(
                progress = { (stepIndex + 1).toFloat() / total.toFloat() },
                modifier = Modifier.width(if (compact) 84.dp else 104.dp).height(4.dp).clip(CircleShape),
                color = MaterialTheme.colorScheme.primary,
                trackColor = Color.White.copy(alpha = 0.28f)
            )
            Text("${stepIndex + 1} / $total", color = Color.White.copy(alpha = 0.90f), fontSize = 11.5.sp, fontWeight = FontWeight.Medium)
        }
        Spacer(Modifier.weight(1f))
        Box(
            Modifier
                .clip(CircleShape)
                .background(if (darkBg) Color.Black.copy(alpha = 0.36f) else Color.White.copy(alpha = 0.14f))
                .border(0.75.dp, Color.White.copy(alpha = 0.18f), CircleShape)
                .clickable(role = Role.Button, onClick = onFinish)
                .padding(horizontal = 13.dp, vertical = 7.dp)
        ) {
            Text(words("跳过教程", "Skip"), color = Color.White, fontSize = 11.5.sp, fontWeight = FontWeight.SemiBold)
        }
    }
}

@Composable
private fun GuideCard(
    step: TutorialStep,
    stepIndex: Int,
    total: Int,
    ctx: TutorialLiveContext?,
    dock: DockLayout?,
    landscape: Boolean,
    isTablet: Boolean,
    isLive: Boolean,
    compact: Boolean,
    stepCompleted: Boolean,
    pulse: Float,
    previewFilter: Int,
    onPreviewFilter: (Int) -> Unit,
    onSelectFullTrackpad: () -> Unit,
    onBack: () -> Unit,
    onNext: (Boolean) -> Unit,
    onFinish: () -> Unit,
    modifier: Modifier = Modifier
) {
    val (title, detail) = stepCopy(step, ctx, dock, landscape, isTablet, isLive)
    val waiting = isWaitingAction(step, ctx, dock, landscape, isLive)
    val scheme = MaterialTheme.colorScheme

    val cardShape = RoundedCornerShape(20.dp)
    Column(
        modifier
            .clip(cardShape)
            .background(scheme.surface.copy(alpha = 0.94f))
            .border(0.8.dp, scheme.outlineVariant.copy(alpha = 0.7f), cardShape)
            .padding(if (compact) 14.dp else 16.dp),
        verticalArrangement = Arrangement.spacedBy(if (compact) 8.dp else 10.dp)
    ) {
        Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
            Text(
                title,
                color = scheme.onSurface,
                fontSize = if (compact) 16.sp else 17.sp,
                fontWeight = FontWeight.SemiBold,
                maxLines = 2,
                overflow = TextOverflow.Ellipsis,
                modifier = Modifier.weight(1f)
            )
            if (stepCompleted) {
                Row(
                    Modifier
                        .clip(CircleShape)
                        .background(scheme.primary.copy(alpha = 0.12f))
                        .padding(horizontal = 8.dp, vertical = 3.dp),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(3.dp)
                ) {
                    Icon(Icons.Outlined.Check, null, tint = scheme.primary, modifier = Modifier.size(13.dp))
                    Text(words("已完成", "Done"), color = scheme.primary, fontSize = 11.5.sp, fontWeight = FontWeight.SemiBold)
                }
            } else if (waiting) {
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(4.dp)) {
                    Box(Modifier.size(6.5.dp).clip(CircleShape).background(scheme.primary.copy(alpha = 0.35f + 0.65f * pulse)))
                    Text(words("请操作", "Try it"), color = scheme.onSurfaceVariant, fontSize = 11.5.sp, fontWeight = FontWeight.Medium)
                }
            }
        }

        Column(
            Modifier.weight(1f, fill = false).fillMaxWidth().verticalScroll(rememberScrollState()),
            verticalArrangement = Arrangement.spacedBy(8.dp)
        ) {
            Text(
                detail,
                color = scheme.onSurface.copy(alpha = 0.78f),
                fontSize = if (compact) 14.sp else 15.sp,
                lineHeight = if (compact) 19.5.sp else 21.sp
            )
            StepAuxiliary(step, ctx, landscape, isTablet, isLive, compact, previewFilter, onPreviewFilter, onSelectFullTrackpad)
        }

        Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
            if (stepIndex > 0) {
                Box(
                    Modifier
                        .size(34.dp)
                        .clip(CircleShape)
                        .background(scheme.onSurface.copy(alpha = 0.08f))
                        .clickable(role = Role.Button, onClick = onBack),
                    contentAlignment = Alignment.Center
                ) {
                    Icon(Icons.Outlined.KeyboardArrowUp, words("上一步", "Back"), tint = scheme.onSurfaceVariant, modifier = Modifier.size(18.dp))
                }
            }
            Spacer(Modifier.weight(1f))
            when {
                step == TutorialStep.WELCOME -> PrimaryPill(words("开始体验", "Start")) { onNext(false) }
                step == TutorialStep.GESTURES_AND_DONE -> PrimaryPill(words("完成并开始使用", "Done"), onFinish)
                step == TutorialStep.OPEN_AND_EXPLORE_CONTROLS && ctx?.panel == StreamPanel.CONTROLS -> PrimaryPill(words("下一步", "Next")) { onNext(true) }
                step == TutorialStep.ORB_AND_DISPLAYS && isLive && dock?.allDisplays == null && !(landscape && dock?.fold != null) -> PrimaryPill(words("下一步", "Next")) { onNext(false) }
                waiting -> Box(
                    Modifier
                        .clip(CircleShape)
                        .clickable(role = Role.Button) {
                            onNext(step == TutorialStep.SWITCH_INPUT_MODE || step == TutorialStep.TRY_DISPLAY_LOOK || step == TutorialStep.OPEN_AND_EXPLORE_CONTROLS)
                        }
                        .padding(horizontal = 10.dp, vertical = 6.dp)
                ) {
                    Text(words("跳过此步", "Skip step"), color = scheme.onSurfaceVariant, fontSize = 13.sp, fontWeight = FontWeight.SemiBold)
                }
            }
        }
    }
}

@Composable
private fun PrimaryPill(label: String, onClick: () -> Unit) {
    Box(
        Modifier
            .clip(CircleShape)
            .background(MaterialTheme.colorScheme.primary)
            .clickable(role = Role.Button, onClick = onClick)
            .padding(horizontal = 18.dp, vertical = 8.dp)
    ) {
        Text(label, color = MaterialTheme.colorScheme.onPrimary, fontSize = 13.sp, fontWeight = FontWeight.SemiBold)
    }
}

private fun isWaitingAction(step: TutorialStep, ctx: TutorialLiveContext?, dock: DockLayout?, landscape: Boolean, isLive: Boolean): Boolean {
    if (!isLive) return step != TutorialStep.WELCOME && step != TutorialStep.GESTURES_AND_DONE && step != TutorialStep.OPEN_AND_EXPLORE_CONTROLS
    return when (step) {
        TutorialStep.WELCOME, TutorialStep.GESTURES_AND_DONE -> false
        TutorialStep.OPEN_AND_EXPLORE_CONTROLS -> ctx?.panel != StreamPanel.CONTROLS
        TutorialStep.ORB_AND_DISPLAYS -> dock?.allDisplays != null || (landscape && dock?.fold != null)
        else -> true
    }
}

@Composable
private fun StepAuxiliary(
    step: TutorialStep,
    ctx: TutorialLiveContext?,
    landscape: Boolean,
    isTablet: Boolean,
    isLive: Boolean,
    compact: Boolean,
    previewFilter: Int,
    onPreviewFilter: (Int) -> Unit,
    onSelectFullTrackpad: () -> Unit
) {
    val scheme = MaterialTheme.colorScheme
    when (step) {
        TutorialStep.SWITCH_INPUT_MODE -> {
            Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                listOf(
                    words("直接触控", "Direct") to words("点哪点哪", "Tap to click"),
                    words("触控板", "Trackpad") to words("下/侧控鼠", "Laptop pad"),
                    words("全屏触控板", "Full pad") to words("边缘滚轮", "Edge scroll")
                ).forEach { (k, v) ->
                    Column(
                        Modifier
                            .weight(1f)
                            .clip(RoundedCornerShape(8.dp))
                            .background(scheme.onSurface.copy(alpha = 0.06f))
                            .padding(horizontal = 7.dp, vertical = 5.dp),
                        verticalArrangement = Arrangement.spacedBy(1.dp)
                    ) {
                        Text(k, color = scheme.onSurface, fontSize = 12.sp, fontWeight = FontWeight.SemiBold, maxLines = 1, overflow = TextOverflow.Ellipsis)
                        Text(v, color = scheme.onSurfaceVariant, fontSize = 11.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
                    }
                }
            }
        }
        TutorialStep.TRY_LEFT_CLICK -> if (isLive && !landscape && ctx?.touchMode == TouchControlMode.DIRECT_TOUCH) {
            Box(
                Modifier
                    .clip(CircleShape)
                    .background(scheme.primary.copy(alpha = 0.12f))
                    .clickable(role = Role.Button, onClick = onSelectFullTrackpad)
                    .padding(horizontal = 10.dp, vertical = 5.dp)
            ) {
                Text(words("切到全屏触控板体验侧边键", "Switch to Full Trackpad"), color = scheme.primary, fontSize = 10.5.sp, fontWeight = FontWeight.SemiBold)
            }
        }
        TutorialStep.TRY_DISPLAY_LOOK -> {
            val looks = listOf(
                words("原画", "Orig") to 0.82f,
                words("锐化", "Sharp") to 0.65f,
                words("暖色", "Warm") to 0.56f,
                words("深色", "Dark") to 0.25f,
                words("鲜艳", "Vivid") to 0.45f,
                words("单色", "Mono") to 0.36f
            )
            Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
                Row(Modifier.fillMaxWidth().horizontalScroll(rememberScrollState()), horizontalArrangement = Arrangement.spacedBy(5.dp)) {
                    looks.forEachIndexed { idx, (name, alpha) ->
                        Row(
                            Modifier
                                .clip(CircleShape)
                                .background(scheme.onSurface.copy(alpha = if (!isLive && previewFilter == idx) 0.16f else 0.06f))
                                .clickable(enabled = !isLive) { onPreviewFilter(idx) }
                                .padding(horizontal = 7.dp, vertical = 4.dp),
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.spacedBy(4.dp)
                        ) {
                            Box(Modifier.size(6.dp).clip(CircleShape).background(scheme.onSurface.copy(alpha = alpha)))
                            Text(name, color = scheme.onSurface, fontSize = 12.sp, fontWeight = FontWeight.Medium)
                        }
                    }
                }
                Text(
                    words("含 25%–100% 强度、30/60/120/144 fps、码率、4:4:4 及灰/黑边缘背景。", "25%–100% strength, 30/60/120/144 fps, bitrate, 4:4:4 & Gray/Black backdrop."),
                    color = scheme.onSurfaceVariant,
                    fontSize = 11.5.sp,
                    maxLines = 2
                )
            }
        }
        TutorialStep.OPEN_AND_EXPLORE_CONTROLS -> if (ctx?.panel == StreamPanel.CONTROLS || !isLive) {
            Column(verticalArrangement = Arrangement.spacedBy(3.dp)) {
                listOf(
                    words("线路切换", "Route") to words("自动 / 直连 / Tailscale / 中继", "Auto / Direct / Relay"),
                    words("远程麦克风", "Remote mic") to words("后台自动暂停并归还原麦", "Auto-pauses in background"),
                    words("安全与电源", "Control") to words("防窥 / 静音 / 锁屏解锁 / 休眠重启", "Privacy / Mute / Lock"),
                    words("远程工具", "Tools") to words("文件（含相册）· 终端 · 剪贴板", "Files · Term · Clipboard")
                ).forEach { (k, v) ->
                    Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                        Text(k, color = scheme.onSurface, fontSize = 12.sp, fontWeight = FontWeight.SemiBold, modifier = Modifier.width(74.dp))
                        Text(v, color = scheme.onSurfaceVariant, fontSize = 11.5.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
                    }
                }
            }
        }
        TutorialStep.GESTURES_AND_DONE -> {
            val items = listOf(
                Triple(Icons.Outlined.TouchApp, words("单击 / 双击 / 长按", "Tap / Double / Hold"), words("点击双击；直接触控长按右键", "Click, double; hold right")),
                Triple(Icons.Outlined.Gesture, words("双击按住拖动", "Double-tap hold"), words("轻震后拖动窗口或选字", "Haptic hold to drag")),
                Triple(Icons.Outlined.Swipe, words("双指轻点 & 滑动", "2-finger tap/scroll"), words("右键与顺滑滚页", "Right click & scroll")),
                Triple(Icons.Outlined.Pinch, words("双指捏合缩放", "2-finger pinch"), words("放大画面并双指平移", "Zoom & two-finger pan")),
                Triple(Icons.Outlined.Keyboard, words("三指轻点", "3-finger tap"), words("呼出或收起系统键盘", "Toggle keyboard")),
                Triple(Icons.Outlined.GridView, words("三指滑动", "3-finger swipe"), words(if (isTablet) "上滑多任务；Mac 桌面 / Win 窗口" else "上滑多任务；Mac 桌面 / Win 窗口", "Spaces & windows"))
            )
            val cols = if (compact) 3 else 2
            Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
                items.chunked(cols).forEach { row ->
                    Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                        row.forEach { (icon, title, sub) ->
                            Column(
                                Modifier
                                    .weight(1f)
                                    .clip(RoundedCornerShape(10.dp))
                                    .background(scheme.onSurface.copy(alpha = 0.06f))
                                    .padding(if (compact) 7.dp else 8.dp),
                                verticalArrangement = Arrangement.spacedBy(3.dp)
                            ) {
                                Icon(icon, null, tint = scheme.onSurface, modifier = Modifier.size(15.dp))
                                Text(title, color = scheme.onSurface, fontSize = 12.sp, fontWeight = FontWeight.SemiBold, maxLines = 1, overflow = TextOverflow.Ellipsis)
                                Text(sub, color = scheme.onSurfaceVariant, fontSize = 11.sp, maxLines = 2, overflow = TextOverflow.Ellipsis)
                            }
                        }
                    }
                }
            }
        }
        else -> Unit
    }
}

private fun stepCopy(
    step: TutorialStep,
    ctx: TutorialLiveContext?,
    dock: DockLayout?,
    landscape: Boolean,
    isTablet: Boolean,
    isLive: Boolean
): Pair<String, String> {
    val folded = isLive && landscape && (ctx?.dockFolded == true)
    return when (step) {
        TutorialStep.WELCOME -> words("欢迎体验 FastDesk", "Welcome to FastDesk") to
            words(
                "接下来用 12 个简短步骤带你实际操作一遍：点击高亮处即可自动进入下一步，随时可跳过。",
                "Walk through 12 short hands-on steps. Tap each highlighted control to advance automatically, or skip anytime."
            )
        TutorialStep.OPEN_INPUT -> words("打开「操作」面板", "Open Input") to
            if (folded) words("先轻点左侧悬浮球展开快捷栏，再点击「操作」。", "Tap the floating orb first to expand the dock, then tap Input.")
            else words("点击高亮的「操作」图标，查看三种远控操作模式。", "Tap the highlighted Input button to open the control modes.")
        TutorialStep.SWITCH_INPUT_MODE -> words("切换三种操作模式", "Switch input modes") to
            words("在已打开的面板中任选一种模式试试（可随时调整指针/滚轮速度）。", "Tap any mode inside the open panel. You can also tune pointer and scroll speed.")
        TutorialStep.TRY_LEFT_CLICK -> words("体验左键点击位置", "Try left click") to
            if (landscape) words("轻按高亮的左上角边缘区域触发左键（按下即响应并有轻微震动）。", "Press the highlighted upper-left bezel for an instant haptic left click.")
            else words("竖屏触控板底部左侧为左键（轻点单击，停住 0.19s 按住拖动）；轻点一次试试。", "In portrait trackpad, bottom-left is left click (rest 0.19s to drag). Tap once to try.")
        TutorialStep.TRY_RIGHT_CLICK -> words("体验右键点击位置", "Try right click") to
            if (landscape) words("轻按高亮的左下角边缘区域触发右键；平时也可双指轻点画面。", "Press the highlighted lower-left bezel for right click, or tap anywhere with two fingers.")
            else words("竖屏触控板底部右侧为右键；也可双指轻点画面（直接触控支持长按）。", "Bottom-right is right click in portrait trackpad, or tap anywhere with two fingers.")
        TutorialStep.TRY_EDGE_SCROLL -> words("体验右侧边缘惯性滚轮", "Try right-edge scrolling") to
            words("在高亮的右侧边缘上下滑动，感受 120 Hz 双指滚轮般的惯性顺滑，轻触即停。", "Slide up and down along the highlighted right edge for 120 Hz inertia scrolling.")
        TutorialStep.TRY_PINCH_ZOOM -> words("体验双指捏合缩放", "Try pinch to zoom") to
            words("双指在画面上捏合放大或缩小，放大后可双指平移；双击再按住可拖动窗口或选字。", "Pinch with two fingers to zoom in or out, then pan. Double-tap and hold to drag or select text.")
        TutorialStep.OPEN_DISPLAY -> words("打开「显示」面板", "Open Display") to
            if (folded) words("先轻点悬浮球展开快捷栏，再点击「显示」。", "Tap the orb first to expand the dock, then tap Display.")
            else words("点击高亮的「显示」图标，调整清晰度、帧率、画面滤镜与背景。", "Tap Display to explore resolution, frame rate, filters, and backdrop.")
        TutorialStep.TRY_DISPLAY_LOOK -> words("体验滤镜、帧率与背景", "Try filters & backdrop") to
            words("在已打开的「显示」面板中切换任意画面滤镜（仅影响本机，不改电脑屏）、边缘背景或帧率即可继续。", "Change any filter (device-side only), edge backdrop, preset, or FPS inside the open Display panel.")
        TutorialStep.OPEN_AND_EXPLORE_CONTROLS ->
            if (ctx?.panel == StreamPanel.CONTROLS || !isLive) {
                words("探索「控制中心」", "Control Center") to
                    words("这里汇总了连接线路、远程麦克风与常用工具，浏览后点「下一步」继续。", "Routes, remote microphone, and remote tools live here. Tap Next when ready.")
            } else {
                words("打开「控制中心」", "Open Control Center") to
                    if (folded) words("先轻点悬浮球展开快捷栏，再点击中央「控制中心」。", "Tap the orb first, then tap Control Center in the middle.")
                    else words("点击中央圆钮「控制中心」，查看线路切换、麦克风与远控工具。", "Tap the center Control Center button for routes, mic, and tools.")
            }
        TutorialStep.ORB_AND_DISPLAYS ->
            if (dock?.allDisplays != null || !isLive) {
                words("悬浮球与「全部显示器」", "Orb & All Displays") to
                    words("点击边角「全部显示器」查看真实多屏排列比例并秒切，横屏同位置再点关闭；悬浮球拖动可磁吸边缘并避开挖孔。", "Tap All Displays for true monitor proportions and instant switching (same spot closes in landscape). Drag the orb to snap around the cutout.")
            } else {
                words("悬浮球磁吸与旋转", "Floating orb & rotate") to
                    if (landscape) words("轻点悬浮球收起/展开，按住拖动会自动磁吸边缘避开挖孔；多屏电脑边角会显示「全部显示器」。", "Tap the orb to fold/expand or drag to snap around the cutout. Multi-display hosts add a corner All Displays button.")
                    else words("切到横屏后可使用可拖动磁吸悬浮球与侧边键；点击「旋转」体验或直接下一步。", "Rotate to landscape for the draggable snapping orb and bezel mouse keys.")
            }
        TutorialStep.GESTURES_AND_DONE -> words("完整手势与键盘", "Gestures & keyboard") to
            if (isTablet) {
                words("平板支持外接键盘触控板与蓝牙鼠标悬停、滚轮和右键。随时可在「操作 → 使用教程」或「主页设置 → 通用 → 使用教程」重看。", "Tablets support hardware trackpad & mouse hover, scroll, and right click. Replay anytime in Input or Home Settings.")
            } else {
                words("三指轻点可随时呼出/收起键盘。随时可在「操作 → 使用教程」或「主页设置 → 通用 → 使用教程」重看。", "Three-finger tap toggles the keyboard anytime. Replay in Input → Tutorial or Home Settings → General → Tutorial.")
            }
    }
}

@Composable
private fun PreviewInteractiveOverlay(
    isTablet: Boolean,
    step: TutorialStep,
    stepIndex: Int,
    total: Int,
    stepCompleted: Boolean,
    progress: Float,
    pulse: Float,
    scrollDemo: Float,
    previewMode: Int,
    previewFilter: Int,
    onPreviewMode: (Int) -> Unit,
    onPreviewFilter: (Int) -> Unit,
    onTriggerMock: () -> Unit,
    onBack: () -> Unit,
    onNext: (Boolean) -> Unit,
    onFinish: () -> Unit
) {
    BoxWithConstraints(
        Modifier
            .fillMaxSize()
            .background(Color(0xFF121419))
            .displayCutoutPadding()
            .navigationBarsPadding()
    ) {
        val wide = maxWidth > maxHeight
        val maxW = maxWidth
        val maxH = maxHeight
        Column(
            Modifier.fillMaxSize().padding(horizontal = 16.dp, vertical = 10.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp)
        ) {
            TopChrome(stepIndex, total, compact = wide, darkBg = false, onFinish = onFinish)
            when {
                step == TutorialStep.WELCOME || step == TutorialStep.GESTURES_AND_DONE ->
                    Box(Modifier.fillMaxWidth().weight(1f), contentAlignment = Alignment.Center) {
                        GuideCard(
                            step, stepIndex, total, null, null, wide, isTablet, isLive = false, compact = wide,
                            stepCompleted = stepCompleted, pulse = pulse, previewFilter = previewFilter,
                            onPreviewFilter = onPreviewFilter, onSelectFullTrackpad = {}, onBack = onBack, onNext = onNext, onFinish = onFinish,
                            modifier = Modifier
                                .widthIn(max = if (step == TutorialStep.GESTURES_AND_DONE) (if (wide) 640.dp else 460.dp) else 380.dp)
                                .heightIn(max = if (step == TutorialStep.GESTURES_AND_DONE) (maxH - 96.dp).coerceAtLeast(220.dp) else 224.dp)
                                .fillMaxWidth()
                        )
                    }
                wide -> Row(
                    Modifier.fillMaxWidth().weight(1f),
                    horizontalArrangement = Arrangement.spacedBy(18.dp),
                    verticalAlignment = Alignment.CenterVertically
                ) {
                    Box(Modifier.weight(1f).fillMaxHeight(), contentAlignment = Alignment.Center) {
                        InteractivePreviewStage(isTablet, step, progress, pulse, scrollDemo, previewMode, maxW * 0.50f, (maxH - 96.dp).coerceAtLeast(170.dp), onPreviewMode, onTriggerMock)
                    }
                    GuideCard(
                        step, stepIndex, total, null, null, true, isTablet, isLive = false, compact = true,
                        stepCompleted = stepCompleted, pulse = pulse, previewFilter = previewFilter,
                        onPreviewFilter = onPreviewFilter, onSelectFullTrackpad = {}, onBack = onBack, onNext = onNext, onFinish = onFinish,
                        modifier = Modifier.widthIn(max = minOf(390.dp, maxW * 0.44f)).heightIn(max = (maxH - 96.dp).coerceAtLeast(200.dp)).fillMaxWidth()
                    )
                }
                else -> Column(
                    Modifier.fillMaxWidth().weight(1f),
                    horizontalAlignment = Alignment.CenterHorizontally,
                    verticalArrangement = Arrangement.spacedBy(12.dp)
                ) {
                    InteractivePreviewStage(isTablet, step, progress, pulse, scrollDemo, previewMode, maxW - 36.dp, (maxH * 0.34f).coerceAtLeast(165.dp), onPreviewMode, onTriggerMock)
                    GuideCard(
                        step, stepIndex, total, null, null, false, isTablet, isLive = false, compact = false,
                        stepCompleted = stepCompleted, pulse = pulse, previewFilter = previewFilter,
                        onPreviewFilter = onPreviewFilter, onSelectFullTrackpad = {}, onBack = onBack, onNext = onNext, onFinish = onFinish,
                        modifier = Modifier.widthIn(max = 440.dp).weight(1f, fill = false).heightIn(max = (maxH * 0.44f).coerceAtLeast(210.dp)).fillMaxWidth()
                    )
                }
            }
        }
    }
}

@Composable
private fun InteractivePreviewStage(
    isTablet: Boolean,
    step: TutorialStep,
    progress: Float,
    pulse: Float,
    scrollDemo: Float,
    previewMode: Int,
    maxW: androidx.compose.ui.unit.Dp,
    maxH: androidx.compose.ui.unit.Dp,
    onPreviewMode: (Int) -> Unit,
    onTriggerMock: () -> Unit
) {
    val stageW = minOf(maxW, if (isTablet) 460.dp else 390.dp)
    val stageH = minOf(maxH, stageW * 0.56f)
    val bezelDp = (stageW.value * 0.11f).coerceIn(32f, 42f)
    val d = LocalDensity.current.density
    val w = stageW.value
    val h = stageH.value
    val dockLeft = w * 0.22f
    val dockW = w * 0.56f
    val dockTop = h - 34f
    val slotW = (dockW - 8f) / 5f
    val allCenter = Offset(w - bezelDp * 0.5f, 28f)
    val orbCenter = Offset(bezelDp * 0.5f, 28f)
    val lTop = Rect(4f, 6f, bezelDp - 2f, h * 0.5f - 2f)
    val lBot = Rect(4f, h * 0.5f + 2f, bezelDp - 2f, h - 6f)
    val rStrip = Rect(w - bezelDp + 2f, 6f, w - 4f, h - 6f)

    Box(
        Modifier
            .size(stageW, stageH)
            .clip(RoundedCornerShape(if (isTablet) 20.dp else 26.dp))
            .background(Color(0xFF21242B))
            .border(1.5.dp, Color.White.copy(alpha = 0.18f), RoundedCornerShape(if (isTablet) 20.dp else 26.dp))
    ) {
        Box(
            Modifier
                .fillMaxSize()
                .padding(horizontal = bezelDp.dp, vertical = 9.dp)
                .clip(RoundedCornerShape(8.dp))
                .background(Brush.linearGradient(listOf(Color(0xFF383C45), Color(0xFF2B2F37))))
        )

        if (step == TutorialStep.SWITCH_INPUT_MODE) {
            Row(Modifier.align(Alignment.Center).offset(y = (-8).dp), horizontalArrangement = Arrangement.spacedBy(5.dp)) {
                listOf(words("直接", "Direct"), words("触控板", "Pad"), words("全屏", "Full")).forEachIndexed { idx, label ->
                    Box(
                        Modifier
                            .clip(CircleShape)
                            .background(if (previewMode == idx) MaterialTheme.colorScheme.primary else Color.White.opacity(0.14f))
                            .clickable(role = Role.Button) { onPreviewMode(idx) }
                            .padding(horizontal = 8.dp, vertical = 5.dp)
                    ) { Text(label, color = Color.White, fontSize = 10.sp, fontWeight = FontWeight.SemiBold) }
                }
            }
        } else if (step == TutorialStep.TRY_PINCH_ZOOM) {
            Column(
                Modifier
                    .align(Alignment.Center)
                    .offset(y = (-6).dp)
                    .clip(RoundedCornerShape(12.dp))
                    .background(Color.White.copy(alpha = 0.10f))
                    .border(1.dp, Color.White.copy(alpha = 0.45f), RoundedCornerShape(12.dp))
                    .clickable(role = Role.Button, onClick = onTriggerMock)
                    .padding(12.dp),
                horizontalAlignment = Alignment.CenterHorizontally,
                verticalArrangement = Arrangement.spacedBy(4.dp)
            ) {
                Icon(Icons.Outlined.OpenInFull, null, tint = Color.White.copy(alpha = 0.88f), modifier = Modifier.size(18.dp))
                Text(words("轻点模拟双指捏合", "Tap to simulate pinch"), color = Color.White.copy(alpha = 0.78f), fontSize = 10.sp)
            }
        }

        // Orb & All Displays interactive buttons
        Box(
            Modifier
                .offset(x = (orbCenter.x - 11f).dp, y = (orbCenter.y - 11f).dp)
                .size(22.dp)
                .clip(CircleShape)
                .background(Color.White.copy(alpha = 0.18f))
                .clickable(enabled = step == TutorialStep.ORB_AND_DISPLAYS, role = Role.Button, onClick = onTriggerMock),
            contentAlignment = Alignment.Center
        ) { Icon(Icons.Outlined.Tune, null, tint = Color.White, modifier = Modifier.size(10.dp)) }

        Box(
            Modifier
                .offset(x = (allCenter.x - 11f).dp, y = (allCenter.y - 11f).dp)
                .size(22.dp)
                .clip(CircleShape)
                .background(Color.White.copy(alpha = 0.18f))
                .clickable(enabled = step == TutorialStep.ORB_AND_DISPLAYS, role = Role.Button, onClick = onTriggerMock),
            contentAlignment = Alignment.Center
        ) { Icon(Icons.Outlined.GridView, null, tint = Color.White, modifier = Modifier.size(10.dp)) }

        // Mini dock
        Row(
            Modifier
                .offset(x = dockLeft.dp, y = dockTop.dp)
                .size(dockW.dp, 24.dp)
                .clip(CircleShape)
                .background(Color.Black.copy(alpha = 0.50f))
                .border(0.75.dp, Color.White.copy(alpha = 0.18f), CircleShape)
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
                val hit = (step == TutorialStep.OPEN_INPUT && idx == 3) ||
                    (step == TutorialStep.OPEN_DISPLAY && idx == 0) ||
                    (step == TutorialStep.OPEN_AND_EXPLORE_CONTROLS && idx == 2)
                Box(
                    Modifier
                        .weight(1f)
                        .fillMaxHeight()
                        .clickable(enabled = hit, role = Role.Button, onClick = onTriggerMock),
                    contentAlignment = Alignment.Center
                ) { Icon(icon, null, tint = Color.White.copy(alpha = 0.86f), modifier = Modifier.size(12.dp)) }
            }
        }

        // Clickable bezel overlays for steps 3, 4, 5
        if (step == TutorialStep.TRY_LEFT_CLICK) {
            Box(Modifier.offset(lTop.left.dp, lTop.top.dp).size(lTop.width.dp, lTop.height.dp).clip(RoundedCornerShape(12.dp)).background(Color.White.copy(alpha = 0.10f)).border(1.5.dp, Color.White.copy(alpha = 0.88f), RoundedCornerShape(12.dp)).clickable(role = Role.Button, onClick = onTriggerMock))
        } else if (step == TutorialStep.TRY_RIGHT_CLICK) {
            Box(Modifier.offset(lBot.left.dp, lBot.top.dp).size(lBot.width.dp, lBot.height.dp).clip(RoundedCornerShape(12.dp)).background(Color.White.copy(alpha = 0.10f)).border(1.5.dp, Color.White.copy(alpha = 0.88f), RoundedCornerShape(12.dp)).clickable(role = Role.Button, onClick = onTriggerMock))
        } else if (step == TutorialStep.TRY_EDGE_SCROLL) {
            Box(Modifier.offset(rStrip.left.dp, rStrip.top.dp).size(rStrip.width.dp, rStrip.height.dp).clip(RoundedCornerShape(12.dp)).background(Color.White.copy(alpha = 0.10f)).border(1.5.dp, Color.White.copy(alpha = 0.88f), RoundedCornerShape(12.dp)).clickable(role = Role.Button, onClick = onTriggerMock))
        }

        Canvas(Modifier.fillMaxSize()) {
            when (step) {
                TutorialStep.OPEN_INPUT -> {
                    val slot = Rect(dockLeft + 4f + slotW * 3f, dockTop, dockLeft + 4f + slotW * 4f, dockTop + 24f)
                    drawRoundRect(Color.White.copy(alpha = 0.88f), Offset(slot.left * d, slot.top * d), Size(slot.width * d, slot.height * d), CornerRadius(10f * d, 10f * d), style = Stroke(1.5f * d))
                    drawMinimalArrow(this, TutorialArrow(Offset(w * 0.52f, h * 0.56f), Offset(slot.center.x, slot.top - 3f), 16f), progress, pulse)
                }
                TutorialStep.TRY_LEFT_CLICK -> drawMinimalArrow(this, TutorialArrow(Offset(w * 0.34f, lTop.center.y), Offset(lTop.right + 2f, lTop.center.y), -14f), progress, pulse)
                TutorialStep.TRY_RIGHT_CLICK -> drawMinimalArrow(this, TutorialArrow(Offset(w * 0.34f, lBot.center.y), Offset(lBot.right + 2f, lBot.center.y), 14f), progress, pulse)
                TutorialStep.TRY_EDGE_SCROLL -> {
                    drawCircle(Color.White.copy(alpha = 0.92f), radius = 4f * d, center = Offset(rStrip.center.x * d, (h * 0.50f + scrollDemo * h * 0.24f) * d))
                    drawMinimalArrow(this, TutorialArrow(Offset(w * 0.68f, h * 0.50f), Offset(rStrip.left - 2f, h * 0.50f), -14f), progress, pulse)
                }
                TutorialStep.OPEN_DISPLAY -> {
                    val slot = Rect(dockLeft + 4f, dockTop, dockLeft + 4f + slotW, dockTop + 24f)
                    drawRoundRect(Color.White.copy(alpha = 0.88f), Offset(slot.left * d, slot.top * d), Size(slot.width * d, slot.height * d), CornerRadius(10f * d, 10f * d), style = Stroke(1.5f * d))
                    drawMinimalArrow(this, TutorialArrow(Offset(w * 0.44f, h * 0.56f), Offset(slot.center.x, slot.top - 3f), -16f), progress, pulse)
                }
                TutorialStep.OPEN_AND_EXPLORE_CONTROLS -> {
                    val slot = Rect(dockLeft + 4f + slotW * 2f, dockTop, dockLeft + 4f + slotW * 3f, dockTop + 24f)
                    drawRoundRect(Color.White.copy(alpha = 0.88f), Offset(slot.left * d, slot.top * d), Size(slot.width * d, slot.height * d), CornerRadius(10f * d, 10f * d), style = Stroke(1.5f * d))
                    drawMinimalArrow(this, TutorialArrow(Offset(w * 0.50f, h * 0.56f), Offset(slot.center.x, slot.top - 3f), 14f), progress, pulse)
                }
                TutorialStep.ORB_AND_DISPLAYS -> {
                    val rect = Rect(allCenter.x - 16f, allCenter.y - 16f, allCenter.x + 16f, allCenter.y + 16f)
                    drawRoundRect(Color.White.copy(alpha = 0.88f), Offset(rect.left * d, rect.top * d), Size(rect.width * d, rect.height * d), CornerRadius(16f * d, 16f * d), style = Stroke(1.5f * d))
                    drawMinimalArrow(this, TutorialArrow(Offset(w * 0.58f, h * 0.64f), Offset(allCenter.x - 12f, allCenter.y + 12f), 22f), progress, pulse)
                }
                else -> Unit
            }
        }
    }
}

private fun Color.opacity(alpha: Float): Color = copy(alpha = alpha)
