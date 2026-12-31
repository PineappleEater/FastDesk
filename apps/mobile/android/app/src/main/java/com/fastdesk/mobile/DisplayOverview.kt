package com.fastdesk.mobile

import android.graphics.Bitmap
import android.graphics.SurfaceTexture
import android.os.SystemClock
import android.view.Surface
import android.view.TextureView
import android.widget.ImageView
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.spring
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.calculateCentroid
import androidx.compose.foundation.gestures.calculatePan
import androidx.compose.foundation.gestures.calculateZoom
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.Close
import androidx.compose.material.icons.outlined.ZoomOutMap
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.AbsoluteAlignment
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.TransformOrigin
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.layout.boundsInRoot
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.layout.positionInRoot
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.compose.ui.zIndex
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.isActive
import kotlinx.coroutines.withContext
import kotlin.math.roundToInt

internal val CoreDisplaysSnapshotResp.visibleDisplays: List<RemoteDisplayInfo>
    get() = displays.filter { it.enabled && it.id.isNotEmpty() && it.width > 0 && it.height > 0 }

/** Caches downscaled last-known frames per display within a stream generation so reopening
 * All Displays shows instant previews instead of flashing a "Connecting…" placeholder. */
internal object OverviewSnapshotCache {
    private var generation = 0L
    private val images = HashMap<String, Bitmap>()

    @Synchronized fun get(gen: Long, id: String): Bitmap? {
        if (gen == 0L || gen != generation || id.isEmpty()) return null
        return images[id]?.takeIf { !it.isRecycled }
    }

    @Synchronized fun store(gen: Long, id: String, source: Bitmap?) {
        if (gen == 0L || id.isEmpty() || source == null || source.isRecycled) return
        val maxEdge = 960f
        val largest = maxOf(source.width, source.height).toFloat()
        val stored = if (largest > maxEdge) {
            val scale = maxEdge / largest
            val tw = (source.width * scale).roundToInt().coerceAtLeast(1)
            val th = (source.height * scale).roundToInt().coerceAtLeast(1)
            runCatching { Bitmap.createScaledBitmap(source, tw, th, true) }.getOrNull() ?: return
        } else {
            source.copy(Bitmap.Config.ARGB_8888, false) ?: return
        }
        if (generation != gen) {
            generation = gen
            images.clear()
        }
        images[id] = stored
    }
}

internal data class DisplayBoardPlacement(val desktop: Rect, val rects: Map<String, Rect>)

/** Computes true relative arrangement and proportions for the All Displays board.
 * Uses OS-provided logical bounds (`bounds_width`/`bounds_height`) when available, and falls back
 * to resolving mixed Retina 2x pixel vs logical origin coordinates on legacy macOS hosts. */
internal object DisplayBoardLayout {
    fun resolve(displays: List<RemoteDisplayInfo>): DisplayBoardPlacement {
        if (displays.isEmpty()) return DisplayBoardPlacement(Rect.Zero, emptyMap())

        if (displays.all { it.bounds_width > 0 && it.bounds_height > 0 }) {
            return makePlacement(displays, displays.map {
                Rect(it.left.toFloat(), it.top.toFloat(), it.left.toFloat() + it.bounds_width, it.top.toFloat() + it.bounds_height)
            })
        }

        val raw = displays.map {
            Rect(it.left.toFloat(), it.top.toFloat(), it.left.toFloat() + it.width, it.top.toFloat() + it.height)
        }
        if (!hasSignificantOverlap(raw)) return makePlacement(displays, raw)

        val eligible = displays.indices.filter { maxOf(displays[it].width, displays[it].height) >= 1600 }
        var bestRects = raw
        var bestScore = score(raw, twoXCount = 0)

        if (eligible.size <= 8) {
            val combos = 1 shl eligible.size
            for (mask in 1 until combos) {
                val cand = raw.toMutableList()
                var twoX = 0
                for ((bit, idx) in eligible.withIndex()) {
                    if ((mask and (1 shl bit)) != 0) {
                        val d = displays[idx]
                        cand[idx] = Rect(d.left.toFloat(), d.top.toFloat(), d.left.toFloat() + d.width * 0.5f, d.top.toFloat() + d.height * 0.5f)
                        twoX++
                    }
                }
                val s = score(cand, twoX)
                if (isBetter(s, bestScore)) {
                    bestScore = s
                    bestRects = cand
                }
            }
        } else {
            val cand = raw.toMutableList()
            var twoX = 0
            for (idx in eligible) {
                val d = displays[idx]
                val trial = cand.toMutableList()
                trial[idx] = Rect(d.left.toFloat(), d.top.toFloat(), d.left.toFloat() + d.width * 0.5f, d.top.toFloat() + d.height * 0.5f)
                val s = score(trial, twoX + 1)
                if (isBetter(s, bestScore)) {
                    cand[idx] = trial[idx]
                    bestScore = s
                    bestRects = trial
                    twoX++
                }
            }
        }
        return makePlacement(displays, bestRects)
    }

