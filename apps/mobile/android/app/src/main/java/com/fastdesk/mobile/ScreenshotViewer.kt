package com.fastdesk.mobile

import android.graphics.Bitmap
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.gestures.detectTransformGestures
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.Close
import androidx.compose.material.icons.outlined.Refresh
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties

@Composable
internal fun ScreenshotViewer(
    bitmap: Bitmap, host: String, refreshing: Boolean,
    refresh: () -> Unit, close: () -> Unit
) {
    Dialog(onDismissRequest = close, properties = DialogProperties(usePlatformDefaultWidth = false, decorFitsSystemWindows = false)) {
        BoxWithConstraints(Modifier.fillMaxSize().background(Color.Black).clipToBounds()) {
            val w = constraints.maxWidth.toFloat()
            val h = constraints.maxHeight.toFloat()
            var scale by remember(bitmap, w, h) { mutableFloatStateOf(1f) }
            var offset by remember(bitmap, w, h) { mutableStateOf(Offset.Zero) }
            fun transform(focus: Offset, pan: Offset, factor: Float) {
                val next = (scale * factor).coerceIn(1f, 4f)
                val center = Offset(w / 2, h / 2)
                val delta = offset + pan + (focus - center - offset) * (1f - next / scale)
                val fit = minOf(w / bitmap.width, h / bitmap.height)
                val maxX = ((bitmap.width * fit * next - w) / 2).coerceAtLeast(0f)
                val maxY = ((bitmap.height * fit * next - h) / 2).coerceAtLeast(0f)
                offset = Offset(delta.x.coerceIn(-maxX, maxX), delta.y.coerceIn(-maxY, maxY))
                scale = next
            }
            Image(bitmap.asImageBitmap(), host, Modifier.fillMaxSize()
                .pointerInput(bitmap, w, h) {
                    detectTapGestures(onDoubleTap = {
                        transform(it, Offset.Zero, if (scale > 1.01f) 1f / scale else 2.5f)
                    })
                }
                .pointerInput(bitmap, w, h) {
                    detectTransformGestures { focus, pan, zoom, _ -> transform(focus, pan, zoom) }
                }
                .graphicsLayer {
                    scaleX = scale
                    scaleY = scale
                    translationX = offset.x
                    translationY = offset.y
                }, contentScale = ContentScale.Fit)
            Row(Modifier.fillMaxWidth().align(Alignment.TopCenter).displayCutoutPadding().systemBarsPadding().padding(12.dp),
                horizontalArrangement = Arrangement.SpaceBetween) {
                IconButton(onClick = close, Modifier.remoteSurface(CircleShape)) {
                    Icon(Icons.Outlined.Close, stringResource(android.R.string.cancel), tint = MaterialTheme.colorScheme.onSurface)
                }
                IconButton(onClick = refresh, Modifier.remoteSurface(CircleShape), enabled = !refreshing) {
                    if (refreshing) CircularProgressIndicator(Modifier.size(18.dp), strokeWidth = 2.dp)
                    else Icon(Icons.Outlined.Refresh, stringResource(R.string.refresh_image), tint = MaterialTheme.colorScheme.onSurface)
                }
            }
        }
    }
}
