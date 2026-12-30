package com.fastdesk.mobile

import android.annotation.SuppressLint
import android.content.Context
import android.graphics.Rect
import android.view.MotionEvent
import android.view.View
import android.view.ViewGroup
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.SwapVert
import androidx.compose.material.icons.outlined.SwipeVertical
import androidx.compose.material3.*
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.ui.AbsoluteAlignment
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.BlendMode
import androidx.compose.ui.graphics.CompositingStrategy
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.luminance
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.drawscope.withTransform
import androidx.compose.ui.layout.LayoutCoordinates
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.onClick
import androidx.compose.ui.semantics.role
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.dp
import kotlin.math.roundToInt

/** The look of the pad, its two keys in portrait, and the scroll strip. [TouchSurface] below takes
 * every touch, so a finger can slide across all of them. [light] has the bits of [NativeCore.touchState]. */
@Composable
internal fun TrackpadControls(
    pad: TrackpadLayout, landscape: Boolean, light: Int, stripY: Float, click: (Int) -> Unit,
    stripOnBezel: Boolean = false,
    backdrop: StreamBackdrop = StreamBackdrop.GRAY,
    onAnchor: (String, LayoutCoordinates) -> Unit = { _, _ -> },
    modifier: Modifier
) {
    if (!pad.visible) return
    val scheme = MaterialTheme.colorScheme
    val density = LocalDensity.current
    val cardStripActive = light and 4 != 0 && !stripOnBezel
    val bezelStripLinked = light and 4 != 0 && stripOnBezel
    val dividerLit = cardStripActive || bezelStripLinked
    val onLightGray = backdrop == StreamBackdrop.GRAY && scheme.surface.luminance() > 0.5f
    val accent = scheme.primary
    val glowAlpha by animateFloatAsState(if (light and 4 != 0) 1f else 0f, tween(180), label = "strip glow")
    val cardGlowAlpha by animateFloatAsState(if (cardStripActive) 1f else 0f, tween(if (cardStripActive) 80 else 220), label = "card strip glow")
    val washAlpha by animateFloatAsState(
        when {
            cardStripActive -> 1f
            bezelStripLinked -> 0.22f
            else -> 0f
        },
        tween(if (dividerLit) 80 else 220),
        label = "card strip wash"
    )
    val dividerAlpha by animateFloatAsState(
        when {
            cardStripActive -> if (onLightGray) 0.72f else 0.88f
            bezelStripLinked -> if (onLightGray) 0.45f else 0.55f
            else -> if (onLightGray) 0.16f else 0.22f
        },
        tween(if (dividerLit) 80 else 220),
        label = "card divider alpha"
    )
    val scrollLabel = stringResource(R.string.mobile_pad_scroll)
    BoxWithConstraints(modifier) {
        if (landscape) {
            val slot = Modifier.align(AbsoluteAlignment.BottomRight).width(pad.right.dp).fillMaxHeight()
                .padding(horizontal = 8.dp, vertical = 8.dp)
            val stripTopPx = with(density) { 8f.dp.toPx() }
            val dividerColor = when {
                dividerLit && onLightGray -> accent.copy(alpha = dividerAlpha)
                dividerLit -> Color(0xFFBAE6FD).copy(alpha = dividerAlpha)
                onLightGray -> scheme.onSurface.copy(alpha = dividerAlpha)
                else -> Color.White.copy(alpha = dividerAlpha)
            }
            val washLeft = if (onLightGray) accent.copy(alpha = 0.05f * washAlpha) else Color(0xFF5AB8FF).copy(alpha = 0.14f * washAlpha)
            val washMid = if (onLightGray) accent.copy(alpha = 0.09f * washAlpha) else Color(0xFF93D3FF).copy(alpha = 0.20f * washAlpha)
            val washRight = if (onLightGray) scheme.onSurface.copy(alpha = 0.08f * washAlpha) else Color.White.copy(alpha = 0.22f * washAlpha)
            val bloomMid = if (onLightGray) scheme.onSurface.copy(alpha = 0.08f * cardGlowAlpha) else Color.White.copy(alpha = 0.20f * cardGlowAlpha)
            val bloomCore = if (onLightGray) accent.copy(alpha = 0.32f * cardGlowAlpha) else Color.White.copy(alpha = 0.70f * cardGlowAlpha)
            val bloomInner = if (onLightGray) accent.copy(alpha = 0.12f * cardGlowAlpha) else Color(0xFFADE0FF).copy(alpha = 0.28f * cardGlowAlpha)
            Row(slot.glass(Corner.large).clip(Corner.large)) {
                Box(
                    Modifier.weight(1f).fillMaxHeight().onGloballyPositioned { onAnchor("pad.surface", it) },
                    contentAlignment = Alignment.Center
                ) {
                    Icon(
                        Icons.Outlined.SwipeVertical,
                        null,
                        tint = scheme.onSurfaceVariant.copy(alpha = if (dividerLit) 0.40f else 0.60f)
                    )
                }
                Box(
                    Modifier
                        .width((if (dividerLit) 1.25f else 1f).dp)
                        .fillMaxHeight()
                        .background(dividerColor)
                )
                Box(
                    Modifier
                        .width(TrackpadLayout.STRIP.dp)
                        .fillMaxHeight()
                        .onGloballyPositioned { onAnchor("pad.scrollStrip", it) }
                        .graphicsLayer { compositingStrategy = CompositingStrategy.Offscreen }
                        .drawWithContent {
                            if (washAlpha > 0.01f) {
                                drawRect(
                                    brush = Brush.horizontalGradient(listOf(washLeft, washMid, washRight))
                                )
                            }
                            if (cardGlowAlpha > 0.01f) {
                                val edge = 12.dp.toPx()
                                val localY = (if (stripY >= 0f) stripY - stripTopPx else size.height / 2f)
                                    .coerceIn(edge, (size.height - edge).coerceAtLeast(edge))
                                val outerRadius = 56.dp.toPx()
                                drawCircle(
                                    brush = Brush.radialGradient(
                                        colors = listOf(
                                            accent.copy(alpha = 0.45f * cardGlowAlpha),
                                            bloomMid,
                                            Color.Transparent
                                        ),
                                        center = Offset(size.width / 2f, localY),
                                        radius = outerRadius
                                    ),
                                    radius = outerRadius,
                                    center = Offset(size.width / 2f, localY)
                                )
                                val innerRadius = 30.dp.toPx()
                                drawCircle(
                                    brush = Brush.radialGradient(
                                        colors = listOf(
                                            bloomCore,
                                            bloomInner,
                                            Color.Transparent
                                        ),
                                        center = Offset(size.width / 2f, localY),
                                        radius = innerRadius
                                    ),
                                    radius = innerRadius,
                                    center = Offset(size.width / 2f, localY)
                                )
                            }
                            drawContent()
                        }
                        .clearAndSetSemantics { contentDescription = scrollLabel },
                    contentAlignment = Alignment.Center
                ) {
                    Icon(
                        Icons.Outlined.SwapVert,
                        scrollLabel,
                        modifier = Modifier.size(16.dp),
                        tint = scheme.onSurfaceVariant.copy(alpha = if (cardStripActive) 0.35f else 0.80f)
                    )
                }
            }
            return@BoxWithConstraints
        }
        val slot = Modifier.align(Alignment.BottomCenter).fillMaxWidth().height(pad.surface.dp).padding(horizontal = 12.dp)
        val stripTopPx = with(density) { (maxHeight.value - pad.surface).dp.toPx() }
        Row(slot, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            val keys = pad.keys
            Column(Modifier.weight(1f).fillMaxHeight().onGloballyPositioned { onAnchor("pad.surface", it) }.glass(Corner.large)) {
                Box(Modifier.weight(1f).fillMaxWidth(), contentAlignment = Alignment.Center) {
                    if (pad.surface - keys > 100f)
                        Icon(Icons.Outlined.SwipeVertical, null, tint = scheme.onSurfaceVariant.copy(alpha = .6f))
                }
                if (keys > 0f) {
                    HorizontalDivider()
                    Row(Modifier.fillMaxWidth().height(keys.dp), verticalAlignment = Alignment.CenterVertically) {
                        MouseKeyFace(BUTTON_LEFT, light, click, Modifier.weight(1f).fillMaxHeight())
                        VerticalDivider(Modifier.padding(vertical = 10.dp))
                        MouseKeyFace(BUTTON_RIGHT, light, click, Modifier.weight(1f).fillMaxHeight())
                    }
                }
            }
            val glowColor = scheme.onSurface
            Box(Modifier.width(TrackpadLayout.STRIP.dp).fillMaxHeight()
                .onGloballyPositioned { onAnchor("pad.scrollStrip", it) }
                .glass(CircleShape)
                .clip(CircleShape)
                .drawWithContent {
                    drawContent()
                    if (glowAlpha > 0.01f) {
                        val edge = 12.dp.toPx()
                        val localY = (if (stripY >= 0f) stripY - stripTopPx else size.height / 2f)
                            .coerceIn(edge, (size.height - edge).coerceAtLeast(edge))
                        val outerRadius = 56.dp.toPx()
                        drawCircle(
                            brush = Brush.radialGradient(
                                colors = listOf(
                                    glowColor.copy(alpha = 0.14f * glowAlpha),
                                    glowColor.copy(alpha = 0.04f * glowAlpha),
                                    Color.Transparent
                                ),
                                center = Offset(size.width / 2f, localY),
                                radius = outerRadius
                            ),
                            radius = outerRadius,
                            center = Offset(size.width / 2f, localY)
                        )
                        val innerRadius = 44.dp.toPx()
                        drawCircle(
                            brush = Brush.radialGradient(
                                colors = listOf(
                                    Color.White.copy(alpha = 0.42f * glowAlpha),
                                    Color.White.copy(alpha = 0.12f * glowAlpha),
                                    Color.Transparent
                                ),
                                center = Offset(size.width / 2f, localY),
                                radius = innerRadius
                            ),
                            radius = innerRadius,
                            center = Offset(size.width / 2f, localY)
                        )
                    }
                }, contentAlignment = Alignment.Center) {
                Icon(Icons.Outlined.SwapVert, stringResource(R.string.mobile_pad_scroll), tint = scheme.onSurfaceVariant)
            }
        }
    }
}

