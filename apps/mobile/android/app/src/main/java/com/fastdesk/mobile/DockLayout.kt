package com.fastdesk.mobile

import androidx.compose.ui.geometry.Rect

/** Places the five controls for a running desktop: a bottom row in portrait, and a
 * floating top-left horizontal bar (folding into a draggable orb) in landscape with the
 * left mouse key preserved in the bottom-left area. Everything is in dp from the top left
 * of the stream. The iOS app uses the same numbers.
 *
 * [housing] is the depth of a camera on the left edge, [bottom] the gesture indicator. */
internal class DockLayout(
    width: Float, height: Float, landscape: Boolean, housing: Float = 0f, bottom: Float = 0f,
    mouseKey: Boolean = false, folded: Boolean = false, typing: Boolean = false
) {
    /** The horizontal row of five buttons. Null while typing or folded into the orb. */
    val bar: Rect?
    /** The left mouse key in the bottom-left area in landscape. */
    val leftKey: Rect?
    /** Collapse button next to the top-left bar when expanded, or default top-left orb frame when folded. Landscape only. */
    val fold: Rect?
    /** The desktop canvas area (stays constant whether the landscape bar is expanded or folded). */
    val canvas: Rect
    /** The area a panel may use. Rests above the bar in portrait and below the top-left bar in landscape. */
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
            else -> {
                val x = maxOf(GAP, housing)
                val topY = 10f
                val barH = LANDSCAPE_BAR_HEIGHT
                val orb = ORB_SIZE
                val bottomMargin = maxOf(GAP, bottom - 10f)
                val availForKey = (h - (topY + barH + GAP) - bottomMargin).coerceAtLeast(0f)
                val hasKey = mouseKey && availForKey >= 56f
                val keyHeight = if (hasKey) minOf(120f, availForKey) else 0f
                leftKey = if (hasKey) {
                    val keyTop = h - bottomMargin - keyHeight
                    Rect(x, keyTop, x + THICKNESS, keyTop + keyHeight)
                } else null
                val canvasLeft = if (hasKey) minOf(x + THICKNESS + GAP, w - 1f) else 0f
                canvas = Rect(canvasLeft, 0f, w, h)

                val panelY = topY + barH + GAP
                val panelX = maxOf(x, canvasLeft)
                panel = Rect(
                    panelX,
                    panelY,
                    panelX + minOf(w - panelX - 12f, 420f).coerceAtLeast(1f),
                    (h - 12f).coerceAtLeast(panelY + 1f)
                )

                if (folded) {
                    bar = null
                    fold = Rect(x, topY, x + orb, topY + orb)
                } else {
                    val collapseGap = 6f
                    val maxBarW = (w - x - collapseGap - orb - GAP).coerceAtLeast(1f)
                    val barW = minOf(maxBarW, 268f)
                    bar = Rect(x, topY, x + barW, topY + barH)
                    val foldTop = topY + (barH - orb) / 2f
                    fold = Rect(x + barW + collapseGap, foldTop, x + barW + collapseGap + orb, foldTop + orb)
                }
            }
        }
    }

    companion object {
        const val THICKNESS = 56f
        const val LANDSCAPE_BAR_HEIGHT = 48f
        const val ORB_SIZE = 44f
        const val GAP = 8f
    }
}
