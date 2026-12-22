package com.fastdesk.mobile

import android.graphics.Bitmap
import android.graphics.SurfaceTexture
import android.view.Surface
import android.view.TextureView
import android.widget.ImageView
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.calculateCentroid
import androidx.compose.foundation.gestures.calculatePan
import androidx.compose.foundation.gestures.calculateZoom
import androidx.compose.foundation.layout.*
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.Close
import androidx.compose.material.icons.outlined.ZoomOutMap
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.TransformOrigin
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.isActive
import kotlinx.coroutines.withContext
import kotlin.math.roundToInt

internal val CoreDisplaysSnapshotResp.visibleDisplays: List<RemoteDisplayInfo>
    get() = displays.filter { it.enabled && it.id.isNotEmpty() && it.width > 0 && it.height > 0 }

@Composable
internal fun DisplayOverview(
    snapshot: CoreDisplaysSnapshotResp, generation: Long, primary: TextureView?,
    dismiss: () -> Unit, select: (RemoteDisplayInfo) -> Unit
) {
    val screens = remember(snapshot) { snapshot.visibleDisplays }
    val left = screens.minOf { it.left.toFloat() }
    val top = screens.minOf { it.top.toFloat() }
    val width = screens.maxOf { it.left.toFloat() + it.width } - left
    val height = screens.maxOf { it.top.toFloat() + it.height } - top
    var zoom by remember { mutableFloatStateOf(1f) }
    var pan by remember { mutableStateOf(Offset.Zero) }
    Column(Modifier.fillMaxSize().background(MaterialTheme.colorScheme.surface)
        .displayCutoutPadding().navigationBarsPadding()
        .pointerInput(Unit) { awaitPointerEventScope { while (true) awaitPointerEvent() } }) {
        Row(Modifier.fillMaxWidth().padding(start = 18.dp, end = 8.dp),
            verticalAlignment = Alignment.CenterVertically) {
            Text(stringResource(R.string.mobile_all_displays), Modifier.weight(1f),
                style = MaterialTheme.typography.titleMedium)
            IconButton(onClick = { zoom = 1f; pan = Offset.Zero }) {
                Icon(Icons.Outlined.ZoomOutMap, stringResource(R.string.mobile_reset_zoom))
            }
            IconButton(onClick = dismiss) {
                Icon(Icons.Outlined.Close, stringResource(R.string.mobile_close_overview))
            }
        }
        BoxWithConstraints(Modifier.weight(1f).fillMaxWidth().padding(8.dp).clipToBounds()) {
            val density = LocalDensity.current
            val w = constraints.maxWidth.toFloat()
            val h = constraints.maxHeight.toFloat()
            val fit = minOf(w / width, h / height)
            val center = Offset(w, h) / 2f
            LaunchedEffect(w, h) { zoom = 1f; pan = Offset.Zero }
            // Transform the entire fitted board. A pinch never resizes a decoder surface.
            Box(Modifier.fillMaxSize().pointerInput(fit, w, h) {
                awaitEachGesture {
                    awaitFirstDown(requireUnconsumed = false)
                    var multiple = false
                    do {
                        val event = awaitPointerEvent(PointerEventPass.Initial)
                        val changes = event.changes
                        if (changes.count { it.pressed } >= 2) multiple = true
                        if (changes.count { it.pressed && it.previousPressed } >= 2) {
                            val focus = event.calculateCentroid(useCurrent = false) - center
                            val next = (zoom * event.calculateZoom()).coerceIn(1f, 8f)
                            val translated = focus + (pan - focus) * (next / zoom) + event.calculatePan()
                            val limitX = ((width * fit * next - w) * 0.5f).coerceAtLeast(0f)
                            val limitY = ((height * fit * next - h) * 0.5f).coerceAtLeast(0f)
                            pan = Offset(translated.x.coerceIn(-limitX, limitX), translated.y.coerceIn(-limitY, limitY))
                            zoom = next
                        }
                        if (multiple) changes.forEach { it.consume() }
                    } while (changes.any { it.pressed })
                }
            }.graphicsLayer {
                transformOrigin = TransformOrigin.Center
                scaleX = zoom
                scaleY = zoom
                translationX = pan.x
                translationY = pan.y
            }) {
                for (screen in screens) key(screen.id) {
                    val active = screen.id == snapshot.active_display_id
                    val x = (w - width * fit) / 2 + (screen.left - left) * fit
                    val y = (h - height * fit) / 2 + (screen.top - top) * fit
                    val tileWidth = with(density) { (screen.width * fit).toDp() }
                    val tileHeight = with(density) { (screen.height * fit).toDp() }
                    Box(Modifier.absoluteOffset { IntOffset(x.roundToInt(), y.roundToInt()) }
                        .size(tileWidth, tileHeight).clipToBounds()
                        .background(MaterialTheme.colorScheme.surfaceVariant)
                        .border(if (active) 2.dp else 1.dp,
                            if (active) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.outline)
                        .clickable { select(screen) }) {
                        if (active) PrimaryMonitor(primary)
                        else SecondaryMonitor(generation, screen.id)
                        Text(screen.name.ifBlank { screen.id },
                            Modifier.align(Alignment.BottomStart).background(Color.Black.copy(alpha = .65f))
                                .padding(horizontal = 6.dp, vertical = 2.dp),
                            color = Color.White, style = MaterialTheme.typography.labelSmall,
                            maxLines = 1, overflow = TextOverflow.Ellipsis)
                    }
                }
            }
        }
    }
}