    private fun makePlacement(displays: List<RemoteDisplayInfo>, rects: List<Rect>): DisplayBoardPlacement {
        val map = LinkedHashMap<String, Rect>(displays.size)
        var left = Float.POSITIVE_INFINITY
        var top = Float.POSITIVE_INFINITY
        var right = Float.NEGATIVE_INFINITY
        var bottom = Float.NEGATIVE_INFINITY
        for (i in displays.indices) {
            val r = rects[i]
            map[displays[i].id] = r
            left = minOf(left, r.left)
            top = minOf(top, r.top)
            right = maxOf(right, r.right)
            bottom = maxOf(bottom, r.bottom)
        }
        return DisplayBoardPlacement(Rect(left, top, right, bottom), map)
    }

    private fun overlapArea(a: Rect, b: Rect): Float {
        val ox = maxOf(0f, minOf(a.right, b.right) - maxOf(a.left, b.left))
        val oy = maxOf(0f, minOf(a.bottom, b.bottom) - maxOf(a.top, b.top))
        return ox * oy
    }

    private fun hasSignificantOverlap(rects: List<Rect>): Boolean {
        for (i in rects.indices) {
            for (j in i + 1 until rects.size) {
                val area = overlapArea(rects[i], rects[j])
                val smaller = minOf(rects[i].width * rects[i].height, rects[j].width * rects[j].height)
                if (smaller > 0f && area > smaller * 0.01f) return true
            }
        }
        return false
    }

    private data class Score(val overlap: Float, val touches: Int, val twoX: Int)

    private fun score(rects: List<Rect>, twoXCount: Int): Score {
        var totalOverlap = 0f
        var touches = 0
        for (i in rects.indices) {
            for (j in i + 1 until rects.size) {
                val a = rects[i]
                val b = rects[j]
                totalOverlap += overlapArea(a, b)
                val vOverlap = minOf(a.bottom, b.bottom) - maxOf(a.top, b.top)
                val hOverlap = minOf(a.right, b.right) - maxOf(a.left, b.left)
                if ((vOverlap > 0f && (kotlin.math.abs(a.right - b.left) <= 4f || kotlin.math.abs(b.right - a.left) <= 4f)) ||
                    (hOverlap > 0f && (kotlin.math.abs(a.bottom - b.top) <= 4f || kotlin.math.abs(b.bottom - a.top) <= 4f))
                ) {
                    touches++
                }
            }
        }
        return Score(totalOverlap, touches, twoXCount)
    }

    private fun isBetter(a: Score, b: Score): Boolean {
        if (kotlin.math.abs(a.overlap - b.overlap) > 1f) return a.overlap < b.overlap
        if (a.touches != b.touches) return a.touches > b.touches
        return a.twoX < b.twoX
    }
}

/** Moves between one display and the board of all displays. The picture on screen shrinks into its
 * place on the board, and the chosen one grows back out of it. */
internal class OverviewStage(val snapshot: CoreDisplaysSnapshotResp) {
    /** 0 is one picture in full size, 1 the board. */
    val progress = Animatable(0f)
    val fade = Animatable(1f)
    /** The display that grows. */
    var shown by mutableStateOf(snapshot.active_display_id)
        private set
    var leaving by mutableStateOf(false)
        private set

    suspend fun open() { progress.animateTo(1f, spring(dampingRatio = 0.92f, stiffness = 260f, visibilityThreshold = 0.001f)) }

    suspend fun close(display: String = snapshot.active_display_id) {
        if (leaving) return
        leaving = true
        shown = display
        progress.animateTo(0f, spring(dampingRatio = 1f, stiffness = 320f, visibilityThreshold = 0.001f))
    }

    /** After the computer sends the chosen display as the main picture. */
    suspend fun finish() { fade.animateTo(0f, tween(120)) }
}

