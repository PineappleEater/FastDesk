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
    const val KEY_COMPLETED = "remote.tutorial.v6.completed"
}

/** Live observable state & interaction tokens wired from StreamScreen so the 4-chapter,
 * 14-step walkthrough advances automatically when the user performs each real action. */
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
    val moveToken: Int,
    val dragToken: Int,
    val filterToken: Int,
    val keyboardToken: Int,
    val threeFingerToken: Int,
    val measuredFrames: Map<String, Rect> = emptyMap()
)

private enum class TutorialStep {
    WELCOME,
    MODE_DIRECT,
    MODE_TRACKPAD_SWITCH,
    MODE_TRACKPAD_TRY,
    MODE_FULL_SWITCH,
    ROTATE_LANDSCAPE,
    LANDSCAPE_LEFT_KEY,
    LANDSCAPE_RIGHT_KEY,
    LANDSCAPE_RIGHT_SCROLL,
    GESTURE_ZOOM_AND_DRAG,
    GESTURE_THREE_FINGER,
    DISPLAY_AND_FILTERS,
    CONTROL_CENTER,
    ORB_DISPLAYS_AND_DONE;

    val chapterLabel: String
        get() = when (this) {
            WELCOME -> words("快速上手", "Quick Tour")
            MODE_DIRECT, MODE_TRACKPAD_SWITCH, MODE_TRACKPAD_TRY, MODE_FULL_SWITCH ->
                words("一 · 三种操作模式", "1 · Input Modes")
            ROTATE_LANDSCAPE, LANDSCAPE_LEFT_KEY, LANDSCAPE_RIGHT_KEY, LANDSCAPE_RIGHT_SCROLL ->
                words("二 · 横屏侧边键与滚轮", "2 · Landscape Edge Keys")
            GESTURE_ZOOM_AND_DRAG, GESTURE_THREE_FINGER ->
                words("三 · 滑动与多指手势", "3 · Scroll & Gestures")
            DISPLAY_AND_FILTERS, CONTROL_CENTER, ORB_DISPLAYS_AND_DONE ->
                words("四 · 显示、控制与多屏", "4 · Display & Controls")
        }

    val prefersTop: Boolean get() = this != WELCOME

    val isOpenCanvasStep: Boolean
        get() = this == MODE_DIRECT || this == MODE_TRACKPAD_TRY ||
            this == GESTURE_ZOOM_AND_DRAG || this == GESTURE_THREE_FINGER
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
    onSetTouchMode: (TouchControlMode) -> Unit = {},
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

