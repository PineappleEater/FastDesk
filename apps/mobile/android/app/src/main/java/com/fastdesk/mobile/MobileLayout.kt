package com.fastdesk.mobile

import androidx.compose.ui.geometry.Rect
import kotlin.math.abs

/** Dimensions in dp of the available device list, after navigation and system bars. */
internal data class MobileLayout(
    val width: Int, val height: Int, val oneOnlineDevice: Boolean, val largeText: Boolean
) {
    val short = height < 490
    val contentWidth = when {
        oneOnlineDevice -> minOf(720, width)
        else -> minOf(1440, width)
    }
    val previewHeight = if (short) (height - if (largeText) 218 else 150).coerceAtLeast(124)
        else (height * 0.62).toInt().coerceAtLeast(250)
    val columns = when {
        oneOnlineDevice -> 1
        else -> ((contentWidth - 20) / (if (largeText) 492 else 344)).coerceIn(1, 4)
    }
}

/** The trackpad is inside the video and input view, so a drag can continue across its boundary.
 * The buttons are outside, see [DockLayout]. Read orientation before applying the IME inset. */
internal class TrackpadLayout(
    width: Float, height: Float, videoWidth: Int, videoHeight: Int, zoom: Float,
    enabled: Boolean, landscape: Boolean, typing: Boolean = false
) {
    private val keysShown = !landscape && !typing
    val right: Float
    val bottom: Float
    val maxVideoWidth: Float
    val maxVideoHeight: Float
    val visible get() = right > 0 || bottom > 0

    init {
        val w = width.coerceAtLeast(1f)
        val h = height.coerceAtLeast(1f)
        val aspect = videoWidth.toFloat() / videoHeight.coerceAtLeast(1)
        when {
            !enabled || h < (if (landscape) 116f else 230f) || w <= 1f || aspect <= 0f -> {
                right = 0f
                bottom = 0f
                maxVideoWidth = w
                maxVideoHeight = h
            }
            landscape -> {
                val minimum = minOf(180f, w * 0.4f)
                right = if (typing) minimum else maxOf(minimum, w - h * aspect * zoom.coerceAtLeast(1f))
                bottom = 0f
                maxVideoWidth = w - minimum
                maxVideoHeight = h
            }
            else -> {
                // One thumb's reach. The rest stays with the picture, whose empty
                // border is room for a second hand to zoom.
                right = 0f
                bottom = minOf(260f, h * 0.34f)
                maxVideoWidth = w
                maxVideoHeight = h - bottom
            }
        }
    }

    /** Height of the portrait pad with its two mouse keys. */
    val surface = (bottom - DockLayout.GAP).coerceAtLeast(0f)

    /** Zero while typing and while the window is too short for keys. */
    val keys = if (!keysShown || surface < 150f) 0f else (surface * 0.22f).coerceIn(44f, 56f)

    /** Beside the pad and its strip. */
    val margin = if (right > 0f) DockLayout.GAP else 12f

    /** What lies at this point of a view of this size, apart from the picture and the open pad. */
    fun place(x: Float, y: Float, width: Float, height: Float): PadPlace? {
        if (!visible || (x < width - right && y < height - bottom)) return null
        val end = width - margin - STRIP
        if (x >= end - DockLayout.GAP / 2) {
            val inset = if (right > 0f) DockLayout.GAP + stripInset(height) else 0f
            return PadPlace.STRIP.takeIf { y in inset..height - inset }
        }
        if (keys == 0f || y < height - keys) return null
        return if (x < (margin + end - DockLayout.GAP) / 2) PadPlace.LEFT_KEY else PadPlace.RIGHT_KEY
    }

    companion object {
        const val STRIP = 48f
        /** The strip in landscape ends this far from the pad's upper and lower end. */
        fun stripInset(height: Float) = minOf(68f, (height - 64f).coerceAtLeast(0f) / 2)
    }
}

/** What a finger landed on, when that is not simply the picture or the pad. */
internal enum class PadPlace(val code: Int) { LEFT_KEY(1), RIGHT_KEY(2), STRIP(3) }

