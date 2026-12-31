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
import androidx.compose.ui.AbsoluteAlignment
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
import androidx.compose.ui.layout.onSizeChanged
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
    const val KEY_COMPLETED = "remote.tutorial.v10.completed"
}

/** Live observable state & interaction tokens wired from StreamScreen so the 4-chapter,
 * 15-step walkthrough advances automatically when the user performs each real action. */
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
    DISPLAY_QUALITY,
    DISPLAY_FILTER,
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
            DISPLAY_QUALITY, DISPLAY_FILTER, CONTROL_CENTER, ORB_DISPLAYS_AND_DONE ->
                words("四 · 画质、滤镜与多屏", "4 · Quality, Filters & Displays")
        }

    fun prefersTop(panel: StreamPanel?): Boolean = when (this) {
        MODE_DIRECT, MODE_TRACKPAD_TRY, LANDSCAPE_LEFT_KEY, LANDSCAPE_RIGHT_KEY,
        LANDSCAPE_RIGHT_SCROLL, GESTURE_ZOOM_AND_DRAG, GESTURE_THREE_FINGER -> true
        DISPLAY_QUALITY, DISPLAY_FILTER -> panel == StreamPanel.DISPLAY
        else -> false
    }

    fun isOpenCanvas(landscape: Boolean): Boolean =
        this == MODE_DIRECT || this == GESTURE_ZOOM_AND_DRAG || this == GESTURE_THREE_FINGER ||
            (!landscape && (this == LANDSCAPE_LEFT_KEY || this == LANDSCAPE_RIGHT_KEY))
}

