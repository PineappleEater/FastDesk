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
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.drawscope.withTransform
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
    pad: TrackpadLayout, landscape: Boolean, light: Int, stripY: Float, click: (Int) -> Unit, modifier: Modifier
) {
    if (!pad.visible) return
    val scheme = MaterialTheme.colorScheme
    val density = LocalDensity.current
    val glowAlpha by animateFloatAsState(if (light and 4 != 0) 1f else 0f, tween(180), label = "strip glow")
    BoxWithConstraints(modifier) {
        val slot = if (landscape) Modifier.align(AbsoluteAlignment.BottomRight).width(pad.right.dp).fillMaxHeight()
                .padding(horizontal = 8.dp, vertical = 8.dp)
            else Modifier.align(Alignment.BottomCenter).fillMaxWidth().height(pad.surface.dp).padding(horizontal = 12.dp)
        val inset = if (landscape) TrackpadLayout.stripInset(maxHeight.value).dp else 0.dp
        val stripTopPx = with(density) { ((if (landscape) 8f else maxHeight.value - pad.surface) + inset.value).dp.toPx() }
        Row(slot, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            val keys = if (landscape) 0f else pad.keys
            Column(Modifier.weight(1f).fillMaxHeight().glass(Corner.large)) {
                Box(Modifier.weight(1f).fillMaxWidth(), contentAlignment = Alignment.Center) {
                    if (pad.surface - keys > 100f || landscape)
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
            Box(Modifier.width(TrackpadLayout.STRIP.dp).fillMaxHeight().padding(vertical = inset).glass(CircleShape)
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

/** Invisible tactile left mouse click zone in the lower half of the landscape left black bezel.
 * Pure black at rest with no button chrome; emits a left-edge glow only while pressed. */
@Composable
internal fun LeftMouseKeyGlow(down: Boolean, touchY: Float, click: (Int) -> Unit, modifier: Modifier) {
    val glowAlpha by animateFloatAsState(if (down) 1f else 0f, tween(if (down) 80 else 200), label = "left bezel glow")
    val accent = MaterialTheme.colorScheme.primary
    val label = stringResource(R.string.mobile_key_left)
    Box(
        modifier
            .clip(androidx.compose.ui.graphics.RectangleShape)
            .drawWithContent {
                if (glowAlpha > 0.01f) {
                    val edge = 32.dp.toPx()
                    val cy = (if (touchY >= 0f) touchY else size.height * 0.55f)
                        .coerceIn(edge, (size.height - edge).coerceAtLeast(edge))
                    val pivot = Offset(0f, cy)
                    val outerRadius = 68.dp.toPx()
                    withTransform({ scale(scaleX = 0.55f, scaleY = 1f, pivot = pivot) }) {
                        drawCircle(
                            brush = Brush.radialGradient(
                                colors = listOf(
                                    accent.copy(alpha = 0.26f * glowAlpha),
                                    accent.copy(alpha = 0.08f * glowAlpha),
                                    Color.Transparent
                                ),
                                center = pivot,
                                radius = outerRadius
                            ),
                            radius = outerRadius,
                            center = pivot
                        )
                    }
                    val innerRadius = 46.dp.toPx()
                    withTransform({ scale(scaleX = 0.55f, scaleY = 1f, pivot = pivot) }) {
                        drawCircle(
                            brush = Brush.radialGradient(
                                colors = listOf(
                                    Color.White.copy(alpha = 0.60f * glowAlpha),
                                    Color.White.copy(alpha = 0.18f * glowAlpha),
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
            }
            .clearAndSetSemantics {
                contentDescription = label
                role = Role.Button
                onClick { click(BUTTON_LEFT); true }
            }
    )
}

/** Invisible vertical scroll strip occupying the landscape right black bezel in full-trackpad mode.
 * Pure black at rest; emits a matching right-edge glow tracking the scrolling finger. */
@Composable
internal fun RightScrollBezelGlow(inUse: Boolean, stripY: Float, modifier: Modifier) {
    val glowAlpha by animateFloatAsState(if (inUse) 1f else 0f, tween(if (inUse) 80 else 200), label = "right bezel glow")
    val accent = MaterialTheme.colorScheme.primary
    val label = stringResource(R.string.mobile_pad_scroll)
    Box(
        modifier
            .clip(androidx.compose.ui.graphics.RectangleShape)
            .drawWithContent {
                if (glowAlpha > 0.01f) {
                    val edge = 36.dp.toPx()
                    val cy = (if (stripY >= 0f) stripY else size.height * 0.5f)
                        .coerceIn(edge, (size.height - edge).coerceAtLeast(edge))
                    val pivot = Offset(size.width, cy)
                    val outerRadius = 68.dp.toPx()
                    withTransform({ scale(scaleX = 0.55f, scaleY = 1f, pivot = pivot) }) {
                        drawCircle(
                            brush = Brush.radialGradient(
                                colors = listOf(
                                    accent.copy(alpha = 0.22f * glowAlpha),
                                    accent.copy(alpha = 0.06f * glowAlpha),
                                    Color.Transparent
                                ),
                                center = pivot,
                                radius = outerRadius
                            ),
                            radius = outerRadius,
                            center = pivot
                        )
                    }
                    val innerRadius = 46.dp.toPx()
                    withTransform({ scale(scaleX = 0.55f, scaleY = 1f, pivot = pivot) }) {
                        drawCircle(
                            brush = Brush.radialGradient(
                                colors = listOf(
                                    Color.White.copy(alpha = 0.56f * glowAlpha),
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
            }
            .clearAndSetSemantics { contentDescription = label }
    )
}

/** The picture with its pad, and in landscape the invisible left click zone and optional right scroll bezel.
 * They are sibling views, so the framework gives each finger to the one it landed on. */
@SuppressLint("ViewConstructor")
internal class TouchSurface(context: Context, private val pad: View) : ViewGroup(context) {
    /** Takes the fingers on the left key, with the distance from the pad's origin to the key's. */
    var onKey: (MotionEvent, Float, Float) -> Unit = { _, _, _ -> }
    /** Takes the fingers on the right scroll bezel, with the distance from the pad's origin to the strip's. */
    var onScrollStrip: (MotionEvent, Float, Float) -> Unit = { _, _, _ -> }
    private val key = View(context)
    private val scrollStrip = View(context)
    private var area = Rect()
    private var keyArea = Rect()
    private var scrollArea = Rect()

    init {
        isMotionEventSplittingEnabled = true
        addView(pad)
        addView(key)
        addView(scrollStrip)
        @SuppressLint("ClickableViewAccessibility")
        key.setOnTouchListener { _, event ->
            onKey(event, (keyArea.left - area.left).toFloat(), (keyArea.top - area.top).toFloat())
            true
        }
        @SuppressLint("ClickableViewAccessibility")
        scrollStrip.setOnTouchListener { _, event ->
            onScrollStrip(event, (scrollArea.left - area.left).toFloat(), (scrollArea.top - area.top).toFloat())
            true
        }
    }

    /** In pixels of the stream. */
    fun place(area: Rect, key: Rect, scrollStrip: Rect = Rect()) {
        if (area == this.area && key == keyArea && scrollStrip == scrollArea) return
        this.area = area
        keyArea = key
        scrollArea = scrollStrip
        requestLayout()
    }

    override fun onMeasure(widthMeasureSpec: Int, heightMeasureSpec: Int) =
        setMeasuredDimension(MeasureSpec.getSize(widthMeasureSpec), MeasureSpec.getSize(heightMeasureSpec))

    override fun onLayout(changed: Boolean, l: Int, t: Int, r: Int, b: Int) {
        pad.layout(area.left, area.top, area.right, area.bottom)
        key.visibility = if (keyArea.isEmpty) GONE else VISIBLE
        key.layout(keyArea.left, keyArea.top, keyArea.right, keyArea.bottom)
        scrollStrip.visibility = if (scrollArea.isEmpty) GONE else VISIBLE
        scrollStrip.layout(scrollArea.left, scrollArea.top, scrollArea.right, scrollArea.bottom)
    }
}