/** Shows a finger-following neutral glass edge glow while scrolling on the full-screen trackpad. */
@Composable
internal fun ScrollHint(inUse: Boolean, stripY: Float, modifier: Modifier) {
    val glowAlpha by animateFloatAsState(if (inUse) 1f else 0f, tween(180), label = "hint glow")
    val density = LocalDensity.current
    BoxWithConstraints(modifier.clip(androidx.compose.ui.graphics.RectangleShape)) {
        val maxH = with(density) { maxHeight.toPx() }
        val halfH = with(density) { 60.dp.toPx() }
        val clampEdge = with(density) { 36.dp.toPx() }
        val centerY = (if (stripY >= 0f) stripY else maxH / 2f)
            .coerceIn(clampEdge, (maxH - clampEdge).coerceAtLeast(clampEdge))
        val topOffsetPx = (centerY - halfH).roundToInt()
        Box(Modifier.align(AbsoluteAlignment.TopRight).offset { IntOffset(0, topOffsetPx) }
            .size(48.dp, 120.dp)
            .drawWithContent {
                if (glowAlpha > 0.01f) {
                    val pivot = Offset(size.width, size.height / 2f)
                    val outerRadius = 60.dp.toPx()
                    withTransform({ scale(scaleX = 0.48f, scaleY = 1f, pivot = pivot) }) {
                        drawCircle(
                            brush = Brush.radialGradient(
                                colors = listOf(
                                    Color.Black.copy(alpha = 0.12f * glowAlpha),
                                    Color.Black.copy(alpha = 0.04f * glowAlpha),
                                    Color.Transparent
                                ),
                                center = pivot,
                                radius = outerRadius
                            ),
                            radius = outerRadius,
                            center = pivot
                        )
                    }
                    val innerRadius = 48.dp.toPx()
                    withTransform({ scale(scaleX = 0.45f, scaleY = 1f, pivot = pivot) }) {
                        drawCircle(
                            brush = Brush.radialGradient(
                                colors = listOf(
                                    Color.White.copy(alpha = 0.52f * glowAlpha),
                                    Color.White.copy(alpha = 0.16f * glowAlpha),
                                    Color.Transparent
                                ),
                                center = pivot,
                                radius = innerRadius
                            ),
                            radius = innerRadius,
                            center = pivot
                        )
                    }
                }
            })
    }
}

