package com.fastdesk.mobile

import android.annotation.SuppressLint
import android.content.Context
import android.graphics.Rect
import android.view.HapticFeedbackConstants
import android.view.MotionEvent
import android.view.View
import android.view.ViewGroup
import androidx.compose.animation.core.animateDpAsState
import androidx.compose.foundation.background
import androidx.compose.foundation.border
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
import androidx.compose.ui.ExperimentalComposeUiApi
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.input.pointer.pointerInteropFilter
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.unit.dp

/** The look of the pad, its two keys in portrait, and the scroll strip. [TouchSurface] below
 * takes every touch outside the strip, so another finger can use the pad while one holds a key. */
@OptIn(ExperimentalComposeUiApi::class)
@Composable
internal fun TrackpadControls(
    pad: TrackpadLayout, landscape: Boolean, keysDown: Set<Int>, keysTouched: Set<Int>, strip: (MotionEvent) -> Boolean, modifier: Modifier
) {
    if (!pad.visible) return
    val scheme = MaterialTheme.colorScheme
    BoxWithConstraints(modifier) {
        val slot = if (landscape) Modifier.align(AbsoluteAlignment.BottomRight).width(pad.right.dp).fillMaxHeight()
                .padding(horizontal = 8.dp, vertical = 8.dp)
            else Modifier.align(Alignment.BottomCenter).fillMaxWidth().height(pad.surface.dp).padding(horizontal = 12.dp)
        val inset = if (landscape) minOf(68.dp, (maxHeight - 80.dp).coerceAtLeast(0.dp) / 2) else 0.dp
        Row(slot, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            val keys = if (landscape) 0f else pad.keys
            Column(Modifier.weight(1f).fillMaxHeight().glass(Corner.large).clearAndSetSemantics { }) {
                Box(Modifier.weight(1f).fillMaxWidth(), contentAlignment = Alignment.Center) {
                    if (pad.surface - keys > 100f || landscape)
                        Icon(Icons.Outlined.SwipeVertical, null, tint = scheme.onSurfaceVariant.copy(alpha = .6f))
                }
                if (keys > 0f) {
                    HorizontalDivider()
                    Row(Modifier.fillMaxWidth().height(keys.dp), verticalAlignment = Alignment.CenterVertically) {
                        MouseKeyFace(BUTTON_LEFT, keysDown, keysTouched, Modifier.weight(1f).fillMaxHeight())
                        VerticalDivider(Modifier.padding(vertical = 10.dp))
                        MouseKeyFace(BUTTON_RIGHT, keysDown, keysTouched, Modifier.weight(1f).fillMaxHeight())
                    }
                }
            }
            Box(Modifier.width(48.dp).fillMaxHeight().padding(vertical = inset).glass(CircleShape)
                .pointerInteropFilter { strip(it) }, contentAlignment = Alignment.Center) {
                Icon(Icons.Outlined.SwapVert, stringResource(R.string.mobile_pad_scroll), tint = scheme.onSurfaceVariant)
            }
        }
    }
}

/** Shows where one finger scrolls on the full-screen trackpad. The surface below takes the touch. */
@Composable
internal fun ScrollHint(inUse: Boolean, modifier: Modifier) {
    val width by animateDpAsState(if (inUse) 7.dp else 4.dp, label = "scroll strip")
    Box(modifier, contentAlignment = AbsoluteAlignment.CenterRight) {
        Box(Modifier.padding(horizontal = 5.dp).size(width, 88.dp).clip(CircleShape)
            // Reads on a white page and on a dark window.
            .background(Color(0xFF8C8C8C).copy(alpha = if (inUse) 1f else .7f)).border(.5.dp, Color.White.copy(alpha = .45f), CircleShape))
    }
}

