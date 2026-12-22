package com.fastdesk.mobile

import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect

/** Dimensions in dp of the available device list, after navigation and system bars. */
internal data class MobileLayout(
    val width: Int, val height: Int, val oneOnlineDevice: Boolean, val largeText: Boolean
) {
    val split = oneOnlineDevice && !largeText && width >= 720 && width >= height * 1.2
    val short = height < 490
    val contentWidth = when {
        split -> minOf(1280, width)
        oneOnlineDevice -> minOf(720, width)
        else -> minOf(1440, width)
    }
    val previewHeight = if (short) (height - if (split) 80 else if (largeText) 218 else 150).coerceAtLeast(124)
        else (height * 0.62).toInt().coerceAtLeast(250)
    val columns = when {
        split -> 2
        oneOnlineDevice -> 1
        else -> ((contentWidth - 20) / (if (largeText) 492 else 344)).coerceIn(1, 4)
    }
}

/** Coordinates relative to the shared input view. The leading button rail
 * sits outside that view. Read orientation before applying the IME inset. */
internal class TrackpadLayout(
    width: Float, height: Float, videoWidth: Int, videoHeight: Int, zoom: Float,
    enabled: Boolean, landscape: Boolean, typing: Boolean = false
) {
    val right: Float
    val bottom: Float
    val maxVideoWidth: Float
    val maxVideoHeight: Float
    val visible get() = right > 0 || bottom > 0

    init {
        val w = width.coerceAtLeast(1f)
        val h = height.coerceAtLeast(1f)
        val aspect = videoWidth.toFloat() / videoHeight.coerceAtLeast(1)
        val minHeight = if (landscape) 124f else 230f
        when {
            !enabled || h < minHeight || w <= 1f || aspect <= 0f -> {
                right = 0f
                bottom = 0f
                maxVideoWidth = w
                maxVideoHeight = h
            }
            landscape -> {
                // Preserve the previous 252dp combined budget, including
                // the 64dp rail. The narrow strip stays a separate target.
                val minimum = minOf(188f, w * 0.4f)
                right = if (typing) minimum else maxOf(minimum, w - h * aspect * zoom.coerceAtLeast(1f))
                bottom = 0f
                maxVideoWidth = w - minimum
                maxVideoHeight = h
            }
            else -> {
                // One thumb's reach. The rest stays with the picture, whose empty
                // border is room for a second hand to zoom.
                right = 0f
                bottom = minOf(340f, h * 0.37f)
                maxVideoWidth = w
                maxVideoHeight = h - bottom
            }
        }
    }
}

/** The controls over a running desktop, in dp from the top left of the stream.
 * [rail] is the left edge of the landscape button rail, clear of a camera. */