/** Only the look of a mouse key. [TouchSurface] takes its touches, see `touch/keys.rs`: a finger that
 * rests on a key holds the button down, and one that slides moves the pointer. */
@Composable
internal fun MouseKeyFace(button: Int, light: Int, click: (Int) -> Unit, modifier: Modifier) {
    val scheme = MaterialTheme.colorScheme
    val down = light and (if (button == BUTTON_LEFT) 1 else 2) != 0
    val label = stringResource(if (button == BUTTON_LEFT) R.string.mobile_key_left else R.string.mobile_key_right)
    Box(modifier.background(scheme.onSurface.copy(alpha = if (down) .18f else 0f))
        // A screen reader has no finger to rest on the key.
        .clearAndSetSemantics {
            contentDescription = label
            role = Role.Button
            onClick { click(button); true }
        }, contentAlignment = Alignment.Center) {
        Text(label, style = MaterialTheme.typography.labelMedium, color = scheme.onSurfaceVariant)
    }
}

/** Invisible tactile mouse click zone on the landscape left bezel (upper half = left click,
 * lower half = right click). Clean at rest; illuminates softly with a finger-centered bloom on press. */
@Composable
internal fun SideMouseKeyGlow(
    down: Boolean,
    touchPoint: Offset?,
    isUpperHalf: Boolean,
    button: Int,
    label: String,
    backdrop: StreamBackdrop = StreamBackdrop.GRAY,
    click: (Int) -> Unit,
    modifier: Modifier
) {
    val glowAlpha by animateFloatAsState(if (down) 1f else 0f, tween(if (down) 80 else 220), label = "side bezel glow")
    val accent = MaterialTheme.colorScheme.primary
    val onLightGray = backdrop == StreamBackdrop.GRAY && MaterialTheme.colorScheme.surface.luminance() > 0.5f
    val onSurface = MaterialTheme.colorScheme.onSurface
    val washEdge = if (onLightGray) onSurface.copy(alpha = 0.10f * glowAlpha) else Color.White.copy(alpha = 0.14f * glowAlpha)
    val washFar = if (onLightGray) onSurface.copy(alpha = 0.015f * glowAlpha) else Color.White.copy(alpha = 0.02f * glowAlpha)
    val bloomMid = if (onLightGray) onSurface.copy(alpha = 0.08f * glowAlpha) else Color.White.copy(alpha = 0.12f * glowAlpha)
    val bloomCore = if (onLightGray) accent.copy(alpha = 0.32f * glowAlpha) else Color.White.copy(alpha = 0.48f * glowAlpha)
    val bloomInner = if (onLightGray) accent.copy(alpha = 0.12f * glowAlpha) else Color.White.copy(alpha = 0.14f * glowAlpha)
    Box(
        modifier
            .clip(androidx.compose.ui.graphics.RectangleShape)
            .graphicsLayer { compositingStrategy = CompositingStrategy.Offscreen }
            .drawWithContent {
                if (glowAlpha > 0.01f) {
                    val w = size.width.coerceAtLeast(1f)
                    val h = size.height.coerceAtLeast(1f)
                    drawRect(
                        brush = Brush.horizontalGradient(
                            colors = listOf(
                                washEdge,
                                accent.copy(alpha = (if (onLightGray) 0.10f else 0.08f) * glowAlpha),
                                washFar
                            )
                        )
                    )
                    val cx = (touchPoint?.x ?: w * 0.5f).coerceIn(10f.dp.toPx(), (w - 10f.dp.toPx()).coerceAtLeast(10f.dp.toPx()))
                    val fallbackY = h * (if (isUpperHalf) 0.44f else 0.56f)
                    val cy = (touchPoint?.y ?: fallbackY).coerceIn(20f.dp.toPx(), (h - 20f.dp.toPx()).coerceAtLeast(20f.dp.toPx()))
                    val center = Offset(cx, cy)
                    val outerRadius = 58.dp.toPx()
                    drawCircle(
                        brush = Brush.radialGradient(
                            colors = listOf(
                                accent.copy(alpha = 0.24f * glowAlpha),
                                bloomMid,
                                Color.Transparent
                            ),
                            center = center,
                            radius = outerRadius
                        ),
                        radius = outerRadius,
                        center = center
                    )
                    val innerRadius = 30.dp.toPx()
                    drawCircle(
                        brush = Brush.radialGradient(
                            colors = listOf(
                                bloomCore,
                                bloomInner,
                                Color.Transparent
                            ),
                            center = center,
                            radius = innerRadius
                        ),
                        radius = innerRadius,
                        center = center
                    )
                    drawRect(
                        brush = if (isUpperHalf) {
                            Brush.verticalGradient(
                                0.0f to Color.Transparent,
                                0.08f to Color.Black,
                                0.78f to Color.Black,
                                1.0f to Color.Transparent
                            )
                        } else {
                            Brush.verticalGradient(
                                0.0f to Color.Transparent,
                                0.22f to Color.Black,
                                0.92f to Color.Black,
                                1.0f to Color.Transparent
                            )
                        },
                        blendMode = BlendMode.DstIn
                    )
                }
            }
            .clearAndSetSemantics {
                contentDescription = label
                role = Role.Button
                onClick { click(button); true }
            }
    )
}