/** [picture] is where a display lies in the stream below, in pixels of the same window. */
@Composable
internal fun DisplayOverview(
    stage: OverviewStage, generation: Long, primary: TextureView?, picture: (RemoteDisplayInfo) -> Rect,
    dismiss: () -> Unit, select: (RemoteDisplayInfo) -> Unit,
    landscape: Boolean = false, closeHotspot: Rect? = null
) {
    val snapshot = stage.snapshot
    val screens = remember(snapshot) { snapshot.visibleDisplays }
    val placement = remember(screens) { DisplayBoardLayout.resolve(screens) }
    val left = placement.desktop.left
    val top = placement.desktop.top
    val width = placement.desktop.width.coerceAtLeast(1f)
    val height = placement.desktop.height.coerceAtLeast(1f)
    var zoom by remember { mutableFloatStateOf(1f) }
    var pan by remember { mutableStateOf(Offset.Zero) }
    var windowAt by remember { mutableStateOf(Offset.Zero) }
    var boardAt by remember { mutableStateOf<Offset?>(null) }
    var fitBoundsDp by remember { mutableStateOf<Rect?>(null) }
    var closeCenterDp by remember { mutableStateOf<Offset?>(null) }
    val open = stage.progress
    val surface = MaterialTheme.colorScheme.surface
    val density = LocalDensity.current
    LaunchedEffect(stage) {
        runCatching { primary?.takeIf { it.isAvailable }?.bitmap }.getOrNull()?.let {
            OverviewSnapshotCache.store(generation, snapshot.active_display_id, it)
        }
        stage.open()
    }
    Box(Modifier.fillMaxSize().onGloballyPositioned { windowAt = it.positionInRoot() }
        .graphicsLayer { alpha = stage.fade.value }
        .drawBehind { drawRect(surface, alpha = open.value.coerceIn(0f, 1f)) }
        .pointerInput(Unit) { awaitPointerEventScope { while (true) awaitPointerEvent() } }) {
        Column(Modifier.fillMaxSize().displayCutoutPadding().navigationBarsPadding()) {
            Row(Modifier.fillMaxWidth().graphicsLayer { alpha = open.value.coerceIn(0f, 1f) }.padding(start = 18.dp, end = 8.dp),
                verticalAlignment = Alignment.CenterVertically) {
                Text(stringResource(R.string.mobile_all_displays), Modifier.weight(1f),
                    style = MaterialTheme.typography.titleMedium,
                    maxLines = 1, overflow = TextOverflow.Ellipsis)
                IconButton(
                    onClick = { zoom = 1f; pan = Offset.Zero },
                    modifier = Modifier.onGloballyPositioned { coords ->
                        val b = coords.boundsInRoot()
                        val origin = windowAt
                        val d = density.density.coerceAtLeast(0.1f)
                        fitBoundsDp = Rect(
                            (b.left - origin.x) / d,
                            (b.top - origin.y) / d,
                            (b.right - origin.x) / d,
                            (b.bottom - origin.y) / d
                        )
                    }
                ) {
                    Icon(Icons.Outlined.ZoomOutMap, stringResource(R.string.mobile_reset_zoom))
                }
                // Keep the visual X icon in the exact same position while an expanded overlay
                // in the root Box handles the enlarged close hit area cleanly.
                Box(
                    Modifier.size(48.dp).onGloballyPositioned { coords ->
                        val b = coords.boundsInRoot()
                        val origin = windowAt
                        val d = density.density.coerceAtLeast(0.1f)
                        closeCenterDp = Offset(
                            ((b.left + b.right) * 0.5f - origin.x) / d,
                            ((b.top + b.bottom) * 0.5f - origin.y) / d
                        )
                    },
                    contentAlignment = Alignment.Center
                ) {
                    Icon(Icons.Outlined.Close, stringResource(R.string.mobile_close_overview))
                }
            }
            val moving by remember(stage) { derivedStateOf { stage.leaving || open.value < 1f } }
            BoxWithConstraints(Modifier.weight(1f).fillMaxWidth().padding(8.dp)
                .onGloballyPositioned { boardAt = it.positionInRoot() }.then(if (moving) Modifier else Modifier.clipToBounds())) {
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
                val p = open.value
                val one = screens.firstOrNull { it.id == stage.shown }
                val at = boardAt
                var scale = zoom
                var move = pan
                if (p != 1f && one != null && at != null) {
                    val oneRect = placement.rects[one.id]
                    if (oneRect != null && oneRect.width > 0f) {
                        // Where the board has to be for this tile to lie exactly over the picture.
                        val goal = picture(one).translate(windowAt - at)
                        val full = goal.width / (oneRect.width * fit)
                        val tile = Offset((oneRect.left - left + oneRect.width / 2f - width / 2f) * fit,
                            (oneRect.top - top + oneRect.height / 2f - height / 2f) * fit)
                        val start = goal.center - center - tile * full
                        scale = full + (zoom - full) * p
                        move = start + (pan - start) * p
                    }
                }
                alpha = if (at == null) 0f else 1f
                scaleX = scale
                scaleY = scale
                translationX = move.x
                translationY = move.y
            }) {
                for (screen in screens) {
                    val screenRect = placement.rects[screen.id] ?: continue
                    key(screen.id) {
                        val active = screen.id == snapshot.active_display_id
                        val x = (w - width * fit) / 2 + (screenRect.left - left) * fit
                        val y = (h - height * fit) / 2 + (screenRect.top - top) * fit
                        val tileWidth = with(density) { (screenRect.width * fit).toDp() }
                        val tileHeight = with(density) { (screenRect.height * fit).toDp() }
                        val shown = stage.shown == screen.id
                        val tileShape = RoundedCornerShape(4.dp)
                        val activeShape = if (moving && shown) androidx.compose.ui.graphics.RectangleShape else tileShape
                        Box(Modifier.align(AbsoluteAlignment.TopLeft).absoluteOffset { IntOffset(x.roundToInt(), y.roundToInt()) }.zIndex(if (shown) 1f else 0f)
                            .graphicsLayer { alpha = if (shown) 1f else open.value.coerceIn(0f, 1f) }
                            .size(tileWidth, tileHeight)
                            .padding(if (moving && shown) 0.dp else 2.dp)
                            .clip(activeShape)
                            .background(if (moving && shown) Color.Transparent else MaterialTheme.colorScheme.surfaceVariant)
                            .clickable(enabled = !stage.leaving) { select(screen) }) {
                            if (active) PrimaryMonitor(primary, moving && shown)
                            else SecondaryMonitor(generation, screen.id)
                            // The outline and the name only belong to the board.
                            Box(Modifier.matchParentSize().graphicsLayer { alpha = open.value.coerceIn(0f, 1f) }
                                .border(if (active) 2.dp else 1.dp,
                                    if (active) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.outline, tileShape))
                            Text(screen.name.ifBlank { screen.id },
                                Modifier.align(Alignment.BottomStart).graphicsLayer { alpha = open.value.coerceIn(0f, 1f) }.background(Color.Black.copy(alpha = .65f))
                                    .padding(horizontal = 6.dp, vertical = 2.dp),
                                color = Color.White, style = MaterialTheme.typography.labelSmall,
                                maxLines = 1, overflow = TextOverflow.Ellipsis)
                        }
                    }
                }
            }
        }
        }
        if (!stage.leaving) {
            val fit = fitBoundsDp
            val cc = closeCenterDp
            if (cc != null) {
                val isRtl = androidx.compose.ui.platform.LocalLayoutDirection.current == androidx.compose.ui.unit.LayoutDirection.Rtl
                val hitLeft: Float
                val hitW: Float
                if (isRtl) {
                    val maxRight = fit?.left?.minus(4f) ?: Float.MAX_VALUE
                    val rawRight = (cc.x + 30f).coerceAtMost(maxRight)
                    hitLeft = (cc.x - 40f).coerceAtLeast(0f)
                    hitW = (rawRight - hitLeft).coerceAtLeast(48f)
                } else {
                    val minLeft = fit?.right?.plus(4f) ?: 0f
                    hitLeft = (cc.x - 30f).coerceAtLeast(minLeft)
                    hitW = (cc.x + 40f - hitLeft).coerceAtLeast(48f)
                }
                val hitTop = (cc.y - 30f).coerceAtLeast(0f)
                val hitH = 64f
                Box(
                    Modifier
                        .align(AbsoluteAlignment.TopLeft)
                        .absoluteOffset(x = hitLeft.dp, y = hitTop.dp)
                        .size(hitW.dp, hitH.dp)
                        .clickable(role = androidx.compose.ui.semantics.Role.Button, onClick = dismiss)
                )
            }
            if (landscape && closeHotspot != null) {
                var spotLeft = (closeHotspot.left - 8f).coerceAtLeast(0f)
                var spotTop = (closeHotspot.top - 8f).coerceAtLeast(0f)
                var spotRight = closeHotspot.right + 8f
                var spotBottom = closeHotspot.bottom + 8f
                if (fit != null && Rect(spotLeft, spotTop, spotRight, spotBottom).overlaps(fit)) {
                    if (closeHotspot.center.x >= fit.center.x && spotRight - (fit.right + 4f) >= 24f) {
                        spotLeft = fit.right + 4f
                    } else if (closeHotspot.center.x < fit.center.x && (fit.left - 4f) - spotLeft >= 24f) {
                        spotRight = fit.left - 4f
                    } else if (spotBottom - (fit.bottom + 4f) >= 24f) {
                        spotTop = fit.bottom + 4f
                    } else {
                        spotRight = spotLeft
                    }
                }
                if (spotRight - spotLeft >= 24f && spotBottom - spotTop >= 24f) {
                    Box(
                        Modifier
                            .align(AbsoluteAlignment.TopLeft)
                            .absoluteOffset(x = spotLeft.dp, y = spotTop.dp)
                            .size((spotRight - spotLeft).dp, (spotBottom - spotTop).dp)
                            .clickable(role = androidx.compose.ui.semantics.Role.Button, onClick = dismiss)
                    )
                }
            }
        }
    }
}