internal class StreamControls(
    private val width: Float, private val height: Float, private val landscape: Boolean, typing: Boolean,
    mode: TouchControlMode, private val pad: TrackpadLayout, private val topBar: Boolean, private val rail: Float
) {
    private val below = pad.visible && !landscape
    /** The portrait pad and its two mouse keys, above the button row. */
    val surfaceTop = height - pad.bottom + GAP
    val surfaceHeight = if (below) (pad.bottom - LIFT - BUTTON - 2 * GAP).coerceAtLeast(0f) else 0f
    val keyHeight = when {
        typing || mode == TouchControlMode.DIRECT_TOUCH -> 0f
        below -> if (surfaceHeight < 150f) 0f else (surfaceHeight * 0.22f).coerceIn(44f, 56f)
        // Leave the middle of the edge to the camera and the keyboard button above the key.
        landscape && height >= SPLIT_RAIL -> (height / 2 - 140f).coerceIn(60f, 120f)
        else -> 0f
    }
    val leftKey: Rect = when {
        keyHeight == 0f -> Rect.Zero
        below -> Rect(12f, surfaceTop + surfaceHeight - keyHeight, (width - 56f) / 2, surfaceTop + surfaceHeight)
        else -> Rect(rail + 6f, height - 12f - keyHeight, rail + 58f, height - 12f)
    }
    val rightKey: Rect = if (keyHeight == 0f || !below) Rect.Zero
        else Rect(leftKey.right, leftKey.top, width - 68f, leftKey.bottom)

    val display = Offset(width - 10f - BUTTON / 2,
        (if (landscape) 20f else 12f) + BUTTON / 2 + if (topBar && !landscape) 56f else 0f)
    private val left = 10f + BUTTON / 2 + if (landscape) rail + 64f else 0f
    private val top = (if (landscape) 20f else 12f) + BUTTON / 2
    /** Allowed centers of the shortcut. */
    val travel = Rect(left, top, maxOf(left, width - 10f - BUTTON / 2), maxOf(top, height - top))
    /** The free end of the button row. */
    val slot = if (below) Offset(width - 36f, height - LIFT - BUTTON / 2) else null
    val others: List<Rect> = buildList {
        add(Rect(display, BUTTON / 2))
        if (topBar && !landscape) add(Rect(0f, 0f, width, 56f))
        when {
            below -> {
                add(Rect(16f, height - LIFT - BUTTON, 172f, height - LIFT))
                add(Rect(width - 60f, surfaceTop, width - 12f, surfaceTop + surfaceHeight))
                if (keyHeight > 0f) add(Rect(12f, leftKey.top, width - 68f, leftKey.bottom))
            }
            pad.visible -> {
                val inset = GAP + minOf(68f, (height - 64f).coerceAtLeast(0f) / 2)
                add(Rect(width - 58f, inset, width - 10f, maxOf(inset, height - inset)))
            }
            !landscape -> add(Rect(12f, height - LIFT - BUTTON, 60f, height - LIFT))
        }
    }

    /** The nearest free place at an edge. The other controls keep theirs. */
    fun rest(near: Offset): Offset {
        val reach = BUTTON / 2 + GAP
        val blocked = others.map { it.inflate(reach) }
        val y = near.y.coerceIn(travel.top, travel.bottom)
        val heights = listOf(y) + blocked.flatMap { listOf(it.top, it.bottom) }.filter { it in travel.top..travel.bottom }
        val edges = listOf(travel.right, travel.left).flatMap { x -> heights.map { Offset(x, it) } }.filter { p ->
            blocked.none { p.x > it.left && p.x < it.right && p.y > it.top && p.y < it.bottom }
        }
        return (listOfNotNull(slot) + edges).minByOrNull { (it - near).getDistanceSquared() } ?: Offset(travel.right, y)
    }

    companion object {
        const val BUTTON = 48f
        const val LIFT = 10f
        const val GAP = 8f
        const val SPLIT_RAIL = 344f
    }
}

internal data class DesktopSize(val width: Int, val height: Int) {
    companion object {
        // Use the maximum video area before keyboard, pinch and transient insets.
        fun matching(w: Float, h: Float, separate: Boolean, limit: Int): DesktopSize? {
            val wide = w > h
            val inputWidth = w - if (wide && separate) 64f else 0f
            if (inputWidth <= 1 || h <= 1) return null
            val pad = TrackpadLayout(inputWidth, h, 1, 1, 1f, separate, wide)
            val scale = limit / maxOf(pad.maxVideoWidth, pad.maxVideoHeight)
            fun aligned(length: Float) = (length * scale / 8f + 0.5f).toInt() * 8
            return DesktopSize(maxOf(640, aligned(pad.maxVideoWidth)), maxOf(480, aligned(pad.maxVideoHeight)))
        }
    }
}

internal data class TypingViewport(val zoom: Float, val x: Float, val y: Float) {
    fun focused(w: Float, h: Float, videoW: Int, videoH: Int, originalFit: Float,
                pointerX: Float, pointerY: Float): TypingViewport {
        if (w <= 1 || h <= 1 || videoW <= 0 || videoH <= 0) return this
        val fit = minOf(w / videoW, h / videoH)
        val scale = (originalFit / fit * maxOf(1.5f, zoom)).coerceIn(1.5f, 5f)
        fun pan(point: Float, span: Float, image: Float): Float {
            val bound = ((image - span) / 2f).coerceAtLeast(0f)
            return ((0.5f - point) * image).coerceIn(-bound, bound)
        }
        return TypingViewport(scale, pan(pointerX, w, videoW * fit * scale),
            pan(pointerY, h, videoH * fit * scale))
    }
}