/** Invisible vertical scroll strip occupying the landscape right black bezel in full-trackpad mode.
 * Pure OLED black at rest; illuminates the whole bezel softly plus a finger-centered optical bloom
 * while scrolling, fading out in place on lift. */
@Composable
internal fun RightScrollBezelGlow(
    inUse: Boolean,
    touchPoint: Offset?,
    stripY: Float,
    backdrop: StreamBackdrop = StreamBackdrop.GRAY,
    modifier: Modifier
) {
    val glowAlpha by animateFloatAsState(if (inUse) 1f else 0f, tween(if (inUse) 80 else 220), label = "right bezel glow")
    val accent = MaterialTheme.colorScheme.primary
    val onLightGray = backdrop == StreamBackdrop.GRAY && MaterialTheme.colorScheme.surface.luminance() > 0.5f
    val onSurface = MaterialTheme.colorScheme.onSurface
    val washFar = if (onLightGray) onSurface.copy(alpha = 0.015f * glowAlpha) else Color.White.copy(alpha = 0.02f * glowAlpha)
    val washEdge = if (onLightGray) onSurface.copy(alpha = 0.09f * glowAlpha) else Color.White.copy(alpha = 0.11f * glowAlpha)
    val bloomMid = if (onLightGray) onSurface.copy(alpha = 0.08f * glowAlpha) else Color.White.copy(alpha = 0.12f * glowAlpha)
    val bloomCore = if (onLightGray) accent.copy(alpha = 0.32f * glowAlpha) else Color.White.copy(alpha = 0.48f * glowAlpha)
    val bloomInner = if (onLightGray) accent.copy(alpha = 0.12f * glowAlpha) else Color.White.copy(alpha = 0.14f * glowAlpha)
    val label = stringResource(R.string.mobile_pad_scroll)
    Box(
        modifier
            .clip(androidx.compose.ui.graphics.RectangleShape)
            .graphicsLayer { compositingStrategy = CompositingStrategy.Offscreen }
            .drawWithContent {
                if (glowAlpha > 0.01f) {
                    val w = size.width.coerceAtLeast(1f)
                    val h = size.height.coerceAtLeast(1f)
                    // Layer 1: feathered full-bezel ambient wash (soft fades at top/bottom curved tips).
                    drawRect(
                        brush = Brush.horizontalGradient(
                            colors = listOf(
                                washFar,
                                accent.copy(alpha = (if (onLightGray) 0.09f else 0.06f) * glowAlpha),
                                washEdge
                            )
                        )
                    )
                    // Layer 2: finger-centered optical bloom.
                    val fallbackY = if (stripY >= 0f) stripY else h * 0.5f
                    val cx = (touchPoint?.x ?: w * 0.5f).coerceIn(10f.dp.toPx(), (w - 10f.dp.toPx()).coerceAtLeast(10f.dp.toPx()))
                    val cy = (touchPoint?.y ?: fallbackY).coerceIn(20f.dp.toPx(), (h - 20f.dp.toPx()).coerceAtLeast(20f.dp.toPx()))
                    val center = Offset(cx, cy)
                    val outerRadius = 58.dp.toPx()
                    drawCircle(
                        brush = Brush.radialGradient(
                            colors = listOf(
                                accent.copy(alpha = 0.24f * glowAlpha),
                                bloomMid,
                                Color.Transparent
                            ),
                            center = center,
                            radius = outerRadius
                        ),
                        radius = outerRadius,
                        center = center
                    )
                    val innerRadius = 30.dp.toPx()
                    drawCircle(
                        brush = Brush.radialGradient(
                            colors = listOf(
                                bloomCore,
                                bloomInner,
                                Color.Transparent
                            ),
                            center = center,
                            radius = innerRadius
                        ),
                        radius = innerRadius,
                        center = center
                    )
                    drawRect(
                        brush = Brush.verticalGradient(
                            0.0f to Color.Transparent,
                            0.08f to Color.Black,
                            0.92f to Color.Black,
                            1.0f to Color.Transparent
                        ),
                        blendMode = BlendMode.DstIn
                    )
                }
            }
            .clearAndSetSemantics { contentDescription = label }
    )
}