    var baseTouchMode by remember { mutableStateOf(liveContext?.touchMode ?: TouchControlMode.DIRECT_TOUCH) }
    var baseLeft by remember { mutableIntStateOf(liveContext?.leftClickToken ?: 0) }
    var baseRight by remember { mutableIntStateOf(liveContext?.rightClickToken ?: 0) }
    var baseScroll by remember { mutableIntStateOf(liveContext?.scrollToken ?: 0) }
    var baseMove by remember { mutableIntStateOf(liveContext?.moveToken ?: 0) }
    var baseDrag by remember { mutableIntStateOf(liveContext?.dragToken ?: 0) }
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
    var baseThreeFinger by remember { mutableIntStateOf(liveContext?.threeFingerToken ?: 0) }
    var overviewWasOpened by remember { mutableStateOf(false) }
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
            baseMove = ctx.moveToken
            baseDrag = ctx.dragToken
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
            baseThreeFinger = ctx.threeFingerToken
            overviewWasOpened = ctx.showingOverview
            if (step == TutorialStep.MODE_DIRECT && ctx.touchMode != TouchControlMode.DIRECT_TOUCH) {
                onSetTouchMode(TouchControlMode.DIRECT_TOUCH)
            }
            if (step == TutorialStep.ROTATE_LANDSCAPE && landscape) {
                complete(false)
            }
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
            TutorialStep.MODE_DIRECT -> if (ctx.leftClickToken > baseLeft || ctx.scrollToken > baseScroll) complete(false)
            TutorialStep.MODE_TRACKPAD_SWITCH -> if (ctx.touchMode == TouchControlMode.TRACKPAD_RELATIVE) complete(true)
            TutorialStep.MODE_TRACKPAD_TRY -> if (ctx.moveToken > baseMove || ctx.scrollToken > baseScroll || ctx.leftClickToken > baseLeft || ctx.rightClickToken > baseRight) complete(false)
            TutorialStep.MODE_FULL_SWITCH -> if (ctx.touchMode == TouchControlMode.FULL_TRACKPAD) complete(true)
            TutorialStep.ROTATE_LANDSCAPE -> if (landscape) complete(false)
            TutorialStep.LANDSCAPE_LEFT_KEY -> if (ctx.leftClickToken > baseLeft) complete(false)
            TutorialStep.LANDSCAPE_RIGHT_KEY -> if (ctx.rightClickToken > baseRight) complete(false)
            TutorialStep.LANDSCAPE_RIGHT_SCROLL -> if (ctx.scrollToken > baseScroll) complete(false)
            TutorialStep.GESTURE_ZOOM_AND_DRAG -> if (abs(ctx.zoom - baseZoom) > 0.06f || ctx.dragToken > baseDrag) complete(false)
            TutorialStep.GESTURE_THREE_FINGER -> if (ctx.keyboardToken > baseKeyboard || ctx.threeFingerToken > baseThreeFinger) complete(false)
            TutorialStep.DISPLAY_AND_FILTERS -> {
                val changed = ctx.filterToken > baseFilter || ctx.backdrop != baseBackdrop ||
                    ctx.fps != baseFps || ctx.preset != basePreset ||
                    ctx.bitrateKbps != baseBitrate || ctx.fitWindow != baseFit
                if (changed) complete(true)
            }
            TutorialStep.ORB_DISPLAYS_AND_DONE -> {
                if (ctx.showingOverview) {
                    overviewWasOpened = true
                } else if (overviewWasOpened) {
                    stepCompleted = true
                    haptic.performHapticFeedback(HapticFeedbackType.LongPress)
                } else if (liveDock?.allDisplays == null && landscape && liveDock?.fold != null) {
                    if (ctx.dockFolded != baseFolded || ctx.orbFractionKey != baseOrbKey) {
                        stepCompleted = true
                        haptic.performHapticFeedback(HapticFeedbackType.LongPress)
                    }
                }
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
            if (step == TutorialStep.MODE_TRACKPAD_SWITCH || step == TutorialStep.MODE_FULL_SWITCH || step == TutorialStep.DISPLAY_AND_FILTERS || step == TutorialStep.CONTROL_CENTER) {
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
            onSetTouchMode = {
                onSetTouchMode(it)
                if (step == TutorialStep.MODE_FULL_SWITCH && it == TouchControlMode.FULL_TRACKPAD) complete(true)
            },
            onCompleteOverview = {
                stepCompleted = true
                haptic.performHapticFeedback(HapticFeedbackType.LongPress)
            },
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
            previewFilter = previewFilter,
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
    onSetTouchMode: (TouchControlMode) -> Unit,
    onCompleteOverview: () -> Unit,
    onBack: () -> Unit,
    onNext: (Boolean) -> Unit,
    onFinish: () -> Unit
) {
    if (step == TutorialStep.ORB_DISPLAYS_AND_DONE && ctx.showingOverview) {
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
                Text(words("已完成，关闭后继续", "Done"), color = MaterialTheme.colorScheme.onSurface, style = MaterialTheme.typography.labelMedium)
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
            step == TutorialStep.MODE_TRACKPAD_SWITCH ||
                step == TutorialStep.MODE_FULL_SWITCH ||
                step == TutorialStep.DISPLAY_AND_FILTERS ||
                step == TutorialStep.CONTROL_CENTER
            )
        val prefW = when {
            step == TutorialStep.WELCOME -> minOf(312f, wDp - 52f)
            landscape -> minOf(if (step == TutorialStep.ORB_DISPLAYS_AND_DONE) 304f else 284f, maxOf(226f, wDp * 0.31f))
            else -> minOf(316f, wDp - 48f)
        }
        val prefH = when {
            step == TutorialStep.WELCOME -> 220f
            landscape -> minOf(if (hasOpenPanel) 236f else if (step == TutorialStep.GESTURE_THREE_FINGER || step == TutorialStep.ORB_DISPLAYS_AND_DONE) 248f else 210f, maxOf(150f, hDp * 0.66f))
            else -> minOf(if (hasOpenPanel) 210f else if (step == TutorialStep.GESTURE_THREE_FINGER || step == TutorialStep.ORB_DISPLAYS_AND_DONE) 240f else 210f, maxOf(144f, hDp * 0.30f))
        }
        val cardRect = TutorialCardLayout.place(wDp, hDp, safeTop, safeBottom, safeLeft, safeRight, landscape, arrowTargets.map { it.rect }, prefW, prefH, preferTop = step.prefersTop)
        val arrowCardRect = measuredCardRect?.takeIf {
            it.width > 10f && it.height > 10f &&
                Rect(cardRect.left - 4f, cardRect.top - 4f, cardRect.right + 4f, cardRect.bottom + 4f).contains(it.center)
        } ?: cardRect
        val arrows = arrowTargets.map { TutorialCardLayout.arrowAnchor(arrowCardRect, it.rect, it.slotOffset) }

        // Touch-passthrough even-odd scrim (NO dimming veil on open-canvas gesture steps!)
        Canvas(Modifier.fillMaxSize()) {
            val d = density.density
            if (!step.isOpenCanvasStep) {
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
                } else if (step == TutorialStep.WELCOME) {
                    drawRect(Color.Black.copy(alpha = 0.32f))
                }
            }
            targets.forEach { t ->
                if (!t.isCanvas) {
                    val cr = CornerRadius(t.cornerDp * d, t.cornerDp * d)
                    drawRoundRect(
                        Color.White.copy(alpha = 0.90f),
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
                .padding(start = leftClear.dp, end = rightClear.dp, top = maxOf(8f, safeTop + 4f).dp)
        )

        Box(
            Modifier
                .offset(x = cardRect.left.dp, y = cardRect.top.dp)
                .size(cardRect.width.dp, cardRect.height.dp),
            contentAlignment = if (step.prefersTop) Alignment.TopCenter else Alignment.Center
        ) {
            GuideCard(
                step = step,
                stepIndex = stepIndex,
                total = total,
                ctx = ctx,
                landscape = landscape,
                isTablet = isTablet,
                isLive = true,
                compact = landscape,
                stepCompleted = stepCompleted,
                pulse = pulse,
                previewFilter = previewFilter,
                onPreviewFilter = onPreviewFilter,
                onSetTouchMode = onSetTouchMode,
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
        TutorialStep.WELCOME, TutorialStep.MODE_DIRECT, TutorialStep.MODE_TRACKPAD_TRY,
        TutorialStep.GESTURE_ZOOM_AND_DRAG, TutorialStep.GESTURE_THREE_FINGER -> emptyList()
        TutorialStep.MODE_TRACKPAD_SWITCH, TutorialStep.MODE_FULL_SWITCH -> when {
            ctx.panel == StreamPanel.INPUT -> panelTarget(isDisplay = false, isInput = true)
            landscape && ctx.dockFolded -> circleTarget("dock.orb", dock.fold)
            else -> rectTarget("dock.input", dock.barItemRect(3, landscape))
        }
        TutorialStep.ROTATE_LANDSCAPE -> if (landscape) emptyList() else rectTarget("dock.rotate", dock.barItemRect(1, false))
        TutorialStep.LANDSCAPE_LEFT_KEY -> listOf(TutorialTarget(m["bezel.leftKey"] ?: dock.leftKey ?: Rect(0f, 0f, maxOf(44f, dock.leftBezel), h * 0.5f), 10f, slotOffset = -10f))
        TutorialStep.LANDSCAPE_RIGHT_KEY -> listOf(TutorialTarget(m["bezel.rightKey"] ?: dock.rightKey ?: Rect(0f, h * 0.5f, maxOf(44f, dock.leftBezel), h), 10f, slotOffset = 10f))
        TutorialStep.LANDSCAPE_RIGHT_SCROLL -> listOf(TutorialTarget(m["bezel.rightScroll"] ?: dock.rightScroll ?: Rect(w - maxOf(44f, dock.rightBezel), 0f, w, h), 10f, showScrollDot = true))
        TutorialStep.DISPLAY_AND_FILTERS -> when {
            ctx.panel == StreamPanel.DISPLAY -> panelTarget(isDisplay = true, isInput = false)
            landscape && ctx.dockFolded -> circleTarget("dock.orb", dock.fold)
            else -> rectTarget("dock.display", dock.barItemRect(0, landscape))
        }
        TutorialStep.CONTROL_CENTER -> when {
            ctx.panel == StreamPanel.CONTROLS -> panelTarget(isDisplay = false, isInput = false)
            landscape && ctx.dockFolded -> circleTarget("dock.orb", dock.fold)
            else -> circleTarget("dock.controls", dock.barItemRect(2, landscape))
        }
        TutorialStep.ORB_DISPLAYS_AND_DONE -> when {
            (m["dock.allDisplays"] ?: dock.allDisplays) != null -> circleTarget("dock.allDisplays", dock.allDisplays)
            landscape && (m["dock.orb"] ?: dock.fold) != null -> circleTarget("dock.orb", dock.fold)
            else -> emptyList()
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
                .background(if (darkBg) Color.Black.copy(alpha = 0.38f) else Color.White.copy(alpha = 0.14f))
                .padding(horizontal = 11.dp, vertical = 5.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(7.dp)
        ) {
            LinearProgressIndicator(
                progress = { (stepIndex + 1).toFloat() / total.toFloat() },
                modifier = Modifier.width(if (compact) 64.dp else 84.dp).height(4.dp).clip(CircleShape),
                color = MaterialTheme.colorScheme.primary,
                trackColor = Color.White.copy(alpha = 0.28f)
            )
            Text("${stepIndex + 1}/$total", color = Color.White.copy(alpha = 0.92f), fontSize = 11.5.sp, fontWeight = FontWeight.Medium)
        }
        Spacer(Modifier.weight(1f))
        Box(
            Modifier
                .clip(CircleShape)
                .background(if (darkBg) Color.Black.copy(alpha = 0.38f) else Color.White.copy(alpha = 0.14f))
                .border(0.75.dp, Color.White.copy(alpha = 0.18f), CircleShape)
                .clickable(role = Role.Button, onClick = onFinish)
                .padding(horizontal = 12.dp, vertical = 6.dp)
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
    landscape: Boolean,
    isTablet: Boolean,
    isLive: Boolean,
    compact: Boolean,
    stepCompleted: Boolean,
    pulse: Float,
    previewFilter: Int,
    onPreviewFilter: (Int) -> Unit,
    onSetTouchMode: (TouchControlMode) -> Unit,
    onBack: () -> Unit,
    onNext: (Boolean) -> Unit,
    onFinish: () -> Unit,
    modifier: Modifier = Modifier
) {
    val (title, detail) = stepCopy(step, ctx, isLive)
    val waiting = if (!isLive) step != TutorialStep.WELCOME && step != TutorialStep.ORB_DISPLAYS_AND_DONE && step != TutorialStep.CONTROL_CENTER
    else when (step) {
        TutorialStep.WELCOME, TutorialStep.ORB_DISPLAYS_AND_DONE -> false
        TutorialStep.CONTROL_CENTER -> ctx?.panel != StreamPanel.CONTROLS
        else -> true
    }
    val scheme = MaterialTheme.colorScheme
    val cardShape = RoundedCornerShape(20.dp)

    Column(
        modifier
            .clip(cardShape)
            .background(scheme.surface.copy(alpha = 0.94f))
            .border(0.8.dp, scheme.outlineVariant.copy(alpha = 0.7f), cardShape)
            .padding(if (compact) 13.dp else 15.dp),
        verticalArrangement = Arrangement.spacedBy(if (compact) 7.dp else 8.dp)
    ) {
        Column(verticalArrangement = Arrangement.spacedBy(2.dp)) {
            Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
                Text(step.chapterLabel, color = scheme.onSurfaceVariant, fontSize = 11.sp, fontWeight = FontWeight.SemiBold, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f))
                if (stepCompleted) {
                    Row(
                        Modifier
                            .clip(CircleShape)
                            .background(scheme.primary.copy(alpha = 0.12f))
                            .padding(horizontal = 8.dp, vertical = 2.5.dp),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(3.dp)
                    ) {
                        Icon(Icons.Outlined.Check, null, tint = scheme.primary, modifier = Modifier.size(12.dp))
                        Text(words("已完成", "Done"), color = scheme.primary, fontSize = 11.sp, fontWeight = FontWeight.SemiBold)
                    }
                } else if (waiting) {
                    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(4.dp)) {
                        Box(Modifier.size(6.dp).clip(CircleShape).background(scheme.primary.copy(alpha = 0.35f + 0.65f * pulse)))
                        Text(words("请操作", "Try it"), color = scheme.onSurfaceVariant, fontSize = 11.sp, fontWeight = FontWeight.Medium)
                    }
                }
            }
            Text(title, color = scheme.onSurface, fontSize = if (compact) 15.5.sp else 17.sp, fontWeight = FontWeight.SemiBold, maxLines = 2, overflow = TextOverflow.Ellipsis)
        }

        Column(
            Modifier.weight(1f, fill = false).fillMaxWidth().verticalScroll(rememberScrollState()),
            verticalArrangement = Arrangement.spacedBy(7.dp)
        ) {
            Text(
                detail,
                color = scheme.onSurface.copy(alpha = 0.78f),
                fontSize = if (compact) 13.5.sp else 14.5.sp,
                lineHeight = if (compact) 19.sp else 20.5.sp
            )
            StepAuxiliary(step, ctx, isTablet, isLive, previewFilter, onPreviewFilter, onSetTouchMode)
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
                step == TutorialStep.ORB_DISPLAYS_AND_DONE -> PrimaryPill(words("完成并开始使用", "Done"), onFinish)
                step == TutorialStep.CONTROL_CENTER && ctx?.panel == StreamPanel.CONTROLS -> PrimaryPill(words("下一步", "Next")) { onNext(true) }
                waiting -> Box(
                    Modifier
                        .clip(CircleShape)
                        .clickable(role = Role.Button) {
                            onNext(step == TutorialStep.MODE_TRACKPAD_SWITCH || step == TutorialStep.MODE_FULL_SWITCH || step == TutorialStep.DISPLAY_AND_FILTERS || step == TutorialStep.CONTROL_CENTER)
                        }
                        .padding(horizontal = 10.dp, vertical = 7.dp)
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

@Composable
private fun StepAuxiliary(
    step: TutorialStep,
    ctx: TutorialLiveContext?,
    isTablet: Boolean,
    isLive: Boolean,
    previewFilter: Int,
    onPreviewFilter: (Int) -> Unit,
    onSetTouchMode: (TouchControlMode) -> Unit
) {
    val scheme = MaterialTheme.colorScheme
    when (step) {
        TutorialStep.WELCOME -> {
            Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
                listOf(
                    words("三种模式逐个试", "Try all 3 input modes"),
                    words("横屏侧边键与惯性滚轮", "Edge keys & inertia scroll"),
                    words("捏合缩放与三指手势", "Pinch & 3-finger gestures"),
                    words("滤镜、控制中心与多屏", "Filters, controls & displays")
                ).forEachIndexed { idx, label ->
                    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(7.dp)) {
                        Box(
                            Modifier.size(18.dp).clip(CircleShape).background(scheme.primary.copy(alpha = 0.12f)),
                            contentAlignment = Alignment.Center
                        ) { Text("${idx + 1}", color = scheme.primary, fontSize = 11.sp, fontWeight = FontWeight.SemiBold) }
                        Text(label, color = scheme.onSurface, fontSize = 12.5.sp, fontWeight = FontWeight.Medium)
                    }
                }
            }
        }
        TutorialStep.MODE_FULL_SWITCH -> if (isLive && ctx?.panel != StreamPanel.INPUT) {
            Box(
                Modifier
                    .clip(CircleShape)
                    .background(scheme.primary.copy(alpha = 0.12f))
                    .clickable(role = Role.Button) { onSetTouchMode(TouchControlMode.FULL_TRACKPAD) }
                    .padding(horizontal = 10.dp, vertical = 5.dp)
            ) {
                Text(words("直接切到「全屏触控板」", "Switch to Full Trackpad"), color = scheme.primary, fontSize = 12.sp, fontWeight = FontWeight.SemiBold)
            }
        }
        TutorialStep.GESTURE_THREE_FINGER -> {
            Column(verticalArrangement = Arrangement.spacedBy(3.dp)) {
                Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                    Text(words("三指轻点", "3-finger tap"), color = scheme.onSurface, fontSize = 12.sp, fontWeight = FontWeight.SemiBold, modifier = Modifier.width(62.dp))
                    Text(words("随时呼出 / 收起键盘", "Toggle keyboard"), color = scheme.onSurfaceVariant, fontSize = 12.sp)
                }
                Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                    Text(words("三指滑动", "3-finger swipe"), color = scheme.onSurface, fontSize = 12.sp, fontWeight = FontWeight.SemiBold, modifier = Modifier.width(62.dp))
                    Text(words("上滑多任务；Mac 切桌面 / Win 切窗口（手机四指切桌面）", "Overview; spaces & windows"), color = scheme.onSurfaceVariant, fontSize = 11.5.sp)
                }
            }
        }
        TutorialStep.DISPLAY_AND_FILTERS -> if (ctx?.panel == StreamPanel.DISPLAY || !isLive) {
            val looks = listOf(
                words("原画", "Orig") to 0.82f,
                words("锐化", "Sharp") to 0.65f,
                words("暖色", "Warm") to 0.56f,
                words("深色", "Dark") to 0.25f,
                words("鲜艳", "Vivid") to 0.45f,
                words("单色", "Mono") to 0.36f
            )
            Row(Modifier.fillMaxWidth().horizontalScroll(rememberScrollState()), horizontalArrangement = Arrangement.spacedBy(5.dp)) {
                looks.forEachIndexed { idx, (name, alpha) ->
                    Row(
                        Modifier
                            .clip(CircleShape)
                            .background(scheme.onSurface.copy(alpha = if (!isLive && previewFilter == idx) 0.16f else 0.06f))
                            .clickable(enabled = !isLive) { onPreviewFilter(idx) }
                            .padding(horizontal = 7.dp, vertical = 3.5.dp),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(4.dp)
                    ) {
                        Box(Modifier.size(6.dp).clip(CircleShape).background(scheme.onSurface.copy(alpha = alpha)))
                        Text(name, color = scheme.onSurface, fontSize = 11.5.sp, fontWeight = FontWeight.Medium)
                    }
                }
            }
        }
        TutorialStep.CONTROL_CENTER -> if (ctx?.panel == StreamPanel.CONTROLS || !isLive) {
            Column(verticalArrangement = Arrangement.spacedBy(3.dp)) {
                listOf(
                    words("线路", "Route") to words("自动 / 直连 / Tailscale / 中继", "Auto / Direct / Relay"),
                    words("麦克风", "Mic") to words("切出后台自动暂停并归还原麦", "Auto-pauses in background"),
                    words("工具", "Tools") to words("防窥 · 锁屏 · 文件 · 终端 · 剪贴板", "Privacy · Files · Term")
                ).forEach { (k, v) ->
                    Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                        Text(k, color = scheme.onSurface, fontSize = 12.sp, fontWeight = FontWeight.SemiBold, modifier = Modifier.width(46.dp))
                        Text(v, color = scheme.onSurfaceVariant, fontSize = 11.5.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
                    }
                }
            }
        }
        TutorialStep.ORB_DISPLAYS_AND_DONE -> {
            if (isTablet) {
                Text(words("平板支持外接键盘触控板与蓝牙鼠标悬停、滚轮和右键。", "Tablets support hardware trackpad & mouse hover, scroll, and right click."), color = scheme.onSurfaceVariant, fontSize = 12.sp)
            }
            Text(words("随时可在「操作 → 使用教程」或「主页设置 → 通用 → 使用教程」重看。", "Replay anytime in Input → Tutorial or Home Settings → General → Tutorial."), color = scheme.onSurfaceVariant.copy(alpha = 0.78f), fontSize = 11.5.sp)
        }
        else -> Unit
    }
}

private fun stepCopy(step: TutorialStep, ctx: TutorialLiveContext?, isLive: Boolean): Pair<String, String> {
    val folded = isLive && (ctx?.dockFolded == true)
    return when (step) {
        TutorialStep.WELCOME -> words("欢迎体验 FastDesk", "Welcome to FastDesk") to
            words("按 4 个小节带你逐一亲手试用，提示框固定在边缘不遮主画面，随时可跳过。", "Try everything across 4 quick chapters. Cards stay clear of the desktop picture.")
        TutorialStep.MODE_DIRECT -> words("直接触控（像平板）", "Direct Touch") to
            words("轻点哪里就点哪里，单指滑动滚页（长按松手是右键）。直接在画面上点一下或滑一下试试。", "Tap to click anywhere and slide one finger to scroll. Try tapping or scrolling the picture.")
        TutorialStep.MODE_TRACKPAD_SWITCH ->
            if (ctx?.panel == StreamPanel.INPUT) words("切到「触控板」", "Select Trackpad") to words("在打开的操作面板中点击「下方/右侧触控板」（这里还能调指针与滚轮速度）。", "Tap Trackpad in the open Input panel to switch modes.")
            else words("打开「操作」切换触控板", "Open Input") to
                if (folded) words("先轻点悬浮球展开快捷栏，再点击「操作」。", "Tap the orb to expand the dock, then tap Input.")
                else words("点击高亮的「操作」图标，切换到触控板模式。", "Tap Input to switch to Trackpad mode.")
        TutorialStep.MODE_TRACKPAD_TRY -> words("体验触控板模式", "Try Trackpad") to
            words("单指在触控板移动鼠标、双指滑动滚页；竖屏底部左右键轻点单击、停住 0.19s 按住拖动。试一下吧。", "Slide one finger to move, two fingers to scroll, or tap the bottom mouse keys.")
        TutorialStep.MODE_FULL_SWITCH ->
            if (ctx?.panel == StreamPanel.INPUT) words("切到「全屏触控板」", "Select Full Trackpad") to words("在操作面板中点击「全屏触控板」——整块屏幕都是触控板，并解锁横屏侧边键与边缘滚轮。", "Tap Full Trackpad inside the open Input panel.")
            else words("切换到「全屏触控板」", "Switch to Full Trackpad") to
                if (folded) words("先展开悬浮球再点「操作」，或点下方快捷按钮一键切换。", "Open the orb then Input, or use the quick button below.")
                else words("点击「操作」选择「全屏触控板」，体验最像电脑的操控方式。", "Tap Input to choose Full Trackpad.")
        TutorialStep.ROTATE_LANDSCAPE -> words("旋转至横屏", "Rotate to Landscape") to
            words("点击高亮的「旋转」（或横握手机），解锁横屏左上左键、左下右键、右侧惯性滚轮与磁吸悬浮球。", "Tap Rotate or turn your phone sideways for the edge mouse keys and scroll bezel.")
        TutorialStep.LANDSCAPE_LEFT_KEY -> words("左上角 · 左键", "Upper-left · Left Click") to
            words("轻按左上角边缘触发左键，按下即响应并带微光与触感反馈。按一次试试。", "Press the upper-left bezel for an instant haptic left click.")
        TutorialStep.LANDSCAPE_RIGHT_KEY -> words("左下角 · 右键", "Lower-left · Right Click") to
            words("轻按左下角边缘触发右键；任意位置双指轻点同样是右键。按一次试试。", "Press the lower-left bezel for right click, or tap anywhere with two fingers.")
        TutorialStep.LANDSCAPE_RIGHT_SCROLL -> words("右侧 · 惯性滚轮", "Right Edge · Inertia Scroll") to
            words("沿右侧边缘上下滑动，与电脑双指滚轮同样顺滑带惯性，连滑加速、轻触即停。滑一下试试。", "Slide up and down along the right bezel for smooth 120 Hz inertia scrolling.")
        TutorialStep.GESTURE_ZOOM_AND_DRAG -> words("缩放与双击拖动", "Pinch Zoom & Drag") to
            words("双指在画面上捏合放大（放大后双指平移），或「双击后按住」轻震拖动窗口/选字。试一个手势继续。", "Pinch with two fingers to zoom, or double-tap and hold to drag or select text.")
        TutorialStep.GESTURE_THREE_FINGER -> words("三指轻点与三指滑动", "Three-Finger Gestures") to
            words("试一下三指轻点呼出键盘，或在任意处三指滑动切窗口/桌面。", "Try a three-finger tap for the keyboard, or swipe three fingers for windows & spaces.")
        TutorialStep.DISPLAY_AND_FILTERS ->
            if (ctx?.panel == StreamPanel.DISPLAY) words("滤镜、帧率与背景", "Filters, FPS & Backdrop") to words("切换任意画面滤镜（仅影响本机、25%–100% 强度）、30/60/120/144 fps、码率或灰/黑背景即可继续。", "Change any filter (device-side only), FPS, bitrate, or edge backdrop.")
            else words("打开「显示」设置", "Open Display") to
                if (folded) words("先展开悬浮球，再点击「显示」。", "Expand the orb, then tap Display.")
                else words("点击「显示」查看适应手机、独立帧率码率、6 种滤镜与背景。", "Tap Display for resolution, FPS, filters, and backdrop.")
        TutorialStep.CONTROL_CENTER ->
            if (ctx?.panel == StreamPanel.CONTROLS || !isLive) words("探索「控制中心」", "Control Center") to words("这里汇总了线路、远程麦克风与常用工具，浏览后点「下一步」。", "Switch routes, take over the computer mic, and access remote tools here.")
            else words("打开「控制中心」", "Open Control Center") to
                if (folded) words("先展开悬浮球，再点击中央「控制中心」。", "Expand the orb, then tap Control Center.")
                else words("点击中央圆钮「控制中心」，查看线路、麦克风与远控工具。", "Tap the center Control Center circle for routes, mic, and tools.")
        TutorialStep.ORB_DISPLAYS_AND_DONE -> words("悬浮球、多屏与完成", "Orb, Displays & Done") to
            words("拖动悬浮球可磁吸边缘并避开挖孔；点击边角「全部显示器」可按真实比例秒切多屏（横屏同位置关闭）。", "Drag the orb to snap around the cutout. Tap All Displays for real monitor proportions and instant switching.")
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
    previewFilter: Int,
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
                step == TutorialStep.WELCOME || step == TutorialStep.ORB_DISPLAYS_AND_DONE ->
                    Box(Modifier.fillMaxWidth().weight(1f), contentAlignment = Alignment.Center) {
                        GuideCard(
                            step, stepIndex, total, null, wide, isTablet, isLive = false, compact = wide,
                            stepCompleted = stepCompleted, pulse = pulse, previewFilter = previewFilter,
                            onPreviewFilter = onPreviewFilter, onSetTouchMode = {}, onBack = onBack, onNext = onNext, onFinish = onFinish,
                            modifier = Modifier.widthIn(max = 340.dp).fillMaxWidth()
                        )
                    }
                wide -> Row(
                    Modifier.fillMaxWidth().weight(1f),
                    horizontalArrangement = Arrangement.spacedBy(18.dp),
                    verticalAlignment = Alignment.CenterVertically
                ) {
                    Box(Modifier.weight(1f).fillMaxHeight(), contentAlignment = Alignment.Center) {
                        InteractivePreviewStage(isTablet, step, progress, pulse, scrollDemo, maxW * 0.50f, (maxH - 96.dp).coerceAtLeast(170.dp), onTriggerMock)
                    }
                    GuideCard(
                        step, stepIndex, total, null, true, isTablet, isLive = false, compact = true,
                        stepCompleted = stepCompleted, pulse = pulse, previewFilter = previewFilter,
                        onPreviewFilter = onPreviewFilter, onSetTouchMode = {}, onBack = onBack, onNext = onNext, onFinish = onFinish,
                        modifier = Modifier.widthIn(max = minOf(320.dp, maxW * 0.42f)).fillMaxWidth()
                    )
                }
                else -> Column(
                    Modifier.fillMaxWidth().weight(1f),
                    horizontalAlignment = Alignment.CenterHorizontally,
                    verticalArrangement = Arrangement.spacedBy(14.dp)
                ) {
                    GuideCard(
                        step, stepIndex, total, null, false, isTablet, isLive = false, compact = false,
                        stepCompleted = stepCompleted, pulse = pulse, previewFilter = previewFilter,
                        onPreviewFilter = onPreviewFilter, onSetTouchMode = {}, onBack = onBack, onNext = onNext, onFinish = onFinish,
                        modifier = Modifier.widthIn(max = 340.dp).fillMaxWidth()
                    )
                    InteractivePreviewStage(isTablet, step, progress, pulse, scrollDemo, maxW - 36.dp, (maxH * 0.38f).coerceAtLeast(170.dp), onTriggerMock)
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
    maxW: androidx.compose.ui.unit.Dp,
    maxH: androidx.compose.ui.unit.Dp,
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

        if (step.isOpenCanvasStep) {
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
                Icon(
                    when (step) {
                        TutorialStep.GESTURE_THREE_FINGER -> Icons.Outlined.Keyboard
                        TutorialStep.GESTURE_ZOOM_AND_DRAG -> Icons.Outlined.OpenInFull
                        else -> Icons.Outlined.TouchApp
                    },
                    null, tint = Color.White.copy(alpha = 0.90f), modifier = Modifier.size(18.dp)
                )
                Text(words("轻点模拟操作", "Tap to simulate"), color = Color.White.copy(alpha = 0.78f), fontSize = 11.sp)
            }
        }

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
                val hit = ((step == TutorialStep.MODE_TRACKPAD_SWITCH || step == TutorialStep.MODE_FULL_SWITCH) && idx == 3) ||
                    (step == TutorialStep.ROTATE_LANDSCAPE && idx == 1) ||
                    (step == TutorialStep.DISPLAY_AND_FILTERS && idx == 0) ||
                    (step == TutorialStep.CONTROL_CENTER && idx == 2)
                Box(
                    Modifier.weight(1f).fillMaxHeight().clickable(enabled = hit, role = Role.Button, onClick = onTriggerMock),
                    contentAlignment = Alignment.Center
                ) { Icon(icon, null, tint = Color.White.copy(alpha = 0.86f), modifier = Modifier.size(12.dp)) }
            }
        }

        if (step == TutorialStep.LANDSCAPE_LEFT_KEY) {
            Box(Modifier.offset(lTop.left.dp, lTop.top.dp).size(lTop.width.dp, lTop.height.dp).clip(RoundedCornerShape(12.dp)).background(Color.White.copy(alpha = 0.10f)).border(1.5.dp, Color.White.copy(alpha = 0.90f), RoundedCornerShape(12.dp)).clickable(role = Role.Button, onClick = onTriggerMock))
        } else if (step == TutorialStep.LANDSCAPE_RIGHT_KEY) {
            Box(Modifier.offset(lBot.left.dp, lBot.top.dp).size(lBot.width.dp, lBot.height.dp).clip(RoundedCornerShape(12.dp)).background(Color.White.copy(alpha = 0.10f)).border(1.5.dp, Color.White.copy(alpha = 0.90f), RoundedCornerShape(12.dp)).clickable(role = Role.Button, onClick = onTriggerMock))
        } else if (step == TutorialStep.LANDSCAPE_RIGHT_SCROLL) {
            Box(Modifier.offset(rStrip.left.dp, rStrip.top.dp).size(rStrip.width.dp, rStrip.height.dp).clip(RoundedCornerShape(12.dp)).background(Color.White.copy(alpha = 0.10f)).border(1.5.dp, Color.White.copy(alpha = 0.90f), RoundedCornerShape(12.dp)).clickable(role = Role.Button, onClick = onTriggerMock))
        }

        Canvas(Modifier.fillMaxSize()) {
            when (step) {
                TutorialStep.LANDSCAPE_LEFT_KEY -> drawMinimalArrow(this, TutorialArrow(Offset(w * 0.34f, lTop.center.y), Offset(lTop.right + 2f, lTop.center.y), -14f), progress, pulse)
                TutorialStep.LANDSCAPE_RIGHT_KEY -> drawMinimalArrow(this, TutorialArrow(Offset(w * 0.34f, lBot.center.y), Offset(lBot.right + 2f, lBot.center.y), 14f), progress, pulse)
                TutorialStep.LANDSCAPE_RIGHT_SCROLL -> {
                    drawCircle(Color.White.copy(alpha = 0.92f), radius = 4f * d, center = Offset(rStrip.center.x * d, (h * 0.50f + scrollDemo * h * 0.24f) * d))
                    drawMinimalArrow(this, TutorialArrow(Offset(w * 0.68f, h * 0.50f), Offset(rStrip.left - 2f, h * 0.50f), -14f), progress, pulse)
                }
                TutorialStep.MODE_TRACKPAD_SWITCH, TutorialStep.MODE_FULL_SWITCH -> {
                    val slot = Rect(dockLeft + 4f + slotW * 3f, dockTop, dockLeft + 4f + slotW * 4f, dockTop + 24f)
                    drawRoundRect(Color.White.copy(alpha = 0.90f), Offset(slot.left * d, slot.top * d), Size(slot.width * d, slot.height * d), CornerRadius(10f * d, 10f * d), style = Stroke(1.5f * d))
                }
                TutorialStep.ROTATE_LANDSCAPE -> {
                    val slot = Rect(dockLeft + 4f + slotW, dockTop, dockLeft + 4f + slotW * 2f, dockTop + 24f)
                    drawRoundRect(Color.White.copy(alpha = 0.90f), Offset(slot.left * d, slot.top * d), Size(slot.width * d, slot.height * d), CornerRadius(10f * d, 10f * d), style = Stroke(1.5f * d))
                }
                TutorialStep.DISPLAY_AND_FILTERS -> {
                    val slot = Rect(dockLeft + 4f, dockTop, dockLeft + 4f + slotW, dockTop + 24f)
                    drawRoundRect(Color.White.copy(alpha = 0.90f), Offset(slot.left * d, slot.top * d), Size(slot.width * d, slot.height * d), CornerRadius(10f * d, 10f * d), style = Stroke(1.5f * d))
                }
                TutorialStep.CONTROL_CENTER -> {
                    val slot = Rect(dockLeft + 4f + slotW * 2f, dockTop, dockLeft + 4f + slotW * 3f, dockTop + 24f)
                    drawRoundRect(Color.White.copy(alpha = 0.90f), Offset(slot.left * d, slot.top * d), Size(slot.width * d, slot.height * d), CornerRadius(10f * d, 10f * d), style = Stroke(1.5f * d))
                }
                else -> Unit
            }
        }
    }
}
