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

/** All distances are dp. Compare the fitted desktop at 1x, never the
 * current zoom, so a pinch cannot move the trackpad between edges. */
internal class TrackpadLayout(
    width: Float, height: Float, videoWidth: Int, videoHeight: Int, zoom: Float, enabled: Boolean
) {
    val right: Float
    val bottom: Float
    val maxVideoWidth: Float
    val maxVideoHeight: Float
    val visible get() = right > 0 || bottom > 0

    init {
        val w = width.coerceAtLeast(1f)
        val h = height.coerceAtLeast(1f)
        val minimumHeight = if (h > w) minOf(360f, h * 0.39f) else minOf(120f, h * 0.30f)
        // Three 48dp targets plus scroll strip, spacing and outer insets.
        val minimumWidth = 252f
        val aspect = videoWidth.toFloat() / videoHeight.coerceAtLeast(1)
        val below = minOf(w, (h - minimumHeight) * aspect)
        val beside = minOf(w - minimumWidth, h * aspect)
        when {
            !enabled || h < 230f || w <= 1f || aspect <= 0f -> {
                right = 0f
                bottom = 0f
                maxVideoWidth = w
                maxVideoHeight = h
            }
            w > h && beside > below -> {
                right = maxOf(minimumWidth, w - beside * zoom.coerceAtLeast(1f))
                bottom = 0f
                maxVideoWidth = w - minimumWidth
                maxVideoHeight = h
            }
            else -> {
                right = 0f
                bottom = maxOf(minimumHeight, h - w * zoom.coerceAtLeast(1f) / aspect)
                maxVideoWidth = w
                maxVideoHeight = h - minimumHeight
            }
        }
    }
}