/** The picture with its pad, and in landscape the invisible left click zone and optional right scroll bezel.
 * They are sibling views, so the framework gives each finger to the one it landed on. */
@SuppressLint("ViewConstructor")
internal class TouchSurface(context: Context, private val pad: View) : ViewGroup(context) {
    /** Takes the fingers on the upper-left key (left click), with the distance from the pad's origin. */
    var onKey: (MotionEvent, Float, Float) -> Unit = { _, _, _ -> }
    /** Takes the fingers on the lower-left key (right click), with the distance from the pad's origin. */
    var onRightKey: (MotionEvent, Float, Float) -> Unit = { _, _, _ -> }
    /** Takes the fingers on the right scroll bezel, with the distance from the pad's origin to the strip's. */
    var onScrollStrip: (MotionEvent, Float, Float) -> Unit = { _, _, _ -> }
    private val key = View(context)
    private val rightKeyView = View(context)
    private val scrollStrip = View(context)
    private var area = Rect()
    private var keyArea = Rect()
    private var rightKeyArea = Rect()
    private var scrollArea = Rect()

    init {
        isMotionEventSplittingEnabled = true
        addView(pad)
        addView(key)
        addView(rightKeyView)
        addView(scrollStrip)
        @SuppressLint("ClickableViewAccessibility")
        key.setOnTouchListener { _, event ->
            onKey(event, (keyArea.left - area.left).toFloat(), (keyArea.top - area.top).toFloat())
            true
        }
        @SuppressLint("ClickableViewAccessibility")
        rightKeyView.setOnTouchListener { _, event ->
            onRightKey(event, (rightKeyArea.left - area.left).toFloat(), (rightKeyArea.top - area.top).toFloat())
            true
        }
        @SuppressLint("ClickableViewAccessibility")
        scrollStrip.setOnTouchListener { _, event ->
            onScrollStrip(event, (scrollArea.left - area.left).toFloat(), (scrollArea.top - area.top).toFloat())
            true
        }
    }