@Composable
private fun PrimaryMonitor(source: TextureView?, large: Boolean) {
    // Keep the original decoder and its session alive. Read only a tile-sized
    // texture, and only while the overview is on screen.
    var target by remember { mutableStateOf<ImageView?>(null) }
    AndroidView(factory = { ImageView(it).apply {
        scaleType = ImageView.ScaleType.FIT_XY
        // One sharp picture for the way from and to full size.
        runCatching { source?.takeIf { source.isAvailable }?.bitmap }.getOrNull()?.let { setImageBitmap(it) }
        target = this
    } }, modifier = Modifier.fillMaxSize().pictureFilter())
    LaunchedEffect(source, target, large) {
        val view = target ?: return@LaunchedEffect
        val texture = source ?: return@LaunchedEffect
        if (large) {
            runCatching { texture.takeIf { it.isAvailable }?.bitmap }.getOrNull()?.let { view.setImageBitmap(it) }
            return@LaunchedEffect
        }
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
    val cached = remember(generation, id) { OverviewSnapshotCache.get(generation, id) }
    var handle by remember(generation, id) { mutableStateOf<Long?>(null) }
    var viewRef by remember(generation, id) { mutableStateOf<TextureView?>(null) }
    DisposableEffect(generation, id) {
        val opened = NativeCore.monitorOpen(generation, id)
        handle = opened
        onDispose {
            runCatching { viewRef?.takeIf { it.isAvailable }?.bitmap }.getOrNull()?.let {
                OverviewSnapshotCache.store(generation, id, it)
            }
            if (opened != 0L) NativeCore.monitorClose(opened)
        }
    }
    val token = handle ?: return
    val decoder = remember(token) { MediaCodecVideoDecoder { NativeCore.monitorRefresh(token) } }
    var ready by remember(token) { mutableStateOf(false) }
    val videoAlpha by animateFloatAsState(
        targetValue = if (ready) 1f else 0f,
        animationSpec = tween(durationMillis = if (cached != null) 140 else 180),
        label = "monitor fade"
    )
    DisposableEffect(decoder) { onDispose { decoder.release() } }
    LaunchedEffect(token) {
        if (token == 0L) return@LaunchedEffect
        withContext(Dispatchers.IO) {
            decoder.beginSession(token)
            while (isActive && !decoder.failed) {
                if (!decoder.attached) { delay(16); continue }
                val started = SystemClock.elapsedRealtime()
                val packet = NativeCore.monitorNext(token)
                if (!isActive) break
                decoder.pump(packet, token)
                if (packet == null && SystemClock.elapsedRealtime() - started < 2L) delay(8)
            }
        }
    }
    Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
        if (cached != null && videoAlpha < 0.99f) {
            Image(
                bitmap = cached.asImageBitmap(),
                contentDescription = null,
                contentScale = ContentScale.Fit,
                modifier = Modifier.fillMaxSize()
            )
        }
        AndroidView(factory = { context -> TextureView(context).apply {
            isOpaque = false
            viewRef = this
            surfaceTextureListener = object : TextureView.SurfaceTextureListener {
                private var surface: Surface? = null
                override fun onSurfaceTextureAvailable(texture: SurfaceTexture, width: Int, height: Int) {
                    surface = Surface(texture).also { decoder.attachSurface(it) }
                }
                override fun onSurfaceTextureSizeChanged(texture: SurfaceTexture, width: Int, height: Int) = Unit
                override fun onSurfaceTextureUpdated(texture: SurfaceTexture) {
                    decoder.textureUpdated()
                    if (!ready && decoder.presented) {
                        ready = true
                        runCatching { bitmap }.getOrNull()?.let {
                            OverviewSnapshotCache.store(generation, id, it)
                        }
                    }
                }
                override fun onSurfaceTextureDestroyed(texture: SurfaceTexture): Boolean {
                    runCatching { bitmap }.getOrNull()?.let {
                        OverviewSnapshotCache.store(generation, id, it)
                    }
                    decoder.detachSurface()
                    surface?.release()
                    surface = null
                    return true
                }
            }
        } }, modifier = Modifier.fillMaxSize().graphicsLayer { alpha = videoAlpha }.pictureFilter())
    }
}
