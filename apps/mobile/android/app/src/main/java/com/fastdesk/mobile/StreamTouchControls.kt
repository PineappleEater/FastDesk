package com.fastdesk.mobile

import android.annotation.SuppressLint
import android.content.Context
import android.view.HapticFeedbackConstants
import android.view.MotionEvent
import android.view.View
import android.view.ViewGroup
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.*
import androidx.compose.material3.*
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.AbsoluteAlignment
import androidx.compose.ui.Alignment
import androidx.compose.ui.ExperimentalComposeUiApi
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.input.pointer.pointerInteropFilter
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalView

@OptIn(ExperimentalComposeUiApi::class)
@Composable
internal fun StreamTouchControls(
    viewport: Modifier,
    pad: TrackpadLayout,
    controls: StreamControls,
    rail: Dp,
    keysDown: Set<Int>,
    wide: Boolean,
    topBar: Boolean,
    zoomed: Boolean,
    rotate: () -> Unit,
    keyboard: () -> Unit,
    strip: (MotionEvent) -> Boolean,
    fit: () -> Unit
) {
    BoxWithConstraints(viewport) {
        // Only the look. TouchSurface below takes the touches, so another finger can use the pad.
        val key: @Composable (Int, Rect, Modifier) -> Unit = { button, area, shape ->
            if (area.height > 0f) {
                Box(Modifier.align(AbsoluteAlignment.TopLeft).absoluteOffset(area.left.dp, area.top.dp)
                    .size(area.width.dp, area.height.dp).then(shape)
                    .background(Color.White.copy(alpha = if (button in keysDown) .18f else 0f))
                    .clearAndSetSemantics { }, contentAlignment = Alignment.Center) {
                    Text(stringResource(if (button == BUTTON_LEFT) R.string.mobile_key_left else R.string.mobile_key_right),
                        style = MaterialTheme.typography.labelMedium, color = Color.White.copy(alpha = .72f))
                }
            }
        }
        val fitText = stringResource(if (zoomed) R.string.mobile_reset_zoom else R.string.mobile_fill_video)
        val keyboardText = stringResource(R.string.mobile_shortcuts_keyboard)
        val rotateText = stringResource(if (wide) R.string.mobile_portrait else R.string.mobile_landscape)
        if (pad.visible) {
            val dock = if (wide) Modifier.align(AbsoluteAlignment.BottomRight).width(pad.right.dp).fillMaxHeight()
                else Modifier.absoluteOffset(y = (controls.surfaceTop - StreamControls.GAP).dp).fillMaxWidth()
                    .height((controls.surfaceHeight + 2 * StreamControls.GAP).dp)
            val gap = if (!wide) 0.dp else minOf(68.dp, (maxHeight - 64.dp).coerceAtLeast(0.dp) / 2)
            Row(dock.padding(horizontal = if (wide) 10.dp else 12.dp, vertical = 8.dp),
                horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                // The underlying input view owns the pad, apart from the scroll strip.
                Box(Modifier.weight(1f).fillMaxHeight().glass(RoundedCornerShape(12.dp), overVideo = true))
                Box(Modifier.width(48.dp).fillMaxHeight().padding(vertical = gap)
                    .glass(CircleShape, overVideo = true)
                    .pointerInteropFilter { strip(it) }, contentAlignment = Alignment.Center) {
                    Icon(Icons.Outlined.SwapVert, stringResource(R.string.mobile_pad_scroll), tint = Color.White)
                }
            }
            if (!wide && controls.keyHeight > 0f) {
                val keys = controls.leftKey
                HorizontalDivider(Modifier.absoluteOffset(keys.left.dp, keys.top.dp)
                    .width((controls.rightKey.right - keys.left).dp), color = Color.White.copy(alpha = .16f))
                Box(Modifier.absoluteOffset(keys.right.dp, (keys.top + 10).dp).size(1.dp, (keys.height - 20).dp)
                    .background(Color.White.copy(alpha = .16f)))
                key(BUTTON_LEFT, keys, Modifier.clip(RoundedCornerShape(bottomStart = 12.dp)))
                key(BUTTON_RIGHT, controls.rightKey, Modifier.clip(RoundedCornerShape(bottomEnd = 12.dp)))
            }
        }
        val rotateButton: @Composable () -> Unit = {
            FilledTonalIconButton(onClick = rotate, modifier = Modifier.size(48.dp)) {
                Icon(if (wide) Icons.Outlined.RotateLeft else Icons.Outlined.RotateRight,
                    rotateText, modifier = Modifier.size(21.dp))
            }
        }
        val fitButton: @Composable () -> Unit = {
            FilledTonalIconButton(onClick = fit) {
                Icon(if (zoomed) Icons.Outlined.ZoomOutMap else Icons.Outlined.ZoomIn, fitText)
            }
        }
        val keyboardButton: @Composable () -> Unit = {
            FilledTonalIconButton(onClick = keyboard) { Icon(Icons.Outlined.Keyboard, keyboardText) }
        }
        if (wide) {
            val group: @Composable (Boolean, Boolean) -> Unit = { top, bottom ->
                Column(Modifier.width(52.dp).glass(RoundedCornerShape(26.dp), overVideo = true)
                    .verticalScroll(rememberScrollState()).padding(vertical = 4.dp),
                    horizontalAlignment = Alignment.CenterHorizontally) {
                    CompositionLocalProvider(LocalContentColor provides Color.White) {
                        if (top) {
                            IconButton(onClick = rotate) {
                                Icon(Icons.Outlined.RotateLeft, rotateText, Modifier.size(21.dp))
                            }
                            IconButton(onClick = fit) {
                                Icon(if (zoomed) Icons.Outlined.ZoomOutMap else Icons.Outlined.ZoomIn, fitText,
                                    Modifier.size(21.dp))
                            }
                        }
                        if (bottom) {
                            IconButton(onClick = keyboard) {
                                Icon(Icons.Outlined.Keyboard, keyboardText, Modifier.size(21.dp))
                            }
                        }
                    }
                }
            }
            if (maxHeight >= StreamControls.SPLIT_RAIL.dp) {
                Column(Modifier.align(AbsoluteAlignment.CenterLeft).fillMaxHeight()
                    .absolutePadding(left = rail, top = 12.dp,
                        bottom = if (controls.keyHeight > 0f) (18 + controls.keyHeight).dp else 12.dp)
                    .width(64.dp), verticalArrangement = Arrangement.SpaceBetween,
                    horizontalAlignment = Alignment.CenterHorizontally) {
                    group(true, false)
                    group(false, true)
                }
                key(BUTTON_LEFT, controls.leftKey, Modifier.glass(RoundedCornerShape(16.dp), overVideo = true))
            } else {
                Box(Modifier.align(AbsoluteAlignment.CenterLeft).absolutePadding(left = rail)
                    .width(64.dp).padding(top = if (topBar) 56.dp else 0.dp),
                    contentAlignment = Alignment.Center) { group(true, true) }
            }
        } else if (pad.visible) {
            Row(Modifier.align(Alignment.BottomStart).fillMaxWidth()
                .padding(start = 16.dp, bottom = 10.dp),
                horizontalArrangement = Arrangement.spacedBy(6.dp),
                verticalAlignment = Alignment.CenterVertically) {
                rotateButton()
                fitButton()
                keyboardButton()
            }
        } else {
            Box(Modifier.align(Alignment.BottomStart).padding(start = 12.dp, bottom = 10.dp)) {
                rotateButton()
            }
        }
    }
}

