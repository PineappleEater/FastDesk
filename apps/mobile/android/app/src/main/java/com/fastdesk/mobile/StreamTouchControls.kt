package com.fastdesk.mobile

import android.annotation.SuppressLint
import android.content.Context
import android.graphics.Rect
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
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.onClick
import androidx.compose.ui.semantics.role
import androidx.compose.ui.unit.dp

/** The look of the pad, its two keys in portrait, and the scroll strip. [TouchSurface] below takes
 * every touch, so a finger can slide across all of them. [light] has the bits of [NativeCore.touchState]. */
@Composable
internal fun TrackpadControls(
    pad: TrackpadLayout, landscape: Boolean, light: Int, click: (Int) -> Unit, modifier: Modifier
) {
    if (!pad.visible) return
    val scheme = MaterialTheme.colorScheme
    BoxWithConstraints(modifier) {
        val slot = if (landscape) Modifier.align(AbsoluteAlignment.BottomRight).width(pad.right.dp).fillMaxHeight()
                .padding(horizontal = 8.dp, vertical = 8.dp)
            else Modifier.align(Alignment.BottomCenter).fillMaxWidth().height(pad.surface.dp).padding(horizontal = 12.dp)
        val inset = if (landscape) TrackpadLayout.stripInset(maxHeight.value).dp else 0.dp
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
            Box(Modifier.width(TrackpadLayout.STRIP.dp).fillMaxHeight().padding(vertical = inset).glass(CircleShape)
                .background(scheme.onSurface.copy(alpha = if (light and 4 != 0) .12f else 0f)), contentAlignment = Alignment.Center) {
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

/** The picture with its pad, and in landscape the left key beside it. They are sibling views, so the
 * framework gives each finger to the one it landed on. */
@SuppressLint("ViewConstructor")
internal class TouchSurface(context: Context, private val pad: View) : ViewGroup(context) {
    /** Takes the fingers on the key, with the distance from the pad's origin to the key's. */
    var onKey: (MotionEvent, Float, Float) -> Unit = { _, _, _ -> }
    private val key = View(context)
    private var area = Rect()
    private var keyArea = Rect()

    init {
        isMotionEventSplittingEnabled = true
        addView(pad)
        addView(key)
        @SuppressLint("ClickableViewAccessibility")
        key.setOnTouchListener { _, event ->
            onKey(event, (keyArea.left - area.left).toFloat(), (keyArea.top - area.top).toFloat())
            true
        }
    }

    /** In pixels of the stream. */
    fun place(area: Rect, key: Rect) {
        if (area == this.area && key == keyArea) return
        this.area = area
        keyArea = key
        requestLayout()
    }

    override fun onMeasure(widthMeasureSpec: Int, heightMeasureSpec: Int) =
        setMeasuredDimension(MeasureSpec.getSize(widthMeasureSpec), MeasureSpec.getSize(heightMeasureSpec))

    override fun onLayout(changed: Boolean, l: Int, t: Int, r: Int, b: Int) {
        pad.layout(area.left, area.top, area.right, area.bottom)
        key.visibility = if (keyArea.isEmpty) GONE else VISIBLE
        key.layout(keyArea.left, keyArea.top, keyArea.right, keyArea.bottom)
    }
}