@Composable
private fun PrimaryMonitor(source: TextureView?) {
    // Keep the original decoder and its session alive. Read only a tile-sized
    // texture, and only while the overview is on screen.
    var target by remember { mutableStateOf<ImageView?>(null) }
    AndroidView(factory = { ImageView(it).apply {
        scaleType = ImageView.ScaleType.FIT_XY
        target = this
    } }, modifier = Modifier.fillMaxSize())
    LaunchedEffect(source, target) {
        val view = target ?: return@LaunchedEffect
        val texture = source ?: return@LaunchedEffect
        var buffer: Bitmap? = null
        while (isActive) {
            if (texture.isAvailable && view.width > 0 && view.height > 0) {
                val frame = buffer?.takeIf { it.width == view.width && it.height == view.height }
                    ?: Bitmap.createBitmap(view.width, view.height, Bitmap.Config.ARGB_8888)
                buffer = frame
                runCatching { texture.getBitmap(frame) }.getOrNull()?.let { view.setImageBitmap(it) }
            }
            delay(80)
        }
    }
}

@Composable
private fun SecondaryMonitor(generation: Long, id: String) {
    var handle by remember(generation, id) { mutableStateOf<Long?>(null) }
    DisposableEffect(generation, id) {
        val opened = NativeCore.monitorOpen(generation, id)
        handle = opened
        onDispose { if (opened != 0L) NativeCore.monitorClose(opened) }
    }
    val token = handle ?: return
    val decoder = remember(token) { MediaCodecVideoDecoder { NativeCore.monitorRefresh(token) } }
    var ready by remember(token) { mutableStateOf(false) }
    var unavailable by remember(token) { mutableStateOf(token == 0L) }
    DisposableEffect(decoder) { onDispose { decoder.release() } }
    LaunchedEffect(token) {
        if (token == 0L) return@LaunchedEffect
        withContext(Dispatchers.IO) {
            decoder.beginSession(token)
            while (isActive && !decoder.failed) {
                if (!decoder.attached) { delay(16); continue }
                val packet = NativeCore.monitorNext(token)
                if (!isActive) break
                decoder.pump(packet, token)
                if (packet == null) delay(16)
            }
        }
    }
    LaunchedEffect(token) { delay(8000); unavailable = true }
    Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
        AndroidView(factory = { context -> TextureView(context).apply {
            isOpaque = false
            surfaceTextureListener = object : TextureView.SurfaceTextureListener {
                private var surface: Surface? = null
                override fun onSurfaceTextureAvailable(texture: SurfaceTexture, width: Int, height: Int) {
                    surface = Surface(texture).also { decoder.attachSurface(it) }
                }
                override fun onSurfaceTextureSizeChanged(texture: SurfaceTexture, width: Int, height: Int) = Unit
                override fun onSurfaceTextureUpdated(texture: SurfaceTexture) {
                    decoder.textureUpdated()
                    ready = decoder.presented
                }
                override fun onSurfaceTextureDestroyed(texture: SurfaceTexture): Boolean {
                    decoder.detachSurface()
                    surface?.release()
                    surface = null
                    return true
                }
            }
        } }, modifier = Modifier.fillMaxSize())
        if (!ready) Text(stringResource(if (unavailable) R.string.mobile_tap_display else R.string.mobile_device_connecting),
            style = MaterialTheme.typography.labelMedium)
    }
}