/** Left edge of the landscape button rail. It moves inwards only for a camera at one of its ends. */
@Composable
internal fun leftRailInset(height: Dp): Dp {
    val density = LocalDensity.current
    val cutouts = if (android.os.Build.VERSION.SDK_INT >= 28) {
        LocalView.current.rootWindowInsets?.displayCutout?.boundingRects.orEmpty().filter {
            it.left < with(density) { 64.dp.roundToPx() }
        }
    } else emptyList()
    val free = with(density) { 124.dp.roundToPx()..(height / 2 + 66.dp).roundToPx() }
    if (cutouts.all { it.top >= free.first && it.bottom <= free.last }) return 0.dp
    return with(density) { cutouts.maxOf { it.right }.toDp() }
}

/** The pad and its mouse keys as sibling Android views. The framework then gives each
 * finger to the view it landed on, so one thumb can hold a key while another moves. */
@SuppressLint("ViewConstructor")
internal class TouchSurface(context: Context, private val pad: View) : ViewGroup(context) {
    var onKey: (Int, Boolean) -> Unit = { _, _ -> }
    private val keys = listOf(BUTTON_LEFT to R.string.mobile_key_left, BUTTON_RIGHT to R.string.mobile_key_right)
        .map { (button, label) -> View(context).apply { arm(button, context.getString(label)) } }
    private var padLeft = 0
    private var areas = listOf(android.graphics.Rect(), android.graphics.Rect())

    init {
        isMotionEventSplittingEnabled = true
        addView(pad)
        keys.forEach(::addView)
    }

    @SuppressLint("ClickableViewAccessibility")
    private fun View.arm(button: Int, label: String) {
        contentDescription = label
        // A screen reader has no finger to hold down.
        setOnClickListener { onKey(button, true); onKey(button, false) }
        setOnTouchListener { view, event ->
            when (event.actionMasked) {
                MotionEvent.ACTION_DOWN -> {
                    view.performHapticFeedback(HapticFeedbackConstants.VIRTUAL_KEY)
                    onKey(button, true)
                }
                MotionEvent.ACTION_UP, MotionEvent.ACTION_CANCEL -> onKey(button, false)
            }
            true
        }
    }

    fun place(left: Int, areas: List<android.graphics.Rect>) {
        if (left == padLeft && areas == this.areas) return
        padLeft = left
        this.areas = areas
        requestLayout()
    }

    override fun onMeasure(widthMeasureSpec: Int, heightMeasureSpec: Int) =
        setMeasuredDimension(MeasureSpec.getSize(widthMeasureSpec), MeasureSpec.getSize(heightMeasureSpec))

    override fun onLayout(changed: Boolean, l: Int, t: Int, r: Int, b: Int) {
        pad.layout(padLeft, 0, r - l, b - t)
        keys.zip(areas).forEach { (key, area) ->
            key.visibility = if (area.isEmpty) GONE else VISIBLE
            key.layout(area.left, area.top, area.right, area.bottom)
        }
    }
}
