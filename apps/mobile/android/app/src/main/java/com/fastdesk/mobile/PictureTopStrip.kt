package com.fastdesk.mobile

import android.graphics.Bitmap
import android.view.TextureView
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.tween
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.lerp
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.dp
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.repeatOnLifecycle
import kotlinx.coroutines.delay
import kotlinx.coroutines.isActive
import kotlin.math.ceil
import kotlin.math.roundToInt

/** Fills the [height] pixels above the picture with the colors of its top edge. [place] tells where that edge is. */
@Composable
internal fun PictureTopStrip(texture: TextureView?, height: Float, place: () -> PictureTop.Place?) {
    var shown by remember { mutableStateOf<PictureTop?>(null) }
    var before by remember { mutableStateOf<PictureTop?>(null) }
    val mix = remember { Animatable(1f) }
    val latestPlace by rememberUpdatedState(place)
    val owner = LocalLifecycleOwner.current
    LaunchedEffect(texture, owner) {
        val small = Bitmap.createBitmap(COLUMNS, ROWS, Bitmap.Config.ARGB_8888)
        val row = IntArray(COLUMNS)
        owner.repeatOnLifecycle(Lifecycle.State.STARTED) {
            while (isActive) {
                val at = latestPlace()
                val next = if (at == null || texture == null || !texture.isAvailable) null
                    else runCatching { texture.getBitmap(small) }.getOrNull()?.let {
                        val from = (at.from * COLUMNS).toInt().coerceIn(0, COLUMNS - 1)
                        val count = (at.to * COLUMNS).toInt().coerceIn(from + 1, COLUMNS) - from
                        it.getPixels(row, 0, COLUMNS, from, (at.row * ROWS).toInt().coerceIn(0, ROWS - 1), count, 1)
                        PictureTop(at.left, at.right, at.gap, PictureTop.means(row.copyOf(count)))
                    }
                if (next != shown) {
                    before = shown
                    shown = next
                    mix.snapTo(0f)
                    mix.animateTo(1f, tween(STEP_MS, easing = LinearEasing))
                } else delay(STEP_MS.toLong())
            }
        }
    }
    // A gradient draws nothing but black in a place without a size.
    Spacer(Modifier.offset { IntOffset(0, -height.roundToInt()) }.fillMaxWidth()
        // The picture may start up to a point lower, and the filter cuts off what lies outside.
        .height(with(LocalDensity.current) { height.toDp() } + 2.dp).pictureFilter().drawBehind {
        val new = shown ?: before ?: return@drawBehind
        val old = before ?: new
        val part = mix.value
        val left = old.left + (new.left - old.left) * part
        val right = old.right + (new.right - old.right) * part
        drawRect(
            // Every color stands in the middle of the part it came from.
            Brush.horizontalGradient(*Array(new.colors.size) {
                (it + 0.5f) / new.colors.size to lerp(Color(old.colors[it]), Color(new.colors[it]), part)
            }, startX = left, endX = right),
            Offset(left, 0f), Size(right - left, height + ceil(new.gap)),
            alpha = if (shown == null) 1f - part else if (before == null) part else 1f)
    })
}

private const val STEP_MS = 200
private const val COLUMNS = 64
/** One row is about four pixels of a phone screen. */
private const val ROWS = 512
