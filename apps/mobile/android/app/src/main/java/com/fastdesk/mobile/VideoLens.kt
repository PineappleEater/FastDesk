package com.fastdesk.mobile

import android.app.ActivityManager
import android.os.Build
import androidx.compose.ui.platform.LocalView
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.BlurEffect
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.graphics.TileMode
import androidx.compose.ui.graphics.drawscope.scale
import androidx.compose.ui.graphics.drawscope.translate
import androidx.compose.ui.graphics.layer.GraphicsLayer
import androidx.compose.ui.graphics.layer.drawLayer
import androidx.compose.ui.graphics.rememberGraphicsLayer
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.layout.positionInRoot
import androidx.compose.ui.unit.dp

/** Replay the video display list behind the small controls. Never read pixels back to the CPU. */
internal class VideoLens(val video: GraphicsLayer) {
    var origin by mutableStateOf(Offset.Zero)
}

@Composable
internal fun rememberVideoLens(visible: Boolean): VideoLens? {
    if (!visible || Build.VERSION.SDK_INT < 31) return null
    val view = LocalView.current
    if (!view.isHardwareAccelerated ||
        remember(view) { view.context.getSystemService(ActivityManager::class.java)?.isLowRamDevice == true }
    ) return null
    val layer = rememberGraphicsLayer()
    return remember(layer) { VideoLens(layer) }
}

internal fun Modifier.videoSource(lens: VideoLens?): Modifier {
    if (lens == null) return this
    return onGloballyPositioned { lens.origin = it.positionInRoot() }.drawWithContent {
        lens.video.record { this@drawWithContent.drawContent() }
        drawLayer(lens.video)
    }
}

@Composable
internal fun Modifier.videoGlass(lens: VideoLens?, shape: Shape): Modifier {
    if (lens == null) return glass(shape, overVideo = true)
    var position by remember { mutableStateOf(Offset.Zero) }
    val blur = rememberGraphicsLayer()
    return clip(shape).onGloballyPositioned { position = it.positionInRoot() }
        .drawBehind {
            val delta = lens.origin - position
            val radius = 14.dp.toPx()
            blur.renderEffect = BlurEffect(radius, radius, TileMode.Clamp)
            blur.record {
                scale(1.055f) { translate(delta.x, delta.y) { drawLayer(lens.video) } }
            }
            drawLayer(blur)
        }
        .glass(shape, overVideo = true, elevation = 0.dp)
}
