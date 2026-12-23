package com.fastdesk.mobile

import androidx.compose.ui.geometry.Rect

/** Places the five controls beside a running desktop, never over it. They are a row at the
 * bottom in portrait and a column at the left in landscape, in the same order. Everything is
 * in dp from the top left of the stream. The iOS app uses the same numbers.
 *
 * [housing] is the depth of a camera on the left edge, [bottom] the gesture indicator. */
internal class DockLayout(
    width: Float, height: Float, landscape: Boolean, housing: Float = 0f, bottom: Float = 0f,
    mouseKey: Boolean = false, folded: Boolean = false, typing: Boolean = false
) {
    /** The row or column of buttons. Null while typing or folded away. */
    val bar: Rect?
    /** The left mouse key under the column. */
    val leftKey: Rect?
    /** Folds the column away and brings it back. Landscape only. */
    val fold: Rect?
    /** The rest of the window, for the picture and the pad. */
    val canvas: Rect
    /** The area a panel may use. It rests against the bar. */
    val panel: Rect

    init {
        val w = width.coerceAtLeast(1f)
        val h = height.coerceAtLeast(1f)
        val all = Rect(0f, 0f, w, h)
        when {
            typing -> {
                bar = null
                leftKey = null
                fold = null
                canvas = all
                panel = all
            }
            !landscape -> {
                // The buttons may reach into the margin around the gesture indicator, not over it.
                val y = (h - maxOf(GAP, bottom - 10f) - THICKNESS).coerceAtLeast(1f)
                val span = minOf(w - 24f, 400f).coerceAtLeast(1f)
                val wide = minOf(w - 24f, 420f).coerceAtLeast(1f)
                bar = Rect((w - span) / 2, y, (w + span) / 2, y + THICKNESS)
                leftKey = null
                fold = null
                canvas = Rect(0f, 0f, w, (y - GAP).coerceAtLeast(1f))
                panel = Rect((w - wide) / 2, 12f, (w + wide) / 2, (y - GAP).coerceAtLeast(13f))
            }
            folded -> {
                // Below a camera, above the corner where Windows keeps its Start button.
                val y = minOf(h - 48f, h * 0.78f - 24f)
                bar = null
                leftKey = null
                fold = Rect(0f, y, 48f, y + 48f)
                canvas = all
                panel = all
            }
            else -> {
                // The column, the mouse key and the fold button stand together in the middle of the edge.
                val foldHeight = if (h < 400f) 44f else 48f
                val x = maxOf(GAP, housing)
                val room = (h - GAP - 4f - foldHeight - GAP).coerceAtLeast(1f)
                val hasKey = mouseKey && room >= 228f + GAP + 60f
                val column = if (hasKey) minOf(258f, room - GAP - 60f) else minOf(288f, room)
                val key = if (hasKey) minOf(120f, room - column - GAP) else 0f
                val group = column + if (hasKey) GAP + key else 0f
                val y = maxOf(GAP, minOf((h - group) / 2, GAP + room - group))
                bar = Rect(x, y, x + THICKNESS, y + column)
                leftKey = if (hasKey) Rect(x, bar.bottom + GAP, x + THICKNESS, bar.bottom + GAP + key) else null
                fold = Rect(x, y + group + 4f, x + THICKNESS, y + group + 4f + foldHeight)
                val left = minOf(bar.right + GAP, w - 1f)
                canvas = Rect(left, 0f, w, h)
                panel = Rect(left, 12f, left + minOf(w - left - 12f, 420f).coerceAtLeast(1f), (h - 12f).coerceAtLeast(13f))
            }
        }
    }

    companion object {
        const val THICKNESS = 56f
        const val GAP = 8f
    }
}