    /** In pixels of the stream. */
    fun place(area: Rect, key: Rect, rightKey: Rect = Rect(), scrollStrip: Rect = Rect()) {
        if (area == this.area && key == keyArea && rightKey == rightKeyArea && scrollStrip == scrollArea) return
        this.area = area
        keyArea = key
        rightKeyArea = rightKey
        scrollArea = scrollStrip
        requestLayout()
    }

    override fun onMeasure(widthMeasureSpec: Int, heightMeasureSpec: Int) =
        setMeasuredDimension(MeasureSpec.getSize(widthMeasureSpec), MeasureSpec.getSize(heightMeasureSpec))

    override fun onLayout(changed: Boolean, l: Int, t: Int, r: Int, b: Int) {
        pad.layout(area.left, area.top, area.right, area.bottom)
        key.visibility = if (keyArea.isEmpty) GONE else VISIBLE
        key.layout(keyArea.left, keyArea.top, keyArea.right, keyArea.bottom)
        rightKeyView.visibility = if (rightKeyArea.isEmpty) GONE else VISIBLE
        rightKeyView.layout(rightKeyArea.left, rightKeyArea.top, rightKeyArea.right, rightKeyArea.bottom)
        scrollStrip.visibility = if (scrollArea.isEmpty) GONE else VISIBLE
        scrollStrip.layout(scrollArea.left, scrollArea.top, scrollArea.right, scrollArea.bottom)
    }
}