private data class TutorialTarget(
    val rect: Rect,
    val cornerDp: Float,
    val slotOffset: Float = 0f,
    val showScrollDot: Boolean = false,
    val isCanvas: Boolean = false,
    val showArrow: Boolean = true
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
    bottomInsetDp: Float = 0f,
    onClosePanel: () -> Unit = {},
    onRevealFilter: () -> Unit = {},
    onRotate: () -> Unit = {},
    onSetTouchMode: (TouchControlMode) -> Unit = {},
    onBannerBottomClearance: (Float) -> Unit = {},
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
    var revealedFilterForStep by remember(stepIndex) { mutableStateOf(false) }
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
            when (step) {
                TutorialStep.MODE_DIRECT -> if (ctx.touchMode != TouchControlMode.DIRECT_TOUCH) onSetTouchMode(TouchControlMode.DIRECT_TOUCH)
                TutorialStep.MODE_TRACKPAD_TRY -> if (ctx.touchMode != TouchControlMode.TRACKPAD_RELATIVE) onSetTouchMode(TouchControlMode.TRACKPAD_RELATIVE)
                TutorialStep.LANDSCAPE_LEFT_KEY, TutorialStep.LANDSCAPE_RIGHT_KEY, TutorialStep.LANDSCAPE_RIGHT_SCROLL ->
                    if (ctx.touchMode != TouchControlMode.FULL_TRACKPAD) onSetTouchMode(TouchControlMode.FULL_TRACKPAD)
                TutorialStep.ROTATE_LANDSCAPE -> if (landscape) complete(false)
                else -> Unit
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

    LaunchedEffect(stepIndex, liveContext?.panel) {
        val ctx = liveContext ?: return@LaunchedEffect
        if (step == TutorialStep.DISPLAY_FILTER) {
            if (ctx.panel == StreamPanel.DISPLAY && !revealedFilterForStep) {
                revealedFilterForStep = true
                delay(120)
                onRevealFilter()
            } else if (ctx.panel != StreamPanel.DISPLAY) {
                revealedFilterForStep = false
            }
        }
    }

    LaunchedEffect(liveContext, stepIndex, landscape) {
        val ctx = liveContext ?: return@LaunchedEffect
        if (stepCompleted) return@LaunchedEffect
        when (step) {
            TutorialStep.MODE_DIRECT -> if (
                ctx.leftClickToken > baseLeft || ctx.rightClickToken > baseRight ||
                ctx.scrollToken > baseScroll || abs(ctx.zoom - baseZoom) > 0.06f || ctx.dragToken > baseDrag
            ) complete(false)
            TutorialStep.MODE_TRACKPAD_SWITCH -> if (ctx.touchMode == TouchControlMode.TRACKPAD_RELATIVE) complete(true)
            TutorialStep.MODE_TRACKPAD_TRY -> if (
                ctx.moveToken > baseMove || ctx.scrollToken > baseScroll ||
                ctx.leftClickToken > baseLeft || ctx.rightClickToken > baseRight || ctx.dragToken > baseDrag
            ) complete(false)
            TutorialStep.MODE_FULL_SWITCH -> if (ctx.touchMode == TouchControlMode.FULL_TRACKPAD) complete(true)
            TutorialStep.ROTATE_LANDSCAPE -> if (landscape) complete(false)
            TutorialStep.LANDSCAPE_LEFT_KEY -> if (ctx.leftClickToken > baseLeft) complete(false)
            TutorialStep.LANDSCAPE_RIGHT_KEY -> if (ctx.rightClickToken > baseRight) complete(false)
            TutorialStep.LANDSCAPE_RIGHT_SCROLL -> if (ctx.scrollToken > baseScroll) complete(false)
            TutorialStep.GESTURE_ZOOM_AND_DRAG -> if (
                abs(ctx.zoom - baseZoom) > 0.06f || ctx.dragToken > baseDrag || ctx.rightClickToken > baseRight
            ) complete(false)
            TutorialStep.GESTURE_THREE_FINGER -> if (ctx.keyboardToken > baseKeyboard || ctx.threeFingerToken > baseThreeFinger) complete(false)
            TutorialStep.DISPLAY_QUALITY -> {
                val changed = ctx.backdrop != baseBackdrop ||
                    ctx.fps != baseFps || ctx.preset != basePreset ||
                    ctx.bitrateKbps != baseBitrate || ctx.fitWindow != baseFit
                if (changed) complete(false)
            }
            TutorialStep.DISPLAY_FILTER -> {
                if (ctx.filterToken > baseFilter) complete(true)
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
            if (step == TutorialStep.MODE_TRACKPAD_SWITCH || step == TutorialStep.MODE_FULL_SWITCH || step == TutorialStep.DISPLAY_QUALITY || step == TutorialStep.CONTROL_CENTER) {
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
            onRotate = onRotate,
            onSetTouchMode = {
                onSetTouchMode(it)
                if (step == TutorialStep.MODE_FULL_SWITCH && it == TouchControlMode.FULL_TRACKPAD) complete(true)
            },
            onCompleteOverview = {
                stepCompleted = true
                haptic.performHapticFeedback(HapticFeedbackType.LongPress)
            },
            onBannerBottomClearance = onBannerBottomClearance,
            bottomInsetDp = bottomInsetDp,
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
    onRotate: () -> Unit,
    onSetTouchMode: (TouchControlMode) -> Unit,
    onCompleteOverview: () -> Unit,
    onBannerBottomClearance: (Float) -> Unit = {},
    bottomInsetDp: Float = 0f,
    onBack: () -> Unit,
    onNext: (Boolean) -> Unit,
    onFinish: () -> Unit
) {
    DisposableEffect(Unit) { onDispose { onBannerBottomClearance(0f) } }
    if (step == TutorialStep.ORB_DISPLAYS_AND_DONE && ctx.showingOverview) {
        LaunchedEffect(Unit) { onBannerBottomClearance(0f) }
        Box(Modifier.fillMaxSize().displayCutoutPadding().navigationBarsPadding().padding(bottom = 18.dp), contentAlignment = Alignment.BottomCenter) {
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
    var overlayCoords by remember { mutableStateOf<LayoutCoordinates?>(null) }
    var measuredCardRect by remember(stepIndex, landscape) { mutableStateOf<Rect?>(null) }
    BoxWithConstraints(Modifier.fillMaxSize().onGloballyPositioned { overlayCoords = it }) {
        val wDp = maxWidth.value
        val hDp = maxHeight.value
        // LiveInteractiveOverlay sits inside StreamScreen's safeInsets-padded Box, so top, 3-button
        // bottom nav, and lateral nav bars are already consumed; horizontal cutouts and the
        // bottom gesture indicator remain unconsumed.
        val safeTop = 0f
        val safeBottom = bottomInsetDp.coerceAtLeast(0f)
        val safeLeft = dock.cutoutRect?.takeIf { it.center.x < wDp * 0.5f }?.right?.coerceAtLeast(0f) ?: 0f
        val safeRight = dock.cutoutRect?.takeIf { it.center.x >= wDp * 0.5f }?.let { (wDp - it.left).coerceAtLeast(0f) } ?: 0f

        val targets = remember(dock, ctx, landscape, wDp, hDp, step) {
            liveTargets(dock, ctx, landscape, wDp, hDp, step)
        }
        val arrowTargets = targets.filter { !it.isCanvas && it.showArrow }
        val avoidRects = buildList {
            addAll(targets.map { it.rect })
            dock.cutoutRect?.let { add(it) }
            if (step == TutorialStep.MODE_TRACKPAD_TRY && landscape) {
                dock.bar?.let { add(it) }
                dock.fold?.let { add(it) }
            }
        }
        val tier = when (step) {
            TutorialStep.WELCOME, TutorialStep.MODE_TRACKPAD_TRY, TutorialStep.GESTURE_ZOOM_AND_DRAG -> 2
            TutorialStep.MODE_DIRECT, TutorialStep.GESTURE_THREE_FINGER, TutorialStep.ORB_DISPLAYS_AND_DONE -> 1
            TutorialStep.LANDSCAPE_LEFT_KEY, TutorialStep.LANDSCAPE_RIGHT_KEY -> if (landscape) 0 else 1
            TutorialStep.MODE_FULL_SWITCH -> if (ctx.panel == StreamPanel.INPUT) 0 else 1
            TutorialStep.DISPLAY_QUALITY, TutorialStep.DISPLAY_FILTER -> if (ctx.panel == StreamPanel.DISPLAY) 1 else 0
            TutorialStep.CONTROL_CENTER -> if (ctx.panel == StreamPanel.CONTROLS) 1 else 0
            else -> 0
        }
        val fs = density.fontScale.coerceIn(1f, 1.8f)
        val isCompact = landscape || hDp < 450f
        val hasPortraitOpenPanel = !landscape && ctx.panel != null && (
            step == TutorialStep.MODE_TRACKPAD_SWITCH || step == TutorialStep.MODE_FULL_SWITCH ||
                step == TutorialStep.DISPLAY_QUALITY || step == TutorialStep.DISPLAY_FILTER ||
                step == TutorialStep.CONTROL_CENTER
            )
        val prefW = if (hasPortraitOpenPanel) minOf(334f, wDp - 36f) else if (landscape) when (tier) {
            0 -> minOf(if (fs >= 1.3f) 268f else 244f, maxOf(216f, wDp * 0.30f))
            1 -> minOf(296f, maxOf(236f, wDp * 0.35f))
            else -> minOf(326f, maxOf(254f, wDp * 0.38f))
        } else when (tier) {
            0 -> minOf(if (fs >= 1.3f) 304f else 268f, wDp - 36f)
            1 -> minOf(312f, wDp - 36f)
            else -> minOf(334f, wDp - 36f)
        }
        val prefH = if (hasPortraitOpenPanel) minOf(228f, maxOf(176f, hDp * 0.28f + (fs - 1f) * 32f)) else if (landscape) when (tier) {
            0 -> minOf(220f, maxOf(164f, hDp * 0.56f + (fs - 1f) * 32f))
            1 -> minOf(266f, maxOf(176f, hDp * 0.70f + (fs - 1f) * 28f))
            else -> minOf(280f, maxOf(188f, hDp * 0.74f + (fs - 1f) * 28f))
        } else when (tier) {
            0 -> minOf(216f, maxOf(168f, hDp * 0.30f + (fs - 1f) * 44f))
            1 -> minOf(276f, maxOf(184f, hDp * 0.40f + (fs - 1f) * 40f))
            else -> minOf(308f, maxOf(206f, hDp * 0.44f + (fs - 1f) * 40f))
        }
        val wantsTop = step.prefersTop(ctx.panel)
        val cardRect = TutorialCardLayout.place(wDp, hDp, safeTop, safeBottom, safeLeft, safeRight, landscape, avoidRects, prefW, prefH, preferTop = wantsTop)
        val openPanelTarget = ctx.panel != null && targets.any { !it.isCanvas && cardRect.overlaps(it.rect) }
        val bannerMode = openPanelTarget && (
            step == TutorialStep.MODE_TRACKPAD_SWITCH || step == TutorialStep.MODE_FULL_SWITCH ||
                step == TutorialStep.DISPLAY_QUALITY || step == TutorialStep.DISPLAY_FILTER ||
                step == TutorialStep.CONTROL_CENTER
            )
        var measuredBannerDp by remember { mutableFloatStateOf(0f) }
        val estBannerH = maxOf(measuredBannerDp, 12f + maxOf(34f, (15f + 13.5f) * fs))
        val bannerTopDp = hDp - safeBottom - 6f - estBannerH
        val reportedBannerClearance = if (bannerMode && dock.panel.bottom > bannerTopDp) {
            dock.panel.bottom - bannerTopDp + 12f
        } else 0f
        LaunchedEffect(reportedBannerClearance) { onBannerBottomClearance(reportedBannerClearance) }
        if (bannerMode) {
            val (bTitle, bDetail) = stepCopy(step, ctx, true, landscape)
            val shouldClose = step == TutorialStep.MODE_TRACKPAD_SWITCH || step == TutorialStep.MODE_FULL_SWITCH || step == TutorialStep.DISPLAY_FILTER || step == TutorialStep.CONTROL_CENTER
            val d = density.density.coerceAtLeast(0.1f)
            Box(
                Modifier.fillMaxSize().displayCutoutPadding().navigationBarsPadding().padding(horizontal = 10.dp, vertical = 6.dp),
                contentAlignment = Alignment.BottomCenter
            ) {
                Row(
                    Modifier
                        .fillMaxWidth()
                        .onSizeChanged { measuredBannerDp = it.height / d }
                        .clip(RoundedCornerShape(14.dp))
                        .background(MaterialTheme.colorScheme.surface.copy(alpha = 0.96f))
                        .border(0.8.dp, MaterialTheme.colorScheme.outlineVariant, RoundedCornerShape(14.dp))
                        .padding(horizontal = 10.dp, vertical = 6.dp),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(6.dp)
                ) {
                    Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(1.dp)) {
                        Text(bTitle, fontSize = 12.sp, lineHeight = 15.sp, letterSpacing = 0.sp, fontWeight = FontWeight.SemiBold, maxLines = 1, overflow = TextOverflow.Ellipsis)
                        Text(bDetail, fontSize = 10.5.sp, lineHeight = 13.5.sp, letterSpacing = 0.sp, color = MaterialTheme.colorScheme.onSurfaceVariant, maxLines = 1, overflow = TextOverflow.Ellipsis)
                    }
                    Box(
                        Modifier
                            .clip(CircleShape)
                            .clickable(role = Role.Button, onClick = onFinish)
                            .padding(horizontal = 6.dp, vertical = 5.dp)
                    ) {
                        Text(words("跳过", "Skip"), color = MaterialTheme.colorScheme.onSurfaceVariant, fontSize = 11.sp, lineHeight = 14.sp, letterSpacing = 0.sp, fontWeight = FontWeight.Medium, maxLines = 1)
                    }
                    PrimaryPill(words("继续", "Next"), compact = true) { onNext(shouldClose) }
                }
            }
            return@BoxWithConstraints
        }
        val arrowCardRect = measuredCardRect?.takeIf {
            it.width > 10f && it.height > 10f &&
                Rect(cardRect.left - 4f, cardRect.top - 4f, cardRect.right + 4f, cardRect.bottom + 4f).contains(it.center)
        } ?: cardRect
        val arrows = arrowTargets.map { TutorialCardLayout.arrowAnchor(arrowCardRect, it.rect, it.slotOffset) }

        // Touch-passthrough even-odd scrim (NO dimming veil on open-canvas gesture steps!)
        Canvas(Modifier.fillMaxSize()) {
            val d = density.density
            if (!step.isOpenCanvas(landscape)) {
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

            // Delicate non-hit-testing touch cue on Direct Touch open-canvas step.
            if (step == TutorialStep.MODE_DIRECT && dock.canvas.bottom > cardRect.bottom + 72f) {
                val cueY = minOf(maxOf(cardRect.bottom + 48f, hDp * 0.56f), dock.canvas.bottom - 40f)
                val cueCenter = Offset(dock.canvas.center.x * d, cueY * d)
                drawCircle(
                    Color.White.copy(alpha = 0.24f + 0.48f * pulse),
                    radius = (12f + 9f * pulse) * d,
                    center = cueCenter,
                    style = Stroke(width = 1.5f * d)
                )
                drawCircle(Color.White.copy(alpha = 0.86f), radius = 4.5f * d, center = cueCenter)
            }

            // Inner accent spotlight clipped to the open Display panel bounds around `画面滤镜`.
            if (step == TutorialStep.DISPLAY_FILTER && ctx.panel == StreamPanel.DISPLAY) {
                val f = ctx.measuredFrames["display.filter"]
                val p = ctx.measuredFrames["panel.open"]
                if (f != null && p != null) {
                    val vis = f.intersect(Rect(p.left + 4f, p.top + 4f, p.right - 4f, p.bottom - 4f))
                    if (vis.width > 40f && vis.height >= 24f) {
                        val ringLeft = (vis.left - 4f) * d
                        val ringTop = (vis.top - 2f) * d
                        val ringW = (vis.width + 8f) * d
                        val ringH = (vis.height + 4f) * d
                        val ringCorner = CornerRadius(12f * d, 12f * d)
                        drawRoundRect(
                            Color(0xFF0A84FF).copy(alpha = 0.10f),
                            topLeft = Offset(ringLeft, ringTop),
                            size = Size(ringW, ringH),
                            cornerRadius = ringCorner
                        )
                        drawRoundRect(
                            Color(0xFF0A84FF),
                            topLeft = Offset(ringLeft, ringTop),
                            size = Size(ringW, ringH),
                            cornerRadius = ringCorner,
                            style = Stroke(width = 2f * d)
                        )
                    }
                }
            }
        }

        Box(
            Modifier
                .align(AbsoluteAlignment.TopLeft)
                .absoluteOffset(x = cardRect.left.dp, y = cardRect.top.dp)
                .size(cardRect.width.dp, cardRect.height.dp),
            contentAlignment = if (wantsTop) Alignment.TopCenter else Alignment.Center
        ) {
            GuideCard(
                step = step,
                stepIndex = stepIndex,
                total = total,
                ctx = ctx,
                landscape = landscape,
                isTablet = isTablet,
                isLive = true,
                compact = isCompact || cardRect.width < 236f || cardRect.height < 185f,
                stepCompleted = stepCompleted,
                pulse = pulse,
                previewFilter = previewFilter,
                onPreviewFilter = onPreviewFilter,
                onRotate = onRotate,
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
        TutorialStep.WELCOME, TutorialStep.MODE_DIRECT,
        TutorialStep.GESTURE_ZOOM_AND_DRAG, TutorialStep.GESTURE_THREE_FINGER -> emptyList()
        TutorialStep.MODE_TRACKPAD_TRY -> {
            val canvas = dock.canvas
            val canShowPad = canvas.height >= (if (landscape) 116f else 230f) && canvas.width > 1f
            val padFrame = m["pad.surface"] ?: if (canShowPad) {
                if (landscape) {
                    val right = minOf(180f, canvas.width * 0.40f)
                    val margin = DockLayout.GAP
                    val rw = maxOf(44f, right - margin * 2f - TrackpadLayout.STRIP)
                    val rx = canvas.right - right + margin
                    Rect(rx, canvas.top + 8f, rx + rw, canvas.bottom - 8f)
                } else {
                    val bottom = minOf(260f, canvas.height * 0.34f)
                    val surface = (bottom - DockLayout.GAP).coerceAtLeast(0f)
                    val margin = 12f
                    val pw = maxOf(44f, canvas.width - margin * 2f - TrackpadLayout.STRIP)
                    val py = canvas.bottom - surface
                    Rect(canvas.left + margin, py + 8f, canvas.left + margin + pw, canvas.bottom)
                }
            } else null
            val stripFrame = m["pad.scrollStrip"] ?: if (canShowPad) {
                val margin = if (landscape) DockLayout.GAP else 12f
                val sx = canvas.right - margin - TrackpadLayout.STRIP
                if (landscape) {
                    Rect(sx, canvas.top + 8f, sx + TrackpadLayout.STRIP, canvas.bottom - 8f)
                } else {
                    val bottom = minOf(260f, canvas.height * 0.34f)
                    val surface = (bottom - DockLayout.GAP).coerceAtLeast(0f)
                    val py = canvas.bottom - surface
                    Rect(sx, py + 8f, sx + TrackpadLayout.STRIP, canvas.bottom)
                }
            } else null
            buildList {
                padFrame?.let { add(TutorialTarget(Rect(it.left - 2f, it.top - 2f, it.right + 2f, it.bottom + 2f), 20f, showArrow = true)) }
                stripFrame?.let { add(TutorialTarget(Rect(it.left - 2f, it.top - 2f, it.right + 2f, it.bottom + 2f), 20f, showScrollDot = true, showArrow = false)) }
            }
        }
        TutorialStep.MODE_TRACKPAD_SWITCH, TutorialStep.MODE_FULL_SWITCH -> when {
            ctx.panel == StreamPanel.INPUT -> panelTarget(isDisplay = false, isInput = true)
            landscape && ctx.dockFolded -> circleTarget("dock.orb", dock.fold)
            else -> rectTarget("dock.input", dock.barItemRect(if (landscape) 2 else 3, landscape))
        }
        TutorialStep.ROTATE_LANDSCAPE -> if (landscape) emptyList() else rectTarget("dock.rotate", dock.barItemRect(1, false))
        TutorialStep.LANDSCAPE_LEFT_KEY -> if (!landscape) emptyList() else listOf(TutorialTarget(m["bezel.leftKey"] ?: dock.leftKey ?: Rect(0f, 0f, maxOf(44f, dock.leftBezel), h * 0.5f), 10f, slotOffset = -10f))
        TutorialStep.LANDSCAPE_RIGHT_KEY -> if (!landscape) emptyList() else listOf(TutorialTarget(m["bezel.rightKey"] ?: dock.rightKey ?: Rect(0f, h * 0.5f, maxOf(44f, dock.leftBezel), h), 10f, slotOffset = 10f))
        TutorialStep.LANDSCAPE_RIGHT_SCROLL ->
            if (landscape) listOf(TutorialTarget(m["bezel.rightScroll"] ?: dock.rightScroll ?: Rect(w - maxOf(44f, dock.rightBezel), 0f, w, h), 10f, showScrollDot = true))
            else listOf(TutorialTarget(Rect(dock.canvas.right - 48f, dock.canvas.top + 6f, dock.canvas.right - 4f, maxOf(dock.canvas.top + 86f, dock.canvas.bottom - 6f)), 12f, showScrollDot = true))
        TutorialStep.DISPLAY_QUALITY, TutorialStep.DISPLAY_FILTER -> when {
            ctx.panel == StreamPanel.DISPLAY -> panelTarget(isDisplay = true, isInput = false)
            landscape && ctx.dockFolded -> circleTarget("dock.orb", dock.fold)
            else -> rectTarget("dock.display", dock.barItemRect(0, landscape))
        }
        TutorialStep.CONTROL_CENTER -> when {
            ctx.panel == StreamPanel.CONTROLS -> panelTarget(isDisplay = false, isInput = false)
            landscape && ctx.dockFolded -> circleTarget("dock.orb", dock.fold)
            else -> circleTarget("dock.controls", dock.barItemRect(if (landscape) 1 else 2, landscape))
        }
        TutorialStep.ORB_DISPLAYS_AND_DONE -> when {
            (m["dock.allDisplays"] ?: dock.allDisplays) != null -> circleTarget("dock.allDisplays", dock.allDisplays)
            landscape && (m["dock.orb"] ?: dock.fold) != null -> circleTarget("dock.orb", dock.fold)
            else -> emptyList()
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
    onRotate: () -> Unit = {},
    onSetTouchMode: (TouchControlMode) -> Unit,
    onBack: () -> Unit,
    onNext: (Boolean) -> Unit,
    onFinish: () -> Unit,
    modifier: Modifier = Modifier
) {
    val (title, detail) = stepCopy(step, ctx, isLive, landscape)
    val waiting = if (!isLive) step != TutorialStep.WELCOME && step != TutorialStep.ORB_DISPLAYS_AND_DONE && step != TutorialStep.CONTROL_CENTER
    else when (step) {
        TutorialStep.WELCOME, TutorialStep.ORB_DISPLAYS_AND_DONE -> false
        TutorialStep.CONTROL_CENTER -> ctx?.panel != StreamPanel.CONTROLS
        else -> true
    }
    val scheme = MaterialTheme.colorScheme
    val cardShape = RoundedCornerShape(20.dp)
    val tightPanel = isLive && !compact && ctx?.panel != null
    val fontScale = LocalDensity.current.fontScale

    BoxWithConstraints(modifier) {
        val ultraShort = maxHeight < 155.dp
        val outerScroll = maxHeight < 142.dp && fontScale >= 1.4f
        Column(
            Modifier
                .fillMaxWidth()
                .clip(cardShape)
                .background(scheme.surface.copy(alpha = 0.94f))
                .border(0.8.dp, scheme.outlineVariant.copy(alpha = 0.7f), cardShape)
                .then(if (outerScroll) Modifier.verticalScroll(rememberScrollState()) else Modifier)
                .padding(if (ultraShort) 10.dp else if (tightPanel || compact) 12.dp else 16.dp),
            verticalArrangement = Arrangement.spacedBy(if (ultraShort) 5.dp else if (tightPanel || compact) 6.dp else 10.dp)
        ) {
            Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
                Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
                    Text(step.chapterLabel, color = scheme.onSurfaceVariant, fontSize = 11.sp, lineHeight = 14.sp, letterSpacing = 0.sp, fontWeight = FontWeight.SemiBold, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f))
                    if (stepCompleted) {
                        Row(
                            Modifier
                                .clip(CircleShape)
                                .background(scheme.primary.copy(alpha = 0.12f))
                                .padding(horizontal = 8.dp, vertical = 2.dp),
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.spacedBy(3.dp)
                        ) {
                            Icon(Icons.Outlined.Check, null, tint = scheme.primary, modifier = Modifier.size(12.dp))
                            Text(words("已完成", "Done"), color = scheme.primary, fontSize = 11.sp, lineHeight = 14.sp, letterSpacing = 0.sp, fontWeight = FontWeight.SemiBold)
                        }
                    } else {
                        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(5.dp)) {
                            if (waiting) {
                                Box(Modifier.size(5.5.dp).clip(CircleShape).background(scheme.primary.copy(alpha = 0.35f + 0.65f * pulse)))
                            }
                            Text("${stepIndex + 1}/$total", color = scheme.onSurfaceVariant, fontSize = 11.sp, lineHeight = 14.sp, letterSpacing = 0.sp, fontWeight = FontWeight.Medium)
                        }
                    }
                }
                LinearProgressIndicator(
                    progress = { (stepIndex + 1).toFloat() / total.toFloat() },
                    modifier = Modifier.fillMaxWidth().height(3.dp).clip(CircleShape),
                    color = scheme.primary,
                    trackColor = scheme.onSurface.copy(alpha = 0.08f)
                )
            }

            Column(
                if (outerScroll) Modifier.fillMaxWidth() else Modifier.weight(1f, fill = false).fillMaxWidth().verticalScroll(rememberScrollState()),
                verticalArrangement = Arrangement.spacedBy(if (ultraShort) 5.dp else if (tightPanel || compact) 6.dp else 9.dp)
            ) {
                Text(title, color = scheme.onSurface, fontSize = if (compact) 15.sp else 17.sp, lineHeight = if (compact) 19.sp else 21.sp, letterSpacing = 0.sp, fontWeight = FontWeight.SemiBold, maxLines = 2, overflow = TextOverflow.Ellipsis)
                Text(
                    detail,
                    color = scheme.onSurface.copy(alpha = 0.78f),
                    fontSize = if (tightPanel || compact) 13.5.sp else 14.5.sp,
                    lineHeight = if (tightPanel || compact) 18.sp else 21.sp,
                    letterSpacing = 0.sp
                )
                StepAuxiliary(step, ctx, landscape, isTablet, isLive, previewFilter, onPreviewFilter, onRotate, onSetTouchMode)
            }

            val shouldClose = step == TutorialStep.MODE_TRACKPAD_SWITCH || step == TutorialStep.MODE_FULL_SWITCH || step == TutorialStep.DISPLAY_FILTER || step == TutorialStep.CONTROL_CENTER
            val skipShort = compact || fontScale >= 1.3f
            @OptIn(ExperimentalLayoutApi::class)
            FlowRow(
                Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.spacedBy(6.dp, Alignment.End),
                verticalArrangement = Arrangement.spacedBy(4.dp)
            ) {
                if (stepIndex > 0) {
                    Box(
                        Modifier
                            .size(if (compact) 28.dp else 32.dp)
                            .clip(CircleShape)
                            .background(scheme.onSurface.copy(alpha = 0.08f))
                            .clickable(role = Role.Button, onClick = onBack),
                        contentAlignment = Alignment.Center
                    ) {
                        Icon(Icons.Outlined.KeyboardArrowUp, words("上一步", "Back"), tint = scheme.onSurfaceVariant, modifier = Modifier.size(if (compact) 16.dp else 18.dp))
                    }
                }
                if (step == TutorialStep.ORB_DISPLAYS_AND_DONE) {
                    PrimaryPill(if (skipShort) words("完成", "Done") else words("完成并开始使用", "Done"), compact = compact, onClick = onFinish)
                } else {
                    Box(
                        Modifier
                            .clip(CircleShape)
                            .clickable(role = Role.Button, onClick = onFinish)
                            .padding(horizontal = if (compact) 5.dp else 10.dp, vertical = if (compact) 5.dp else 7.dp)
                    ) {
                        Text(if (skipShort) words("跳过", "Skip") else words("跳过教程", "Skip"), color = scheme.onSurfaceVariant, fontSize = if (compact) 11.sp else 13.sp, lineHeight = if (compact) 14.sp else 16.sp, letterSpacing = 0.sp, fontWeight = FontWeight.Medium, maxLines = 1, overflow = TextOverflow.Ellipsis)
                    }
                    val nextLabel = when {
                        step == TutorialStep.WELCOME -> words("开始体验", "Start")
                        step == TutorialStep.DISPLAY_QUALITY && ctx?.panel == StreamPanel.DISPLAY -> if (skipShort) words("试滤镜", "Filters") else words("继续 · 试滤镜", "Continue · Filters")
                        else -> if (skipShort) words("继续", "Next") else words("继续", "Continue")
                    }
                    PrimaryPill(nextLabel, compact = compact) { onNext(shouldClose) }
                }
            }
        }
    }
}

@Composable
private fun PrimaryPill(label: String, compact: Boolean = false, onClick: () -> Unit) {
    Box(
        Modifier
            .clip(CircleShape)
            .background(MaterialTheme.colorScheme.primary)
            .clickable(role = Role.Button, onClick = onClick)
            .padding(horizontal = if (compact) 10.dp else 16.dp, vertical = if (compact) 5.5.dp else 7.5.dp)
    ) {
        Text(label, color = MaterialTheme.colorScheme.onPrimary, fontSize = if (compact) 12.sp else 13.sp, lineHeight = if (compact) 15.sp else 16.sp, letterSpacing = 0.sp, fontWeight = FontWeight.SemiBold, maxLines = 1, overflow = TextOverflow.Ellipsis)
    }
}

@Composable
private fun GestureChip(key: String, value: String, modifier: Modifier = Modifier) {
    val scheme = MaterialTheme.colorScheme
    @OptIn(ExperimentalLayoutApi::class)
    FlowRow(
        modifier
            .clip(RoundedCornerShape(10.dp))
            .background(scheme.onSurface.copy(alpha = 0.06f))
            .padding(horizontal = 10.dp, vertical = 6.dp),
        horizontalArrangement = Arrangement.spacedBy(4.dp),
        verticalArrangement = Arrangement.spacedBy(2.dp)
    ) {
        Text(key, color = scheme.onSurface, fontSize = 11.sp, lineHeight = 14.sp, letterSpacing = 0.sp, fontWeight = FontWeight.SemiBold, maxLines = 1, overflow = TextOverflow.Ellipsis)
        Text(value, color = scheme.onSurfaceVariant, fontSize = 11.sp, lineHeight = 14.sp, letterSpacing = 0.sp, maxLines = 2, overflow = TextOverflow.Ellipsis)
    }
}

@Composable
private fun LandscapeBezelDiagram(highlightTop: Boolean) {
    val scheme = MaterialTheme.colorScheme
    Row(
        Modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(12.dp))
            .background(scheme.onSurface.copy(alpha = 0.045f))
            .padding(horizontal = 8.dp, vertical = 6.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(10.dp)
    ) {
        CompositionLocalProvider(androidx.compose.ui.platform.LocalLayoutDirection provides LayoutDirection.Ltr) {
        Row(
            Modifier
                .size(74.dp, 42.dp)
                .clip(RoundedCornerShape(8.dp))
                .background(scheme.onSurface.copy(alpha = 0.06f))
                .border(1.dp, scheme.onSurface.copy(alpha = 0.18f), RoundedCornerShape(8.dp))
                .padding(horizontal = 4.dp, vertical = 4.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(4.dp)
        ) {
            Column(verticalArrangement = Arrangement.spacedBy(2.dp)) {
                Box(Modifier.size(12.dp, 15.dp).clip(RoundedCornerShape(3.dp)).background(if (highlightTop) scheme.primary else scheme.onSurface.copy(alpha = 0.10f)))
                Box(Modifier.size(12.dp, 15.dp).clip(RoundedCornerShape(3.dp)).background(if (!highlightTop) scheme.primary else scheme.onSurface.copy(alpha = 0.10f)))
            }
            Box(Modifier.weight(1f).fillMaxHeight().clip(RoundedCornerShape(3.dp)).background(scheme.onSurface.copy(alpha = 0.08f)))
        }
        }
        Column(verticalArrangement = Arrangement.spacedBy(2.dp)) {
            Text(
                if (highlightTop) words("横屏左上 · 左键", "Landscape top-left · Left")
                else words("横屏左下 · 右键", "Landscape bottom-left · Right"),
                color = scheme.onSurface, fontSize = 11.5.sp, fontWeight = FontWeight.SemiBold
            )
            Text(
                if (highlightTop) words("左侧边框上半区按下即触发", "Upper half of the left bezel")
                else words("左侧边框下半区按下即触发", "Lower half of the left bezel"),
                color = scheme.onSurfaceVariant, fontSize = 11.sp
            )
        }
    }
}

@Composable
private fun StepAuxiliary(
    step: TutorialStep,
    ctx: TutorialLiveContext?,
    landscape: Boolean,
    isTablet: Boolean,
    isLive: Boolean,
    previewFilter: Int,
    onPreviewFilter: (Int) -> Unit,
    onRotate: () -> Unit,
    onSetTouchMode: (TouchControlMode) -> Unit
) {
    val scheme = MaterialTheme.colorScheme
    when (step) {
        TutorialStep.WELCOME -> {
            Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
                listOf(
                    words("三种输入模式：轻点单击 + 小按钮智能吸附", "3 input modes: tap-to-click & TapMagnet"),
                    words("横屏隐形侧边键 + 120 Hz 电脑级惯性滚轮", "Edge keys + 120 Hz inertia scroll"),
                    words("无损捏合缩放、轻震拖动与三指手势", "Pinch zoom, haptic drag & 3-finger gestures"),
                    words("本机 6 种护眼滤镜、切线路、麦克风与真多屏", "6 local filters, routes, mic & All Displays")
                ).forEachIndexed { idx, label ->
                    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(7.dp)) {
                        Box(
                            Modifier.sizeIn(minWidth = 18.dp, minHeight = 18.dp).clip(CircleShape).background(scheme.primary.copy(alpha = 0.12f)).padding(horizontal = 3.dp),
                            contentAlignment = Alignment.Center
                        ) { Text("${idx + 1}", color = scheme.primary, fontSize = 11.sp, lineHeight = 14.sp, letterSpacing = 0.sp, fontWeight = FontWeight.SemiBold) }
                        Text(label, color = scheme.onSurface, fontSize = 12.sp, fontWeight = FontWeight.Medium)
                    }
                }
            }
        }
        TutorialStep.MODE_TRACKPAD_TRY -> {
            val fs = LocalDensity.current.fontScale.coerceAtLeast(1f)
            BoxWithConstraints(Modifier.fillMaxWidth()) {
                if (maxWidth.value / fs < 268f) {
                    Column(verticalArrangement = Arrangement.spacedBy(5.dp)) {
                        GestureChip(words("轻点 (Tap)", "Tap"), words("单击", "Click"), Modifier.fillMaxWidth())
                        GestureChip(words("连点两下", "2× tap"), words("双击", "Double"), Modifier.fillMaxWidth())
                        GestureChip(words("双指轻点", "2-finger"), words("右键", "Right"), Modifier.fillMaxWidth())
                        GestureChip(words("单指滑动", "Slide"), words("移指针/滚页", "Move/Scroll"), Modifier.fillMaxWidth())
                    }
                } else {
                    Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
                        Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                            GestureChip(words("轻点 (Tap)", "Tap"), words("单击", "Click"), Modifier.weight(1f))
                            GestureChip(words("连点两下", "2× tap"), words("双击", "Double"), Modifier.weight(1f))
                        }
                        Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                            GestureChip(words("双指轻点", "2-finger"), words("右键", "Right"), Modifier.weight(1f))
                            GestureChip(words("单指滑动", "Slide"), words("移指针/滚页", "Move/Scroll"), Modifier.weight(1f))
                        }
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
        TutorialStep.LANDSCAPE_LEFT_KEY, TutorialStep.LANDSCAPE_RIGHT_KEY -> if (isLive && !landscape) {
            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                LandscapeBezelDiagram(highlightTop = step == TutorialStep.LANDSCAPE_LEFT_KEY)
                Row(
                    Modifier
                        .clip(CircleShape)
                        .background(scheme.primary.copy(alpha = 0.12f))
                        .clickable(role = Role.Button, onClick = onRotate)
                        .padding(horizontal = 10.dp, vertical = 5.dp),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(5.dp)
                ) {
                    Icon(Icons.AutoMirrored.Outlined.RotateRight, null, tint = scheme.primary, modifier = Modifier.size(13.dp))
                    Text(words("旋转横屏试试", "Rotate to try"), color = scheme.primary, fontSize = 12.sp, fontWeight = FontWeight.SemiBold)
                }
            }
        }
        TutorialStep.GESTURE_ZOOM_AND_DRAG -> {
            val fs = LocalDensity.current.fontScale.coerceAtLeast(1f)
            BoxWithConstraints(Modifier.fillMaxWidth()) {
                if (maxWidth.value / fs < 268f) {
                    Column(verticalArrangement = Arrangement.spacedBy(5.dp)) {
                        GestureChip(words("双指捏合", "Pinch"), words("缩放平移", "Zoom & pan"), Modifier.fillMaxWidth())
                        GestureChip(words("双击按住", "Tap+hold"), words("轻震拖动", "Haptic drag"), Modifier.fillMaxWidth())
                        GestureChip(words("双指轻点", "2-finger"), words("任意右键", "Right click"), Modifier.fillMaxWidth())
                        GestureChip(words("单指连点", "2× tap"), words("双击打开", "Double click"), Modifier.fillMaxWidth())
                    }
                } else {
                    Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
                        Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                            GestureChip(words("双指捏合", "Pinch"), words("缩放平移", "Zoom & pan"), Modifier.weight(1f))
                            GestureChip(words("双击按住", "Tap+hold"), words("轻震拖动", "Haptic drag"), Modifier.weight(1f))
                        }
                        Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                            GestureChip(words("双指轻点", "2-finger"), words("任意右键", "Right click"), Modifier.weight(1f))
                            GestureChip(words("单指连点", "2× tap"), words("双击打开", "Double click"), Modifier.weight(1f))
                        }
                    }
                }
            }
        }
        TutorialStep.GESTURE_THREE_FINGER -> {
            Column(verticalArrangement = Arrangement.spacedBy(5.dp)) {
                Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                    Text(words("三指轻点", "3-finger tap"), color = scheme.onSurface, fontSize = 12.sp, fontWeight = FontWeight.SemiBold, modifier = Modifier.widthIn(min = 52.dp, max = 108.dp))
                    Text(words("随时呼出 / 收起键盘", "Toggle keyboard"), color = scheme.onSurfaceVariant, fontSize = 12.sp, modifier = Modifier.weight(1f))
                }
                Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                    Text(words("三指滑动", "3-finger swipe"), color = scheme.onSurface, fontSize = 12.sp, fontWeight = FontWeight.SemiBold, modifier = Modifier.widthIn(min = 52.dp, max = 108.dp))
                    Text(words("上滑多任务；Mac 切桌面 / Win 切窗口（手机四指切桌面）", "Overview; spaces & windows"), color = scheme.onSurfaceVariant, fontSize = 11.5.sp, modifier = Modifier.weight(1f))
                }
            }
        }
        TutorialStep.DISPLAY_FILTER -> if (ctx?.panel == StreamPanel.DISPLAY || !isLive) {
            if (isLive && !PictureFilter.available) {
                Text(
                    words("当前系统版本暂不支持本机实时滤镜（需 Android 12+）。", "Device-side filters require Android 12+."),
                    color = scheme.onSurfaceVariant,
                    fontSize = 11.5.sp
                )
            } else {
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
        }
        TutorialStep.CONTROL_CENTER -> if (ctx?.panel == StreamPanel.CONTROLS || !isLive) {
            Column(verticalArrangement = Arrangement.spacedBy(5.dp)) {
                listOf(
                    words("线路", "Route") to words("自动 / 直连 / Tailscale / 中继", "Auto / Direct / Relay"),
                    words("麦克风", "Mic") to words("切出后台自动暂停并归还原麦", "Auto-pauses in background"),
                    words("工具", "Tools") to words("防窥 · 锁屏解锁 · 文件相册 · 终端 · 剪贴板", "Privacy · Files · Term")
                ).forEach { (k, v) ->
                    Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                        Text(k, color = scheme.onSurface, fontSize = 12.sp, lineHeight = 16.sp, letterSpacing = 0.sp, fontWeight = FontWeight.SemiBold, modifier = Modifier.widthIn(min = 46.dp, max = 96.dp))
                        Text(v, color = scheme.onSurfaceVariant, fontSize = 11.5.sp, lineHeight = 16.sp, letterSpacing = 0.sp, modifier = Modifier.weight(1f))
                    }
                }
            }
        }
        TutorialStep.ORB_DISPLAYS_AND_DONE -> {
            if (isTablet) {
                Text(words("平板支持外接键盘触控板与蓝牙鼠标悬停、滚轮和右键。", "Tablets support hardware trackpad & mouse hover, scroll, and right click."), color = scheme.onSurfaceVariant, fontSize = 12.sp)
            }
            Text(words("随时可在「操作 → 使用教程」重看，或在「主页设置 → 通用」打开「下次远控时显示教程」。", "Replay anytime in Input → Tutorial or enable Show tutorial next session in Home Settings."), color = scheme.onSurfaceVariant.copy(alpha = 0.78f), fontSize = 11.5.sp)
        }
        else -> Unit
    }
}

private fun stepCopy(step: TutorialStep, ctx: TutorialLiveContext?, isLive: Boolean, landscape: Boolean = true): Pair<String, String> {
    val folded = isLive && (ctx?.dockFolded == true)
    return when (step) {
        TutorialStep.WELCOME -> words("欢迎体验 FastDesk", "Welcome to FastDesk") to
            words("自研低延迟直连内核，最高 120/144 fps 与 4:4:4 彩字。每步任试一项，也可直接点「继续」。", "Low-latency core up to 120/144 fps with 4:4:4 text. Try any one action or tap Continue.")
        TutorialStep.MODE_DIRECT -> words("直接触控（像平板）", "Direct Touch") to
            words("指哪点哪，自带小按钮智能吸附；单指滑滚页，长按松手右键。", "Tap anywhere with smart button magnet. Slide to scroll, long-press for right click.")
        TutorialStep.MODE_TRACKPAD_SWITCH ->
            if (ctx?.panel == StreamPanel.INPUT) words("切到「触控板」", "Select Trackpad") to words("点击「下方/右侧触控板」进入触控板模式。", "Tap Trackpad to enter Trackpad mode.")
            else words("打开「操作」", "Open Input") to
                if (folded) words("先展开右下浅蓝控制条，再点「操作」切换触控板。", "Expand the blue control tab, then tap Input.")
                else words("点「操作」切换触控板模式，也可调指针与滚轮速度。", "Tap Input to switch modes and adjust pointer or scroll speed.")
        TutorialStep.MODE_TRACKPAD_TRY -> words("触控板 · 点击与滑动", "Trackpad · Tap & Slide") to
            words("竖线左侧单指移指针，右侧整列全高滚页（横屏最右黑边也可滚）；点触控板或画面都能单击，竖屏底键停 0.19s 拖动。", "Slide left of the divider to move, scroll full-height on the right (or right bezel in landscape); tap to click, hold 0.19s on portrait keys to drag.")
        TutorialStep.MODE_FULL_SWITCH ->
            if (ctx?.panel == StreamPanel.INPUT) words("切到「全屏触控板」", "Select Full Trackpad") to words("点击「全屏触控板」，解锁整屏触控与横屏侧边键。", "Tap Full Trackpad to unlock full-screen gestures and edge keys.")
            else words("切换到「全屏触控板」", "Full Trackpad") to
                if (folded) words("先展开悬浮球再点「操作」，或点下方一键切换。", "Open the orb then Input, or switch directly below.")
                else words("整屏都是触控板：滑动移指针、轻点单击、连点双击、双指右键，视野零遮挡。", "Whole screen is a trackpad: slide to move, tap to click, double-tap, 2-finger right click.")
        TutorialStep.ROTATE_LANDSCAPE -> words("旋转至横屏", "Rotate to Landscape") to
            words("点「旋转」或横握手机，解锁隐形侧边左右键与惯性滚轮。", "Tap Rotate or turn sideways for edge mouse keys and inertia scroll.")
        TutorialStep.LANDSCAPE_LEFT_KEY ->
            if (isLive && !landscape) words("左键单击（竖屏 / 横屏）", "Left Click") to
                words("当前竖屏：直接轻点画面即左键。横屏后，左上角边缘解锁专属左键（微光+触感）。", "In portrait, tap the picture to left-click. Rotate for the upper-left bezel key.")
            else words("左上角 · 左键", "Upper-left · Left Click") to
                words("轻按左上角触发左键（微光+触感）；直接点画面也同样单击。", "Press the upper-left bezel for haptic left click — tapping the picture also clicks.")
        TutorialStep.LANDSCAPE_RIGHT_KEY ->
            if (isLive && !landscape) words("右键单击（竖屏 / 横屏）", "Right Click") to
                words("当前竖屏：双指轻点画面即右键。横屏后，左下角边缘解锁专属右键。", "In portrait, tap with two fingers to right-click. Rotate for the lower-left bezel key.")
            else words("左下角 · 右键", "Lower-left · Right Click") to
                words("轻按左下角触发右键；任意位置双指轻点同样是右键。", "Press the lower-left bezel for right click, or tap anywhere with two fingers.")
        TutorialStep.LANDSCAPE_RIGHT_SCROLL -> words("右侧 · 惯性滚轮", "Right Edge · Scroll") to
            if (isLive && !landscape) words("沿画面右侧边缘上下滑即可 120 Hz 惯性滚动，轻触即停；横屏时扩展至右侧边框。", "Slide along the right side of the picture for 120 Hz inertia scrolling; expands to the bezel in landscape.")
            else words("沿右侧边缘上下滑，120 Hz 电脑级惯性滚动、轻触即停；全屏、触控板与直触模式均可用。", "Slide along the right bezel for 120 Hz inertia scrolling — works across all landscape touch modes.")
        TutorialStep.GESTURE_ZOOM_AND_DRAG -> words("缩放与多指手势", "Zoom & Gestures") to
            words("高倍清晰缩放 + 边缘自动平移拖选，细小按钮文字也能精准点选。", "Sharp zoom with edge-pan drag selection for small controls and text.")
        TutorialStep.GESTURE_THREE_FINGER -> words("三指轻点与滑动", "Three-Finger Gestures") to
            words("不占画面的快捷手势，配合原生 PC 组合键栏输入高效顺手。", "Fast gestures paired with the native PC modifier bar.")
        TutorialStep.DISPLAY_QUALITY ->
            if (ctx?.panel == StreamPanel.DISPLAY) words("画质、帧率与边框", "Quality, FPS & Backdrop") to words("「适应手机」自动匹配比例；独立调 30–144 fps、码率、4:4:4 彩字与灰/黑边框。", "Fit phone adapts resolution; tune 30–144 fps, bitrate, 4:4:4 text, and edge backdrop independently.")
            else words("打开「显示」", "Open Display") to
                if (folded) words("先展开悬浮球，再点「显示」。", "Expand the orb, then tap Display.")
                else words("点「显示」调适应手机、144 fps、一体边框与本机滤镜。", "Tap Display for Fit phone, 144 fps, backdrop, and filters.")
        TutorialStep.DISPLAY_FILTER ->
            if (ctx?.panel == StreamPanel.DISPLAY) words("试试「画面滤镜」", "Display Filters") to words("点高亮「画面滤镜」切换并调强度，手机实时渲染不改电脑屏。", "Tap the highlighted filter for 6 real-time device-side looks.")
            else words("打开「显示」调滤镜", "Open Display for Filters") to
                if (folded) words("先展开悬浮球，再点「显示」体验滤镜。", "Expand the orb, open Display, then pick a filter.")
                else words("点「显示」体验 6 种仅在本机生效的 GPU 实时滤镜。", "Tap Display to try 6 device-side GPU filters.")
        TutorialStep.CONTROL_CENTER ->
            if (ctx?.panel == StreamPanel.CONTROLS || !isLive) words("探索「控制中心」", "Control Center") to words("一站汇总无感切线路、远程麦克风与实用远控工具。", "Routes, background-safe remote mic, and essential tools in one place.")
            else words("打开「控制中心」", "Open Control Center") to
                if (folded) words("先展开右下浅蓝控制条，再点中央「控制中心」。", "Expand the blue control tab, then tap Control Center.")
                else words("点中央圆钮打开控制中心，查看线路、麦克风与远控工具。", "Tap the center button for routes, mic, and remote tools.")
        TutorialStep.ORB_DISPLAYS_AND_DONE -> words("悬浮球、多屏与完成", "Orb, Displays & Done") to
            words("拖动浅蓝控制条磁吸边缘并避开挖孔；点右上「全部显示器」长条按真实比例秒切多屏（横屏同位置即关）。", "Drag the blue control tab to snap around the cutout. Tap the top-right All Displays tab for true-scale switching.")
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
            .safeDrawingPadding()
    ) {
        val wide = maxWidth > maxHeight && (maxWidth >= 520.dp || (maxHeight < 400.dp && maxWidth >= 440.dp))
        val maxW = maxWidth
        val maxH = maxHeight
        val isShort = maxH < 450.dp
        Column(
            Modifier.fillMaxSize().padding(horizontal = 16.dp, vertical = if (isShort) 8.dp else 12.dp),
            verticalArrangement = Arrangement.spacedBy(if (isShort) 8.dp else 12.dp)
        ) {
            when {
                step == TutorialStep.WELCOME || step == TutorialStep.ORB_DISPLAYS_AND_DONE ->
                    Box(Modifier.fillMaxWidth().weight(1f), contentAlignment = Alignment.Center) {
                        GuideCard(
                            step, stepIndex, total, null, wide, isTablet, isLive = false, compact = wide || isShort,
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
                    BoxWithConstraints(Modifier.weight(1f).fillMaxHeight(), contentAlignment = Alignment.Center) {
                        InteractivePreviewStage(isTablet, step, progress, pulse, scrollDemo, maxWidth, (maxH - 72.dp).coerceIn(104.dp, 260.dp), onTriggerMock)
                    }
                    GuideCard(
                        step, stepIndex, total, null, true, isTablet, isLive = false, compact = true,
                        stepCompleted = stepCompleted, pulse = pulse, previewFilter = previewFilter,
                        onPreviewFilter = onPreviewFilter, onSetTouchMode = {}, onBack = onBack, onNext = onNext, onFinish = onFinish,
                        modifier = Modifier.widthIn(max = minOf(320.dp, maxW * 0.44f)).fillMaxWidth()
                    )
                }
                else -> Column(
                    Modifier.fillMaxWidth().weight(1f),
                    horizontalAlignment = Alignment.CenterHorizontally,
                    verticalArrangement = Arrangement.spacedBy(if (isShort) 8.dp else 14.dp)
                ) {
                    GuideCard(
                        step, stepIndex, total, null, false, isTablet, isLive = false, compact = isShort,
                        stepCompleted = stepCompleted, pulse = pulse, previewFilter = previewFilter,
                        onPreviewFilter = onPreviewFilter, onSetTouchMode = {}, onBack = onBack, onNext = onNext, onFinish = onFinish,
                        modifier = Modifier.weight(1f, fill = false).widthIn(max = 340.dp).fillMaxWidth()
                    )
                    InteractivePreviewStage(isTablet, step, progress, pulse, scrollDemo, maxW - 36.dp, (maxH * 0.34f).coerceIn(104.dp, 170.dp), onTriggerMock)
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

    CompositionLocalProvider(androidx.compose.ui.platform.LocalLayoutDirection provides LayoutDirection.Ltr) {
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

        if (step.isOpenCanvas(true)) {
            val compactPill = h < 138f
            Column(
                Modifier
                    .align(Alignment.Center)
                    .offset(y = (if (compactPill) -14 else -6).dp)
                    .clip(RoundedCornerShape(12.dp))
                    .background(Color.White.copy(alpha = 0.10f))
                    .border(1.dp, Color.White.copy(alpha = 0.45f), RoundedCornerShape(12.dp))
                    .clickable(role = Role.Button, onClick = onTriggerMock)
                    .padding(horizontal = 10.dp, vertical = if (compactPill) 6.dp else 10.dp),
                horizontalAlignment = Alignment.CenterHorizontally,
                verticalArrangement = Arrangement.spacedBy(if (compactPill) 2.dp else 4.dp)
            ) {
                Icon(
                    when (step) {
                        TutorialStep.GESTURE_THREE_FINGER -> Icons.Outlined.Keyboard
                        TutorialStep.GESTURE_ZOOM_AND_DRAG -> Icons.Outlined.OpenInFull
                        else -> Icons.Outlined.TouchApp
                    },
                    null, tint = Color.White.copy(alpha = 0.90f), modifier = Modifier.size(18.dp)
                )
                Text(words("轻点模拟操作", "Tap to simulate"), color = Color.White.copy(alpha = 0.78f), fontSize = 11.sp, lineHeight = 14.sp, letterSpacing = 0.sp)
            }
        } else if (step == TutorialStep.MODE_TRACKPAD_TRY) {
            val padLeft = bezelDp + 8f
            val padTop = h * 0.52f
            val totalW = w - bezelDp * 2f - 16f
            val scrollW = 24f
            val padH = h * 0.40f - 30f
            Row(
                Modifier
                    .offset(x = padLeft.dp, y = padTop.dp)
                    .size(totalW.dp, padH.dp)
                    .clip(RoundedCornerShape(10.dp))
                    .background(Color.White.copy(alpha = 0.10f))
                    .border(1.5.dp, Color.White.copy(alpha = 0.90f), RoundedCornerShape(10.dp))
                    .clickable(role = Role.Button, onClick = onTriggerMock)
            ) {
                Box(Modifier.weight(1f).fillMaxHeight(), contentAlignment = Alignment.BottomCenter) {
                    if (padH >= 28f) {
                    Column(Modifier.fillMaxWidth()) {
                        HorizontalDivider(color = Color.White.copy(alpha = 0.28f))
                        Row(Modifier.fillMaxWidth().heightIn(min = 20.dp), verticalAlignment = Alignment.CenterVertically) {
                            Box(Modifier.weight(1f), contentAlignment = Alignment.Center) {
                                Text(words("左键", "L"), color = Color.White.copy(alpha = 0.82f), fontSize = 8.5.sp, lineHeight = 11.sp, letterSpacing = 0.sp, fontWeight = FontWeight.Medium)
                            }
                            VerticalDivider(Modifier.height(14.dp), color = Color.White.copy(alpha = 0.28f))
                            Box(Modifier.weight(1f), contentAlignment = Alignment.Center) {
                                Text(words("右键", "R"), color = Color.White.copy(alpha = 0.82f), fontSize = 8.5.sp, lineHeight = 11.sp, letterSpacing = 0.sp, fontWeight = FontWeight.Medium)
                            }
                        }
                    }
                    }
                }
                Box(
                    Modifier
                        .width(1.dp)
                        .fillMaxHeight()
                        .background(Color(0xFFBAE6FD).copy(alpha = 0.65f))
                )
                Box(
                    Modifier
                        .width(scrollW.dp)
                        .fillMaxHeight()
                        .background(
                            Brush.horizontalGradient(
                                listOf(
                                    Color(0xFF5AB8FF).copy(alpha = 0.10f),
                                    Color(0xFF93D3FF).copy(alpha = 0.22f)
                                )
                            )
                        )
                )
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
                    ((step == TutorialStep.DISPLAY_QUALITY || step == TutorialStep.DISPLAY_FILTER) && idx == 0) ||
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
                TutorialStep.MODE_TRACKPAD_TRY -> {
                    val padLeft = bezelDp + 8f
                    val padTop = h * 0.52f
                    val totalW = w - bezelDp * 2f - 16f
                    val scrollW = 24f
                    val padH = h * 0.40f - 30f
                    val scrollCenterX = padLeft + totalW - scrollW * 0.5f
                    drawCircle(Color.White.copy(alpha = 0.92f), radius = 3f * d, center = Offset(scrollCenterX * d, (padTop + padH * 0.5f + scrollDemo * padH * 0.28f) * d))
                    drawMinimalArrow(this, TutorialArrow(Offset(w * 0.42f, padTop - 34f), Offset(padLeft + (totalW - scrollW) * 0.5f, padTop - 3f), 14f), progress, pulse)
                }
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
                TutorialStep.DISPLAY_QUALITY, TutorialStep.DISPLAY_FILTER -> {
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
}
