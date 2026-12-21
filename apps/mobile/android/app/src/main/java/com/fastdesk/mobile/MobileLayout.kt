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
