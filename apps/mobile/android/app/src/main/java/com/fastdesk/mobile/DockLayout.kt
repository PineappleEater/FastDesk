package com.fastdesk.mobile

import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect

/** Places the five controls for a running desktop: a horizontal bottom row in portrait, and in
 * landscape an unfixed top-to-bottom floating bar (folding into a freely draggable orb that can
 * rest at the screen edge on the camera/island side while dodging the cutout) alongside symmetric
 * OLED black bezels for curved-screen clearance, invisible left-key click zone, and full-trackpad
 * right-edge scroll zone. Everything is in dp from the top left of the stream. Matches iOS. */
internal class DockLayout(
    width: Float,
    height: Float,
    landscape: Boolean,
    housingLeft: Float = 0f,
    bottom: Float = 0f,
    mouseKey: Boolean = false,
    folded: Boolean = false,
    typing: Boolean = false,
    housingRight: Float = 0f,
    cutoutTop: Float? = null,
    cutoutBottom: Float? = null,
    rightScrollBezel: Boolean = false,
    orbXFraction: Float? = null,
    orbYFraction: Float? = null,
    top: Float = 0f,
    showAllDisplays: Boolean = false,
    avoidTopTrailing: Boolean = false
) {
    /** The five-button strip: horizontal in portrait, vertical (top-to-bottom) in landscape. */
    val bar: Rect?
    /** Landscape upper half of the left bezel acting as an invisible tactile left mouse button. */
    val leftKey: Rect?
    /** Landscape lower half of the left bezel acting as an invisible tactile right mouse button. */
    val rightKey: Rect?
    /** Landscape full right black bezel acting as an invisible scroll strip in full-trackpad mode. */
    val rightScroll: Rect?
    /** Collapse button above [bar] when expanded, or resolved orb frame when folded. Landscape only. */
    val fold: Rect?
    /** Convenient corner button opening the All Displays overview when multiple displays are enabled. */
    val allDisplays: Rect?
    /** Left and right black bezel widths (constant across [folded] and orb positions). */
    val leftBezel: Float
    val rightBezel: Float
    /** The desktop canvas area (stays constant whether folded or wherever the orb rests). */
    val canvas: Rect
    /** The area a panel may use. Above [bar] in portrait; beside the expanded vertical bar in landscape. */
    val panel: Rect
    /** Camera / Dynamic Island / notch exclusion rect in landscape, if present. */
    val cutoutRect: Rect?

    init {
        val w = width.coerceAtLeast(1f)
        val h = height.coerceAtLeast(1f)
        val all = Rect(0f, 0f, w, h)
        when {
            typing -> {
                bar = null
                leftKey = null
                rightKey = null
                rightScroll = null
                fold = null
                allDisplays = null
                leftBezel = 0f
                rightBezel = 0f
                canvas = all
                panel = all
                cutoutRect = null
            }
            !landscape -> {
                // The buttons may reach into the margin around the gesture indicator, not over it.
                val y = (h - maxOf(GAP, bottom - 10f) - THICKNESS).coerceAtLeast(1f)
                val span = minOf(w - 24f, 400f).coerceAtLeast(1f)
                val wide = minOf(w - 24f, 420f).coerceAtLeast(1f)
                bar = Rect((w - span) / 2f, y, (w + span) / 2f, y + THICKNESS)
                leftKey = null
                rightKey = null
                rightScroll = null
                fold = null
                leftBezel = 0f
                rightBezel = 0f
                canvas = Rect(0f, 0f, w, (y - GAP).coerceAtLeast(1f))
                panel = Rect((w - wide) / 2f, 12f, (w + wide) / 2f, (y - GAP).coerceAtLeast(13f))
                cutoutRect = null
                allDisplays = if (showAllDisplays) {
                    val topY = maxOf(top, 8f) + 6f
                    val x = maxOf(10f, w - 10f - ORB_SIZE - (if (avoidTopTrailing) 44f else 0f))
                    Rect(x, topY, x + ORB_SIZE, topY + ORB_SIZE)
                } else {
                    null
                }
            }
            else -> {
                val cutoutDepth = maxOf(housingLeft, housingRight)
                val isTablet = minOf(w, h) >= 560f
                val baseBezel = when {
                    isTablet -> 44f
                    w < 700f -> 40f
                    else -> 48f
                }
                val symmetricBezel = minOf(maxOf(cutoutDepth, baseBezel), w * 0.14f)
                val lb: Float
                val rb: Float
                when {
                    rightScrollBezel -> {
                        lb = symmetricBezel
                        rb = symmetricBezel
                    }
                    mouseKey -> {
                        lb = symmetricBezel
                        rb = housingRight
                    }
                    else -> {
                        lb = housingLeft
                        rb = housingRight
                    }
                }
                leftBezel = lb
                rightBezel = rb
                canvas = Rect(lb, 0f, maxOf(lb + 1f, w - rb), h)
                leftKey = if (mouseKey && lb >= 1f) Rect(0f, 0f, lb, h * 0.5f) else null
                rightKey = if (mouseKey && lb >= 1f) Rect(0f, h * 0.5f, lb, h) else null
                rightScroll = if (rightScrollBezel && rb >= 1f) Rect((w - rb).coerceAtLeast(0f), 0f, w, h) else null

                val cutout = cutoutExclusion(w, h, housingLeft, housingRight, cutoutTop, cutoutBottom)
                cutoutRect = cutout

                val bottomPad = if (bottom > 0f) 10f else 8f
                val usableH = (h - TOP_PAD - bottomPad - ORB_SIZE - COLLAPSE_GAP).coerceAtLeast(1f)
                val preferredBarH = (h * 0.56f).coerceIn(220f, 248f)
                val barH = if (usableH >= 220f) minOf(preferredBarH, usableH) else maxOf(160f, usableH)
                val totalH = ORB_SIZE + COLLAPSE_GAP + barH

                val bounds = orbBounds(w, h, bottom)
                val rawOrbX: Float
                val rawOrbY: Float
                if (orbXFraction != null && orbYFraction != null) {
                    rawOrbX = bounds.minX + (bounds.maxX - bounds.minX) * orbXFraction.coerceIn(0f, 1f)
                    rawOrbY = bounds.minY + (bounds.maxY - bounds.minY) * orbYFraction.coerceIn(0f, 1f)
                } else {
                    rawOrbX = if (lb >= ORB_SIZE + 4f) (lb - ORB_SIZE) * 0.5f else EDGE_PAD
                    val centeredTop = maxOf(bounds.minY, (h - totalH) * 0.5f)
                    rawOrbY = if (cutout != null && cutout.left < w * 0.5f) {
                        maxOf(bounds.minY, minOf(centeredTop, cutout.top - 8f - ORB_SIZE))
                    } else {
                        minOf(centeredTop, maxOf(bounds.minY, h * 0.5f - ORB_SIZE - 10f))
                    }
                }
                val orbOrigin = resolveOrbOrigin(rawOrbX, rawOrbY, w, h, bottom, cutout)
                val foldFrame = Rect(orbOrigin.x, orbOrigin.y, orbOrigin.x + ORB_SIZE, orbOrigin.y + ORB_SIZE)

                // Keep `fold` strictly stationary at the orb position; open `bar` straight below, straight
                // above, or immediately beside it (only shifting past a hardware cutout, never away from a bezel).
                val minBarX = EDGE_PAD
                val maxBarX = maxOf(minBarX, w - EDGE_PAD - LANDSCAPE_BAR_WIDTH)
                val alignedX = (foldFrame.center.x - LANDSCAPE_BAR_WIDTH * 0.5f).coerceIn(minBarX, maxBarX)
                val belowY = foldFrame.bottom + COLLAPSE_GAP
                val aboveY = foldFrame.top - COLLAPSE_GAP - barH
                val belowRect = Rect(alignedX, belowY, alignedX + LANDSCAPE_BAR_WIDTH, belowY + barH)
                val aboveRect = Rect(alignedX, aboveY, alignedX + LANDSCAPE_BAR_WIDTH, aboveY + barH)
                fun clearsCutout(rect: Rect) = cutout == null || !rect.overlaps(cutout)

                val barFrame = when {
                    belowY + barH <= h - bottomPad && clearsCutout(belowRect) -> belowRect
                    aboveY >= TOP_PAD && clearsCutout(aboveRect) -> aboveRect
                    else -> {
                        val openRight = foldFrame.center.x <= w * 0.5f
                        var sideX = (if (openRight) foldFrame.right + COLLAPSE_GAP else foldFrame.left - COLLAPSE_GAP - LANDSCAPE_BAR_WIDTH)
                            .coerceIn(minBarX, maxBarX)
                        val sideY = foldFrame.top.coerceIn(TOP_PAD, maxOf(TOP_PAD, h - bottomPad - barH))
                        if (cutout != null && Rect(sideX, sideY, sideX + LANDSCAPE_BAR_WIDTH, sideY + barH).overlaps(cutout)) {
                            sideX = if (cutout.left < w * 0.5f) {
                                maxOf(cutout.right + 6f, sideX).coerceAtMost(maxBarX)
                            } else {
                                minOf(cutout.left - 6f - LANDSCAPE_BAR_WIDTH, sideX).coerceAtLeast(minBarX)
                            }
                        }
                        Rect(sideX, sideY, sideX + LANDSCAPE_BAR_WIDTH, sideY + barH)
                    }
                }

                val controlsLeft = minOf(barFrame.left, foldFrame.left)
                val controlsRight = maxOf(barFrame.right, foldFrame.right)
                val leftLimit = maxOf(lb, 12f) + 8f
                val rightLimit = w - maxOf(rb, 12f) - 8f
                val anchorMidX = (controlsLeft + controlsRight) * 0.5f
                val panelGap = 10f
                val px: Float
                val pw: Float
                if (anchorMidX <= w * 0.5f) {
                    px = controlsRight + panelGap
                    pw = minOf(rightLimit - px, 400f).coerceAtLeast(1f)
                } else {
                    pw = minOf(controlsLeft - panelGap - leftLimit, 400f).coerceAtLeast(1f)
                    px = maxOf(leftLimit, controlsLeft - panelGap - pw)
                }
                panel = Rect(px, 12f, px + pw, (h - 12f).coerceAtLeast(13f))

                fold = foldFrame
                bar = if (folded) null else barFrame

                allDisplays = if (showAllDisplays) {
                    val rightRawX = if (rb >= ORB_SIZE + 4f) w - rb + (rb - ORB_SIZE) * 0.5f else w - EDGE_PAD - ORB_SIZE
                    val leftRawX = if (lb >= ORB_SIZE + 4f) (lb - ORB_SIZE) * 0.5f else EDGE_PAD
                    val topY = maxOf(top, TOP_PAD)
                    val rightCand = resolveOrbOrigin(rightRawX, topY, w, h, bottom, cutout)
                    val leftCand = resolveOrbOrigin(leftRawX, topY, w, h, bottom, cutout)
                    val rightLowerCand = resolveOrbOrigin(rightCand.x, rightCand.y + ORB_SIZE + 46f, w, h, bottom, cutout)
                    fun isClear(origin: Offset): Boolean {
                        val rect = Rect(origin.x, origin.y, origin.x + ORB_SIZE, origin.y + ORB_SIZE)
                        if (rect.overlaps(foldFrame)) return false
                        if (!folded && rect.overlaps(barFrame)) return false
                        if (cutout != null && rect.overlaps(cutout)) return false
                        return true
                    }
                    val chosen = when {
                        !avoidTopTrailing && isClear(rightCand) -> rightCand
                        isClear(leftCand) -> leftCand
                        isClear(rightLowerCand) -> rightLowerCand
                        isClear(rightCand) -> rightCand
                        else -> {
                            val clearY = maxOf(foldFrame.bottom, if (folded) foldFrame.bottom else barFrame.bottom) + 6f
                            val belowFold = resolveOrbOrigin(rightCand.x, clearY, w, h, bottom, cutout)
                            if (isClear(belowFold)) {
                                belowFold
                            } else {
                                val bottomRight = resolveOrbOrigin(rightCand.x, bounds.maxY, w, h, bottom, cutout)
                                if (isClear(bottomRight)) bottomRight else resolveOrbOrigin(leftCand.x, bounds.maxY, w, h, bottom, cutout)
                            }
                        }
                    }
                    Rect(chosen.x, chosen.y, chosen.x + ORB_SIZE, chosen.y + ORB_SIZE)
                } else {
                    null
                }
            }
        }
    }

    data class OrbBounds(val minX: Float, val maxX: Float, val minY: Float, val maxY: Float)

    companion object {
        const val THICKNESS = 56f
        const val LANDSCAPE_BAR_WIDTH = 48f
        const val ORB_SIZE = 44f
        const val COLLAPSE_GAP = 6f
        const val EDGE_PAD = 6f
        const val TOP_PAD = 8f
        const val GAP = 8f

        fun orbBounds(width: Float, height: Float, bottom: Float): OrbBounds {
            val w = width.coerceAtLeast(1f)
            val h = height.coerceAtLeast(1f)
            val bottomPad = if (bottom > 0f) 10f else 8f
            val minX = EDGE_PAD
            val maxX = maxOf(minX, w - EDGE_PAD - ORB_SIZE)
            val minY = TOP_PAD
            val maxY = maxOf(minY, h - bottomPad - ORB_SIZE)
            return OrbBounds(minX, maxX, minY, maxY)
        }

        fun cutoutExclusion(
            width: Float,
            height: Float,
            housingLeft: Float,
            housingRight: Float,
            cutoutTop: Float?,
            cutoutBottom: Float?
        ): Rect? {
            val w = width.coerceAtLeast(1f)
            val h = height.coerceAtLeast(1f)
            val cutoutDepth = maxOf(housingLeft, housingRight)
            if (cutoutDepth <= 0f) return null
            val left = if (housingLeft > 0f) 0f else (w - housingRight).coerceAtLeast(0f)
            val cw = if (housingLeft > 0f) minOf(housingLeft, w) else minOf(housingRight, w)
            val minY: Float
            val maxY: Float
            if (cutoutTop != null && cutoutBottom != null && cutoutBottom >= cutoutTop) {
                minY = (cutoutTop - 6f).coerceAtLeast(0f)
                maxY = (cutoutBottom + 6f).coerceAtMost(h)
            } else {
                val half = when {
                    cutoutDepth >= 54f -> minOf(h * 0.22f, 70f)
                    cutoutDepth >= 36f -> minOf(h * 0.27f, 106f)
                    else -> minOf(h * 0.15f, 36f)
                }
                minY = (h * 0.5f - half).coerceAtLeast(0f)
                maxY = (h * 0.5f + half).coerceAtMost(h)
            }
            return Rect(left, minY, left + cw, maxOf(minY + 1f, maxY))
        }

        fun resolveOrbOrigin(
            rawX: Float,
            rawY: Float,
            width: Float,
            height: Float,
            bottom: Float,
            cutoutRect: Rect?
        ): Offset {
            val bounds = orbBounds(width, height, bottom)
            val cx = rawX.coerceIn(bounds.minX, bounds.maxX)
            val cy = rawY.coerceIn(bounds.minY, bounds.maxY)
            if (cutoutRect == null) return Offset(cx, cy)
            val orbRect = Rect(cx, cy, cx + ORB_SIZE, cy + ORB_SIZE)
            if (!orbRect.overlaps(cutoutRect)) return Offset(cx, cy)

            val candidates = mutableListOf<Offset>()
            val aboveY = cutoutRect.top - 6f - ORB_SIZE
            if (aboveY >= bounds.minY) candidates.add(Offset(cx, aboveY))
            val belowY = cutoutRect.bottom + 6f
            if (belowY <= bounds.maxY) candidates.add(Offset(cx, belowY))
            val cutoutOnLeft = cutoutRect.left < width * 0.5f
            val sideX = if (cutoutOnLeft) cutoutRect.right + 6f else cutoutRect.left - 6f - ORB_SIZE
            if (sideX in bounds.minX..bounds.maxX) candidates.add(Offset(sideX, cy))

            if (candidates.isEmpty()) return Offset(cx, cy)
            return candidates.minBy { (it.x - cx) * (it.x - cx) + (it.y - cy) * (it.y - cy) }
        }

        /** Snaps a projected release origin magnetically to the nearest symmetric black bezel (left/right)
         * or top/bottom edge (when released near the center top/bottom), settling cleanly into the bezel
         * pocket above or below a camera cutout when applicable. */
        fun snapOrbOrigin(
            projectedX: Float,
            projectedY: Float,
            width: Float,
            height: Float,
            bottom: Float,
            leftBezel: Float,
            rightBezel: Float,
            cutoutRect: Rect?
        ): Offset {
            val w = width.coerceAtLeast(1f)
            val bounds = orbBounds(w, height, bottom)
            val leftDockX = if (leftBezel >= ORB_SIZE + 4f) (leftBezel - ORB_SIZE) * 0.5f else EDGE_PAD
            val rightDockX = if (rightBezel >= ORB_SIZE + 4f) {
                w - rightBezel + (rightBezel - ORB_SIZE) * 0.5f
            } else {
                bounds.maxX
            }
            val topDockY = bounds.minY
            val bottomDockY = bounds.maxY
            val px = projectedX.coerceIn(bounds.minX, bounds.maxX)
            val py = projectedY.coerceIn(bounds.minY, bounds.maxY)

            val dTop = kotlin.math.abs(py - topDockY)
            val dBottom = kotlin.math.abs(py - bottomDockY)
            val inInteriorX = px >= leftBezel + 20f && px <= w - rightBezel - 20f - ORB_SIZE
            var snapX: Float
            var snapY: Float
            if (inInteriorX && minOf(dTop, dBottom) < 34f) {
                snapX = px
                snapY = if (dTop <= dBottom) topDockY else bottomDockY
            } else {
                snapX = if (kotlin.math.abs(px - leftDockX) <= kotlin.math.abs(px - rightDockX)) leftDockX else rightDockX
                snapY = py
            }

            if (cutoutRect != null && Rect(snapX, snapY, snapX + ORB_SIZE, snapY + ORB_SIZE).overlaps(cutoutRect)) {
                val aboveY = cutoutRect.top - 6f - ORB_SIZE
                val belowY = cutoutRect.bottom + 6f
                val canAbove = aboveY >= bounds.minY
                val canBelow = belowY <= bounds.maxY
                snapY = when {
                    py <= cutoutRect.center.y && canAbove -> aboveY
                    canBelow -> belowY
                    canAbove -> aboveY
                    else -> snapY
                }
            }
            return resolveOrbOrigin(snapX, snapY, w, height, bottom, cutoutRect)
        }
    }
}
