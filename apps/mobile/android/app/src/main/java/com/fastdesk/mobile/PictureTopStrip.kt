package com.fastdesk.mobile

import android.graphics.Bitmap
import android.view.TextureView
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.tween
import androidx.compose.foundation.layout.Spacer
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
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.repeatOnLifecycle
import kotlinx.coroutines.delay
import kotlinx.coroutines.isActive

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
                        PictureTop(at.left, at.right, PictureTop.means(row.copyOf(count)))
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
    Spacer(Modifier.drawBehind {
        val new = shown ?: before ?: return@drawBehind
        val old = before ?: new
        val part = mix.value
        val left = old.left + (new.left - old.left) * part
        val right = old.right + (new.right - old.right) * part
        drawRect(
            Brush.horizontalGradient(new.colors.indices.map { lerp(Color(old.colors[it]), Color(new.colors[it]), part) }, left, right),
            Offset(left, -height), Size(right - left, height),
            alpha = if (shown == null) 1f - part else if (before == null) part else 1f)
    })
}

private const val STEP_MS = 200
private const val COLUMNS = 64
/** One row is about four pixels of a phone screen. */
private const val ROWS = 512