/** Only the look of a mouse key, see [TouchSurface]. */
@Composable
internal fun MouseKeyFace(button: Int, keysDown: Set<Int>, keysTouched: Set<Int>, modifier: Modifier) {
    val scheme = MaterialTheme.colorScheme
    val shade = if (button in keysDown) .16f else if (button in keysTouched) .07f else 0f
    Box(modifier.background(scheme.onSurface.copy(alpha = shade)).clearAndSetSemantics { },
        contentAlignment = Alignment.Center) {
        Text(stringResource(if (button == BUTTON_LEFT) R.string.mobile_key_left else R.string.mobile_key_right),
            style = MaterialTheme.typography.labelMedium, color = scheme.onSurfaceVariant)
    }
}

/** The pad and its mouse keys as sibling Android views. The framework then gives each
 * finger to the view it landed on, so one thumb can hold a key while another moves. */
@SuppressLint("ViewConstructor")
internal class TouchSurface(context: Context, private val pad: View) : ViewGroup(context) {
    var onKey: (Int, Boolean) -> Unit = { _, _ -> }
    var onTouched: (Int, Boolean) -> Unit = { _, _ -> }
    private val keys = listOf(BUTTON_LEFT to R.string.mobile_key_left, BUTTON_RIGHT to R.string.mobile_key_right)
        .map { (button, label) -> View(context).apply { arm(button, context.getString(label)) } }
    private var area = Rect()
    private var areas = listOf(Rect(), Rect())

    init {
        isMotionEventSplittingEnabled = true
        addView(pad)
        keys.forEach(::addView)
    }

    @SuppressLint("ClickableViewAccessibility")
    private fun View.arm(button: Int, label: String) {
        contentDescription = label
        val density = resources.displayMetrics.density
        val finger = KeyTouch()
        var clicking = false
        val release = Runnable { clicking = false; onKey(button, false) }
        fun finishClick() {
            if (!clicking) return
            removeCallbacks(release)
            release.run()
        }
        fun press() {
            performHapticFeedback(HapticFeedbackConstants.VIRTUAL_KEY)
            onKey(button, true)
        }
        val rest = Runnable { if (finger.rested() == KeyTouch.Step.PRESS) press() }
        fun take(step: KeyTouch.Step) {
            removeCallbacks(rest)
            when (step) {
                KeyTouch.Step.NOTHING -> {}
                KeyTouch.Step.PRESS -> press()
                KeyTouch.Step.RELEASE -> onKey(button, false)
                KeyTouch.Step.CLICK -> {
                    finishClick()
                    press()
                    clicking = true
                    postDelayed(release, KeyTouch.CLICK_MS)
                }
            }
        }
        // A screen reader has no finger to hold down.
        setOnClickListener { take(KeyTouch.Step.CLICK) }
        setOnTouchListener { _, event ->
            val (x, y) = event.x / density to event.y / density
            when (event.actionMasked) {
                MotionEvent.ACTION_DOWN -> {
                    finishClick()
                    finger.began(x, y)
                    postDelayed(rest, KeyTouch.HOLD_AFTER_MS)
                }
                MotionEvent.ACTION_MOVE -> finger.moved(x, y)
                MotionEvent.ACTION_UP -> { finger.moved(x, y); take(finger.ended()) }
                MotionEvent.ACTION_CANCEL -> take(finger.cancelled())
            }
            onTouched(button, finger.touched)
            true
        }
    }

    /** [area] is the picture with its pad, [areas] the left and right key. All in pixels of the stream. */
    fun place(area: Rect, areas: List<Rect>) {
        if (area == this.area && areas == this.areas) return
        this.area = area
        this.areas = areas
        requestLayout()
    }

    override fun onMeasure(widthMeasureSpec: Int, heightMeasureSpec: Int) =
        setMeasuredDimension(MeasureSpec.getSize(widthMeasureSpec), MeasureSpec.getSize(heightMeasureSpec))

    override fun onLayout(changed: Boolean, l: Int, t: Int, r: Int, b: Int) {
        pad.layout(area.left, area.top, area.right, area.bottom)
        keys.zip(areas).forEach { (key, area) ->
            key.visibility = if (area.isEmpty) GONE else VISIBLE
            key.layout(area.left, area.top, area.right, area.bottom)
        }
    }
}
