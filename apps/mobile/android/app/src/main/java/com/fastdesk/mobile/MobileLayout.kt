package com.fastdesk.mobile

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
                val minimum = minOf(360f, h * 0.39f)
                right = 0f
                bottom = if (typing) minimum else maxOf(minimum, h - w * zoom.coerceAtLeast(1f) / aspect)
                maxVideoWidth = w
                maxVideoHeight = h - minimum
            }
        }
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