internal data class DesktopSize(val width: Int, val height: Int) {
    companion object {
        /** Use the stable picture area, before zoom and keyboard insets. The quality preset
         * supplies a pixel budget, not a fixed orientation. */
        fun matching(w: Float, h: Float, landscape: Boolean, separate: Boolean, limit: Int): DesktopSize? {
            if (w <= 1 || h <= 1) return null
            val pad = TrackpadLayout(w, h, 1, 1, 1f, separate, landscape)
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
        return TypingViewport(scale, centered(pointerX, w, videoW * fit * scale),
            centered(pointerY, h, videoH * fit * scale))
    }

    companion object {
        /** The pan that brings a point to the middle, as far as the picture reaches the border. */
        private fun centered(point: Float, span: Float, image: Float): Float {
            val bound = ((image - span) / 2f).coerceAtLeast(0f)
            return ((0.5f - point) * image).coerceIn(-bound, bound)
        }

        /** How far from the middle a point gets before the picture moves to keep it in view, as a part
         * of the view. */
        private const val ROOM = .3f

        /** How close the mouse gets to the border of the view, in dp. At the edge of the desktop an empty
         * strip then appears beside the picture. Without it the mouse would end where nobody sees it. */
        private const val MARGIN = 72f

        fun margin(span: Float, density: Float) = minOf(MARGIN * density, span * .2f)

        /** Where to move the picture after the pointer or the caret moved. Null while it is well in
         * view, so the picture rests while someone types or moves the pointer a little. The mouse gets
         * its margin with [density], the caret needs none. */
        fun following(pointX: Float, pointY: Float, w: Float, h: Float, imageW: Float, imageH: Float,
                      panX: Float, panY: Float, density: Float = 0f): Pair<Float, Float>? {
            // Only as far as needed: the picture then follows a moving mouse evenly instead of in leaps.
            fun moved(point: Float, image: Float, pan: Float, span: Float): Float {
                val at = (point - 0.5f) * image + pan
                val near = at.coerceIn(-span * ROOM, span * ROOM)
                val bound = ((image - span) / 2f + margin(span, density)).coerceAtLeast(0f)
                return if (at == near) pan else (pan + near - at).coerceIn(-bound, bound)
            }
            val x = moved(pointX, imageW, panX, w)
            val y = moved(pointY, imageH, panY, h)
            return if (abs(x - panX) < 0.01f && abs(y - panY) < 0.01f) null else x to y
        }

        /** Where the picture belongs next when it always follows. At home the mouse is as far across
         * the view, inside its margins, as it is across the desktop. So the picture never has to catch
         * up. Two fingers may have put it elsewhere. That fades as the mouse moves
         * on, slower than the mouse itself, which therefore never seems to turn back. */
        fun carried(oldX: Float, oldY: Float, x: Float, y: Float, w: Float, h: Float, imageW: Float, imageH: Float,
                    panX: Float, panY: Float, density: Float): Pair<Float, Float> {
            fun axis(old: Float, point: Float, image: Float, pan: Float, span: Float): Float {
                // How far the picture moves while the mouse crosses the desktop.
                val way = (image - span + 2 * margin(span, density)).coerceAtLeast(0f)
                val home = (0.5f - point) * way
                val away = pan - (0.5f - old) * way
                val step = abs(point - old) * (image - way) * 0.5f
                if (abs(away) <= step) return home
                val next = home + if (away > 0) away - step else away + step
                // It must not leave the view meanwhile.
                val at = (point - 0.5f) * image + next
                return next + at.coerceIn(-span * 0.46f, span * 0.46f) - at
            }
            return axis(oldX, x, imageW, panX, w) to axis(oldY, y, imageH, panY, h)
        }
    }
}

/** The colors along the top edge of the picture, from [left] to [right] in pixels. They go on behind
 * the camera, where the picture itself must not: the desktop would lose its topmost buttons there.
 * [gap] is what the picture leaves free below the top of the view, less than a pixel or two. */
internal data class PictureTop(val left: Float, val right: Float, val gap: Float, val colors: List<Int>) {
    /** The part of the picture at the top of the view, as shares of its width and height. */
    data class Place(val left: Float, val right: Float, val gap: Float, val from: Float, val to: Float, val row: Float)

    companion object {
        const val PARTS = 16

        /** Null while the picture does not reach the top of the view. [picture] lies in the view, which is
         * [width] wide. The size of a desktop is a multiple of 8, so the picture can miss the top by [near]. */
        fun place(picture: Rect, width: Float, near: Float): Place? {
            val left = maxOf(0f, picture.left)
            val right = minOf(width, picture.right)
            if (right - left < 1f || picture.top >= near || picture.bottom <= 2f) return null
            return Place(left, right, maxOf(0f, picture.top), (left - picture.left) / picture.width, (right - picture.left) / picture.width,
                maxOf(0f, -picture.top) / picture.height)
        }

        /** The mean of each part of a row of colors. */
        fun means(row: IntArray): List<Int> = if (row.isEmpty()) emptyList() else List(PARTS) { part ->
            val from = minOf(row.size - 1, part * row.size / PARTS)
            val to = maxOf(from + 1, (part + 1) * row.size / PARTS)
            fun mean(shift: Int) = (from until to).sumOf { row[it] shr shift and 0xff } / (to - from)
            0xff shl 24 or (mean(16) shl 16) or (mean(8) shl 8) or mean(0)
        }
    }
}
