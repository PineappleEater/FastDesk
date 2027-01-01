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
    /** Landscape quick button placed below [allDisplays] (with anti-misclick gap) to rotate back to portrait. */
    val rotateKey: Rect?
    /** Landscape quick button placed directly above the control orb / expanded 3-button bar. */
    val keyboardKey: Rect?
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
                rotateKey = null
                keyboardKey = null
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
                rotateKey = null
                keyboardKey = null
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
                    isTablet -> 56f
                    w < 700f -> 54f
                    else -> 56f
                }
                val symmetricBezel = minOf(maxOf(cutoutDepth, baseBezel), w * 0.14f)
                // Reserve the unobstructed left bezel in Landscape-Right for DirectTouch too so
                // default controls stay strictly off the desktop canvas and clear of the cutout.
                val lb: Float = if (mouseKey || (housingRight > 0f && housingLeft == 0f)) symmetricBezel else housingLeft
                val rb: Float = symmetricBezel
                leftBezel = lb
                rightBezel = rb
                canvas = Rect(lb, 0f, maxOf(lb + 1f, w - rb), h)
                leftKey = if (mouseKey && lb >= 1f) Rect(0f, 0f, lb, h * 0.5f) else null
                rightKey = if (mouseKey && lb >= 1f) Rect(0f, h * 0.5f, lb, h) else null
                rightScroll = if (rightScrollBezel && rb >= 1f) Rect((w - rb).coerceAtLeast(0f), 0f, w, h) else null

                val cutout = cutoutExclusion(w, h, housingLeft, housingRight, cutoutTop, cutoutBottom)
                cutoutRect = cutout

                val bottomPad = if (bottom > 0f) 10f else if (h < 340f) 6f else 8f
                val localCollapseGap = if (h < 340f) 4f else COLLAPSE_GAP
                val tabH = landscapeTabHeight(h)
                val minBarH = if (h < 360f) 114f else 128f
                val usableH = (h - TOP_PAD - bottomPad - tabH - localCollapseGap).coerceAtLeast(1f)
                // Landscape expanded capsule holds 3 buttons (Display, Controls, Input); Rotate & Keyboard live in the right column.
                val preferredBarH = when {
                    h < 360f -> 114f
                    h < 385f -> 132f
                    else -> (h * 0.34f).coerceIn(132f, 150f)
                }
                val barH = if (usableH >= minBarH) minOf(preferredBarH, usableH) else maxOf(114f, usableH)

                // Shared column centerlines align 44dp circles/tabs and the 48dp bar with 0.0dp drift across modes.
                val rightColMidX = minOf(
                    w - EDGE_PAD - LANDSCAPE_BAR_WIDTH * 0.5f,
                    if (rb >= LANDSCAPE_BAR_WIDTH) w - rb * 0.5f else w - EDGE_PAD - LANDSCAPE_BAR_WIDTH * 0.5f
                )
                val leftColMidX = maxOf(
                    EDGE_PAD + LANDSCAPE_BAR_WIDTH * 0.5f,
                    if (lb >= LANDSCAPE_BAR_WIDTH) lb * 0.5f else EDGE_PAD + LANDSCAPE_BAR_WIDTH * 0.5f
                )
                val rightRawX = rightColMidX - ORB_SIZE * 0.5f
                val leftRawX = leftColMidX - ORB_SIZE * 0.5f
                val topY = maxOf(top, TOP_PAD)
                val bounds = orbBounds(w, h, bottom, tabH)
                val circleBounds = orbBounds(w, h, bottom, ORB_SIZE)
                val rightInwardX = maxOf(circleBounds.minX, rightRawX - ORB_SIZE - 10f)
                val rawOrbX: Float
                val rawOrbY: Float
                if (orbXFraction != null && orbYFraction != null) {
                    rawOrbX = bounds.minX + (bounds.maxX - bounds.minX) * orbXFraction.coerceIn(0f, 1f)
                    rawOrbY = bounds.minY + (bounds.maxY - bounds.minY) * orbYFraction.coerceIn(0f, 1f)
                } else {
                    // When the right edge holds a physical cutout in a two-bezel trackpad mode,
                    // default the orb stack to the unobstructed left bezel so controls stay off canvas.
                    if (housingRight > 0f && housingLeft == 0f && lb >= LANDSCAPE_BAR_WIDTH) {
                        rawOrbX = leftRawX
                        rawOrbY = bounds.maxY
                    } else {
                        rawOrbX = rightRawX
                        rawOrbY = bounds.maxY
                    }
                }
                val orbOrigin = resolveOrbOrigin(rawOrbX, rawOrbY, w, h, bottom, cutout, tabH)
                val foldFrame = Rect(orbOrigin.x, orbOrigin.y, orbOrigin.x + ORB_SIZE, orbOrigin.y + tabH)

                // Keep `fold` strictly stationary at the orb position; open `bar` straight below, straight
                // above, or immediately beside it (only shifting past a hardware cutout, never away from a bezel).
                val minBarX = EDGE_PAD
                val maxBarX = maxOf(minBarX, w - EDGE_PAD - LANDSCAPE_BAR_WIDTH)
                val alignedX = (foldFrame.center.x - LANDSCAPE_BAR_WIDTH * 0.5f).coerceIn(minBarX, maxBarX)
                val belowY = foldFrame.bottom + localCollapseGap
                val aboveY = foldFrame.top - localCollapseGap - barH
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
                val sideRightW = rightLimit - (controlsRight + panelGap)
                val sideLeftW = (controlsLeft - panelGap) - leftLimit
                val bestSideW = if (anchorMidX <= w * 0.5f) sideRightW else sideLeftW
                val interiorHoriz = (controlsLeft > leftLimit + 16f) && (controlsRight < rightLimit - 16f)
                val controlsTop = minOf(foldFrame.top, if (folded) foldFrame.top else barFrame.top)
                val controlsBottom = maxOf(foldFrame.bottom, if (folded) foldFrame.bottom else barFrame.bottom)
                val roomAbove = controlsTop - 8f - 12f
                val roomBelow = (h - 12f) - (controlsBottom + 8f)
                val minFullBand = if (maxOf(sideLeftW, sideRightW) < 260f) 88f else 140f
                panel = if (interiorHoriz && bestSideW < 300f && maxOf(roomAbove, roomBelow) >= minFullBand) {
                    val fullW = minOf(rightLimit - leftLimit, 400f).coerceAtLeast(1f)
                    val cx = maxOf(leftLimit, (leftLimit + rightLimit - fullW) * 0.5f)
                    if (roomBelow >= roomAbove) {
                        val py = controlsBottom + 8f
                        Rect(cx, py, cx + fullW, (h - 12f).coerceAtLeast(py + 1f))
                    } else {
                        Rect(cx, 12f, cx + fullW, (12f + roomAbove).coerceAtLeast(13f))
                    }
                } else {
                    val px: Float
                    val pw: Float
                    if (anchorMidX <= w * 0.5f) {
                        px = controlsRight + panelGap
                        pw = minOf(sideRightW, 400f).coerceAtLeast(1f)
                    } else {
                        pw = minOf(sideLeftW, 400f).coerceAtLeast(1f)
                        px = maxOf(leftLimit, controlsLeft - panelGap - pw)
                    }
                    Rect(px, 12f, px + pw, (h - 12f).coerceAtLeast(13f))
                }

                fold = foldFrame
                bar = if (folded) null else barFrame

                fun isClearOfDock(origin: Offset, itemH: Float, extra: List<Rect> = emptyList(), extraPad: Float = 0f): Boolean {
                    val b = orbBounds(w, h, bottom, itemH)
                    val rect = Rect(origin.x, origin.y, origin.x + ORB_SIZE, origin.y + itemH)
                    if (rect.left < b.minX - 0.5f || rect.right > b.maxX + ORB_SIZE + 0.5f ||
                        rect.top < b.minY - 0.5f || rect.bottom > b.maxY + itemH + 0.5f
                    ) return false
                    if (rect.overlaps(foldFrame)) return false
                    if (!folded && rect.overlaps(barFrame)) return false
                    if (cutout != null && rect.overlaps(cutout)) return false
                    if (extra.any { other ->
                            val padded = if (extraPad > 0f) {
                                Rect(other.left - extraPad, other.top - extraPad, other.right + extraPad, other.bottom + extraPad)
                            } else other
                            rect.overlaps(padded)
                        }
                    ) return false
                    return true
                }

                allDisplays = if (showAllDisplays) {
                    val rightCand = resolveOrbOrigin(rightRawX, topY, w, h, bottom, cutout, tabH)
                    val leftCand = resolveOrbOrigin(leftRawX, topY, w, h, bottom, cutout, tabH)
                    val rightLowerCand = resolveOrbOrigin(rightCand.x, rightCand.y + tabH + 46f, w, h, bottom, cutout, tabH)
                    val rightInwardTop = resolveOrbOrigin(rightInwardX, topY, w, h, bottom, cutout, tabH)
                    val chosen = when {
                        !avoidTopTrailing && isClearOfDock(rightCand, tabH) -> rightCand
                        isClearOfDock(rightLowerCand, tabH) -> rightLowerCand
                        isClearOfDock(leftCand, tabH) -> leftCand
                        isClearOfDock(rightInwardTop, tabH) -> rightInwardTop
                        isClearOfDock(rightCand, tabH) -> rightCand
                        else -> {
                            val clearY = maxOf(foldFrame.bottom, if (folded) foldFrame.bottom else barFrame.bottom) + 6f
                            val belowFold = resolveOrbOrigin(rightCand.x, clearY, w, h, bottom, cutout, tabH)
                            if (isClearOfDock(belowFold, tabH)) {
                                belowFold
                            } else {
                                val bottomRight = resolveOrbOrigin(rightCand.x, bounds.maxY, w, h, bottom, cutout, tabH)
                                if (isClearOfDock(bottomRight, tabH)) bottomRight else resolveOrbOrigin(leftCand.x, bounds.maxY, w, h, bottom, cutout, tabH)
                            }
                        }
                    }
                    Rect(chosen.x, chosen.y, chosen.x + ORB_SIZE, chosen.y + tabH)
                } else {
                    null
                }

                val usedAfterAll = listOfNotNull(allDisplays)
                fun pickSpot(rawCandidates: List<Pair<Offset, Boolean>>, itemH: Float, extra: List<Rect>, extraPad: Float): Rect? {
                    val b = orbBounds(w, h, bottom, itemH)
                    for ((raw, resolveCutout) in rawCandidates) {
                        val clamped = Offset(raw.x.coerceIn(b.minX, b.maxX), raw.y.coerceIn(b.minY, b.maxY))
                        val p = if (resolveCutout) resolveOrbOrigin(raw.x, raw.y, w, h, bottom, cutout, itemH) else clamped
                        if (!resolveCutout && (kotlin.math.abs(p.x - raw.x) > 0.5f || kotlin.math.abs(p.y - raw.y) > 0.5f)) {
                            continue
                        }
                        if (isClearOfDock(p, itemH, extra, extraPad)) {
                            return Rect(p.x, p.y, p.x + ORB_SIZE, p.y + itemH)
                        }
                    }
                    return null
                }

                val cutoutLeftX = if (cutout != null && cutout.left >= w * 0.5f) cutout.left - 6f - ORB_SIZE else null
                val rotFrame: Rect = if (allDisplays != null) {
                    val pass1 = buildList {
                        if (h < 340f) {
                            add(Offset(allDisplays.left, allDisplays.bottom + 4f) to false)
                        } else {
                            add(Offset(allDisplays.left, allDisplays.bottom + 10f) to false)
                            add(Offset(allDisplays.left, allDisplays.bottom + 8f) to false)
                        }
                        if (housingRight > 0f && housingLeft == 0f && lb >= LANDSCAPE_BAR_WIDTH) {
                            add(Offset(leftRawX, topY) to false)
                        }
                        if (cutoutLeftX != null) add(Offset(cutoutLeftX, allDisplays.bottom + 10f) to false)
                        add(Offset(rightInwardX, allDisplays.bottom + 10f) to false)
                        add(Offset(rightRawX, (cutout?.bottom ?: (allDisplays.bottom + 10f)) + 8f) to false)
                        add(Offset(rightInwardX, topY) to false)
                        add(Offset(rightRawX, topY) to true)
                    }
                    val pass2 = buildList {
                        add(Offset(allDisplays.left, allDisplays.bottom + 6f) to false)
                        add(Offset(allDisplays.left, allDisplays.bottom + 4f) to false)
                        add(Offset(allDisplays.left, allDisplays.bottom + 2f) to false)
                        if (cutoutLeftX != null) add(Offset(cutoutLeftX, allDisplays.bottom + 8f) to false)
                        add(Offset(rightInwardX, topY) to true)
                        add(Offset(rightInwardX, circleBounds.maxY) to true)
                        add(Offset(leftRawX, topY) to true)
                        add(Offset(leftRawX, circleBounds.maxY) to true)
                    }
                    pickSpot(pass1, ORB_SIZE, usedAfterAll, if (h < 340f) 2f else 6f)
                        ?: pickSpot(pass2, ORB_SIZE, usedAfterAll, 0f)
                        ?: run {
                            val fb = resolveOrbOrigin(leftRawX, topY, w, h, bottom, cutout, ORB_SIZE)
                            Rect(fb.x, fb.y, fb.x + ORB_SIZE, fb.y + ORB_SIZE)
                        }
                } else {
                    val singleCandidates = listOf(
                        Offset(rightRawX, if (avoidTopTrailing) topY + ORB_SIZE + 16f else topY) to false,
                        Offset(rightRawX, topY) to false,
                        Offset(rightInwardX, topY) to false,
                        Offset(rightRawX, topY) to true,
                        Offset(rightInwardX, circleBounds.maxY) to true,
                        Offset(leftRawX, topY) to true,
                        Offset(leftRawX, circleBounds.maxY) to true
                    )
                    pickSpot(singleCandidates, ORB_SIZE, emptyList(), 0f)
                        ?: run {
                            val fb = resolveOrbOrigin(rightRawX, topY, w, h, bottom, cutout, ORB_SIZE)
                            Rect(fb.x, fb.y, fb.x + ORB_SIZE, fb.y + ORB_SIZE)
                        }
                }
                rotateKey = rotFrame

                // Place Keyboard directly above the control tab / expanded 3-button floating capsule.
                val controlsRect = if (folded) {
                    foldFrame
                } else {
                    Rect(
                        minOf(foldFrame.left, barFrame.left),
                        minOf(foldFrame.top, barFrame.top),
                        maxOf(foldFrame.right, barFrame.right),
                        maxOf(foldFrame.bottom, barFrame.bottom)
                    )
                }
                val stackSameColumn = !folded && kotlin.math.abs(barFrame.center.x - foldFrame.center.x) <= 8f
                val primaryTopY = if (stackSameColumn) minOf(foldFrame.top, barFrame.top) else foldFrame.top
                val inwardX = if (controlsRect.center.x >= w * 0.5f) {
                    maxOf(circleBounds.minX, controlsRect.left - 8f - ORB_SIZE)
                } else {
                    minOf(circleBounds.maxX, controlsRect.right + 8f)
                }
                val barAlignedX = (barFrame.center.x - ORB_SIZE * 0.5f).coerceIn(circleBounds.minX, circleBounds.maxX)
                val kbCandidates = listOf(
                    Offset(foldFrame.left, primaryTopY - 10f - ORB_SIZE) to false,
                    Offset(foldFrame.left, foldFrame.top - 10f - ORB_SIZE) to false,
                    Offset(foldFrame.left, primaryTopY - 6f - ORB_SIZE) to false,
                    Offset(foldFrame.left, primaryTopY - 4f - ORB_SIZE) to false,
                    Offset(foldFrame.left, primaryTopY - 2f - ORB_SIZE) to false,
                    Offset(foldFrame.left, primaryTopY - ORB_SIZE) to false,
                    Offset(barAlignedX, barFrame.top - 10f - ORB_SIZE) to false,
                    Offset(inwardX, primaryTopY) to false,
                    Offset(inwardX, foldFrame.top) to false,
                    Offset(inwardX, maxOf(circleBounds.minY, primaryTopY - ORB_SIZE - 6f)) to false,
                    Offset(foldFrame.left, controlsRect.bottom + 10f) to false,
                    Offset(rightRawX, circleBounds.maxY) to true,
                    Offset(rightInwardX, circleBounds.maxY) to true,
                    Offset(rightInwardX, circleBounds.minY + (circleBounds.maxY - circleBounds.minY) * 0.5f) to true,
                    Offset(leftRawX, circleBounds.maxY) to true,
                    Offset(leftRawX, topY) to true
                )
                keyboardKey = pickSpot(kbCandidates, ORB_SIZE, usedAfterAll + rotFrame, 0f)
                    ?: run {
                        val fb = resolveOrbOrigin(leftRawX, circleBounds.maxY, w, h, bottom, cutout, ORB_SIZE)
                        Rect(fb.x, fb.y, fb.x + ORB_SIZE, fb.y + ORB_SIZE)
                    }
            }
        }
    }

    /** Exact frame of slot [index] inside [bar]:
     * - Landscape (3 slots): 0=Display, 1=Controls, 2=Input.
     * - Portrait (5 slots): 0=Display, 1=Rotate, 2=Controls, 3=Input, 4=Keyboard. */
    fun barItemRect(index: Int, landscape: Boolean): Rect? {
        val b = bar ?: return null
        val count = if (landscape) 3 else 5
        if (index !in 0 until count) return null
        val left = if (landscape) b.left else b.left + 4f
        val right = if (landscape) b.right else b.right - 4f
        val top = if (landscape) b.top + 2f else b.top
        val bottom = if (landscape) b.bottom - 2f else b.bottom
        val w = right - left
        val h = bottom - top
        if (w <= 0f || h <= 0f) return null
        return if (landscape) {
            val slotH = h / count.toFloat()
            Rect(left, top + index * slotH, right, top + (index + 1) * slotH)
        } else {
            val slotW = w / count.toFloat()
            Rect(left + index * slotW, top, left + (index + 1) * slotW, bottom)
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

        fun landscapeTabHeight(height: Float): Float = when {
            height >= 420f -> 68f
            height >= 385f -> 60f
            height >= 360f -> 48f
            else -> 44f
        }

        fun orbBounds(width: Float, height: Float, bottom: Float, orbHeight: Float = ORB_SIZE): OrbBounds {
            val w = width.coerceAtLeast(1f)
            val h = height.coerceAtLeast(1f)
            val bottomPad = if (bottom > 0f) 10f else 8f
            val minX = EDGE_PAD
            val maxX = maxOf(minX, w - EDGE_PAD - ORB_SIZE)
            val minY = TOP_PAD
            val maxY = maxOf(minY, h - bottomPad - orbHeight)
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
                    cutoutDepth >= 36f -> minOf(h * 0.28f, 108f)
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
            cutoutRect: Rect?,
            orbHeight: Float = ORB_SIZE
        ): Offset {
            val bounds = orbBounds(width, height, bottom, orbHeight)
            val cx = rawX.coerceIn(bounds.minX, bounds.maxX)
            val cy = rawY.coerceIn(bounds.minY, bounds.maxY)
            if (cutoutRect == null) return Offset(cx, cy)
            val orbRect = Rect(cx, cy, cx + ORB_SIZE, cy + orbHeight)
            if (!orbRect.overlaps(cutoutRect)) return Offset(cx, cy)

            val candidates = mutableListOf<Offset>()
            val aboveY = cutoutRect.top - 6f - orbHeight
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
         * or top/bottom edge (when released near the center top/bottom), settling cleanly around any
         * camera cutout and fixed right-column controls ([avoidRects]) using full [orbHeight]. */
        fun snapOrbOrigin(
            projectedX: Float,
            projectedY: Float,
            width: Float,
            height: Float,
            bottom: Float,
            leftBezel: Float,
            rightBezel: Float,
            cutoutRect: Rect?,
            orbHeight: Float = ORB_SIZE,
            avoidRects: List<Rect> = emptyList()
        ): Offset {
            val w = width.coerceAtLeast(1f)
            val bounds = orbBounds(w, height, bottom, orbHeight)
            val leftColMidX = maxOf(
                EDGE_PAD + LANDSCAPE_BAR_WIDTH * 0.5f,
                if (leftBezel >= LANDSCAPE_BAR_WIDTH) leftBezel * 0.5f else EDGE_PAD + LANDSCAPE_BAR_WIDTH * 0.5f
            )
            val rightColMidX = minOf(
                w - EDGE_PAD - LANDSCAPE_BAR_WIDTH * 0.5f,
                if (rightBezel >= LANDSCAPE_BAR_WIDTH) w - rightBezel * 0.5f else w - EDGE_PAD - LANDSCAPE_BAR_WIDTH * 0.5f
            )
            val leftDockX = leftColMidX - ORB_SIZE * 0.5f
            val rightDockX = rightColMidX - ORB_SIZE * 0.5f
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

            if (cutoutRect != null && Rect(snapX, snapY, snapX + ORB_SIZE, snapY + orbHeight).overlaps(cutoutRect)) {
                val aboveY = cutoutRect.top - 6f - orbHeight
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
            val resolved = resolveOrbOrigin(snapX, snapY, w, height, bottom, cutoutRect, orbHeight)
            if (avoidRects.isEmpty()) return resolved

            fun hitsAvoid(origin: Offset, pad: Float): Boolean {
                val rect = Rect(origin.x, origin.y, origin.x + ORB_SIZE, origin.y + orbHeight)
                return avoidRects.any { other ->
                    val padded = if (pad > 0f) Rect(other.left - pad, other.top - pad, other.right + pad, other.bottom + pad) else other
                    rect.overlaps(padded)
                }
            }
            if (!hitsAvoid(resolved, 6f)) return resolved

            val resMidX = resolved.x + ORB_SIZE * 0.5f
            val sameCol = avoidRects.filter { kotlin.math.abs(it.center.x - resMidX) <= ORB_SIZE + 12f }
            val unionMinY = (if (sameCol.isNotEmpty()) sameCol else avoidRects).minOf { it.top }
            val unionMaxY = (if (sameCol.isNotEmpty()) sameCol else avoidRects).maxOf { it.bottom }
            val belowUnion = Offset(resolved.x, unionMaxY + 10f)
            val aboveUnion = Offset(resolved.x, unionMinY - 10f - orbHeight)
            val oppositeDockX = if (kotlin.math.abs(resolved.x - leftDockX) <= kotlin.math.abs(resolved.x - rightDockX)) rightDockX else leftDockX

            val orderedNear = if (kotlin.math.abs(belowUnion.y - py) <= kotlin.math.abs(aboveUnion.y - py)) {
                listOf(belowUnion, aboveUnion)
            } else {
                listOf(aboveUnion, belowUnion)
            }
            val candidates = orderedNear + listOf(
                Offset(resolved.x, (cutoutRect?.bottom ?: unionMaxY) + 6f),
                Offset(resolved.x, (cutoutRect?.top ?: unionMinY) - 6f - orbHeight),
                Offset(resolved.x, bounds.maxY),
                Offset(oppositeDockX, py),
                Offset(oppositeDockX, bounds.maxY)
            )
            for (raw in candidates) {
                val clampedX = raw.x.coerceIn(bounds.minX, bounds.maxX)
                val clampedY = raw.y.coerceIn(bounds.minY, bounds.maxY)
                if (kotlin.math.abs(clampedX - raw.x) > 0.5f || kotlin.math.abs(clampedY - raw.y) > 0.5f) {
                    val adj = resolveOrbOrigin(clampedX, clampedY, w, height, bottom, cutoutRect, orbHeight)
                    val rect = Rect(adj.x, adj.y, adj.x + ORB_SIZE, adj.y + orbHeight)
                    if ((cutoutRect == null || !rect.overlaps(cutoutRect)) && !hitsAvoid(adj, 4f)) {
                        return adj
                    }
                    continue
                }
                val candRect = Rect(clampedX, clampedY, clampedX + ORB_SIZE, clampedY + orbHeight)
                if ((cutoutRect == null || !candRect.overlaps(cutoutRect)) && !hitsAvoid(Offset(clampedX, clampedY), 4f)) {
                    return Offset(clampedX, clampedY)
                }
            }
            return resolved
        }
    }
}

/** Geometry of a curved Bezier callout arrow pointing from a tutorial card edge to a highlighted control. */
internal data class TutorialArrow(val from: Offset, val to: Offset, val bend: Float) {
    val controlPoint: Offset
        get() {
            val dx = to.x - from.x
            val dy = to.y - from.y
            val len = kotlin.math.hypot(dx, dy).coerceAtLeast(1f)
            val nx = -dy / len
            val ny = dx / len
            return Offset((from.x + to.x) * 0.5f + nx * bend, (from.y + to.y) * 0.5f + ny * bend)
        }

    val midpoint: Offset
        get() {
            val c = controlPoint
            return Offset(
                0.25f * from.x + 0.5f * c.x + 0.25f * to.x,
                0.25f * from.y + 0.5f * c.y + 0.25f * to.y
            )
        }
}

/** Computes strictly non-overlapping placement for the live tutorial card and outward-curving arrows. */
internal object TutorialCardLayout {
    private data class Scored(
        val rect: Rect,
        val hardFlag: Int,
        val hardArea: Float,
        val marginArea: Float,
        val gapBonus: Float,
        val dist: Float
    )

    fun place(
        width: Float,
        height: Float,
        safeTop: Float,
        safeBottom: Float,
        safeLeading: Float,
        safeTrailing: Float,
        landscape: Boolean,
        avoid: List<Rect>,
        preferredWidth: Float,
        preferredHeight: Float,
        preferTop: Boolean = false
    ): Rect {
        val w = width.coerceAtLeast(1f)
        val h = height.coerceAtLeast(1f)
        val minX = maxOf(12f, safeLeading + 8f)
        val maxX = maxOf(minX + 120f, w - maxOf(12f, safeTrailing + 8f))
        val minY = maxOf(safeTop + 10f, 12f)
        val maxY = maxOf(minY + 100f, h - maxOf(safeBottom, 8f) - 8f)
        val safe = Rect(minX, minY, maxOf(minX + 1f, maxX), maxOf(minY + 1f, maxY))

        val baseW = minOf(preferredWidth, safe.width)
        val baseH = minOf(preferredHeight, safe.height)
        val validAvoid = avoid.filter { it.width > 0f && it.height > 0f }
        if (validAvoid.isEmpty()) {
            val cx = safe.center.x - baseW * 0.5f
            val topY = if (preferTop) safe.top else safe.center.y - baseH * 0.5f
            return Rect(cx, topY, cx + baseW, topY + baseH)
        }

        val uLeft = validAvoid.minOf { it.left }
        val uTop = validAvoid.minOf { it.top }
        val uRight = validAvoid.maxOf { it.right }
        val uBottom = validAvoid.maxOf { it.bottom }
        val uCenterX = (uLeft + uRight) * 0.5f
        val uCenterY = (uTop + uBottom) * 0.5f

        val scales = listOf(
            1.0f to 1.0f,
            0.85f to 0.85f,
            0.74f to 0.82f,
            0.66f to 0.72f,
            0.58f to 0.64f,
            0.48f to 0.54f
        )
        var globalBest: Scored? = null

        for ((passIdx, scale) in scales.withIndex()) {
            val (sw, sh) = scale
            val isUltraCompact = passIdx == scales.lastIndex
            val minCardW = minOf(if (isUltraCompact) 188f else 220f, safe.width)
            val minCardH = minOf(if (isUltraCompact) 124f else 134f, safe.height)
            val cw = (baseW * sw).coerceIn(minCardW, safe.width)
            val ch = (baseH * sh).coerceIn(minCardH, safe.height)

            fun clampRect(x: Float, y: Float): Rect {
                val cx = x.coerceIn(safe.left, maxOf(safe.left, safe.right - cw))
                val cy = y.coerceIn(safe.top, maxOf(safe.top, safe.bottom - ch))
                return Rect(cx, cy, cx + cw, cy + ch)
            }

            val candidates = mutableListOf<Rect>()
            val ys = listOf(uCenterY - ch * 0.5f, safe.center.y - ch * 0.5f, safe.top, safe.bottom - ch)
            val xs = listOf(uCenterX - cw * 0.5f, safe.center.x - cw * 0.5f, safe.left, safe.right - cw)

            for (g in listOf(44f, 16f)) {
                for (y in ys) {
                    candidates.add(clampRect(uRight + g, y))
                    candidates.add(clampRect(uLeft - g - cw, y))
                }
                for (x in xs) {
                    candidates.add(clampRect(x, uTop - g - ch))
                    candidates.add(clampRect(x, uBottom + g))
                }
            }

            if (validAvoid.size >= 2) {
                val sortedX = validAvoid.sortedBy { it.left }
                for (i in 0 until sortedX.size - 1) {
                    val leftEdge = sortedX[i].right
                    val rightEdge = sortedX[i + 1].left
                    if (rightEdge - leftEdge >= cw + 8f) {
                        val midX = (leftEdge + rightEdge - cw) * 0.5f
                        for (y in listOf(safe.center.y - ch * 0.5f, safe.top, safe.bottom - ch)) {
                            candidates.add(clampRect(midX, y))
                        }
                    }
                }
                val sortedY = validAvoid.sortedBy { it.top }
                for (i in 0 until sortedY.size - 1) {
                    val topEdge = sortedY[i].bottom
                    val bottomEdge = sortedY[i + 1].top
                    if (bottomEdge - topEdge >= ch + 8f) {
                        val midY = (topEdge + bottomEdge - ch) * 0.5f
                        for (x in listOf(safe.center.x - cw * 0.5f, safe.left, safe.right - cw)) {
                            candidates.add(clampRect(x, midY))
                        }
                    }
                }
            }

            for (t in validAvoid) {
                for (y in listOf(safe.center.y - ch * 0.5f, safe.top, safe.bottom - ch)) {
                    candidates.add(clampRect(t.right + 44f, y))
                    candidates.add(clampRect(t.left - 44f - cw, y))
                }
                for (x in listOf(safe.center.x - cw * 0.5f, safe.left, safe.right - cw)) {
                    candidates.add(clampRect(x, t.top - 44f - ch))
                    candidates.add(clampRect(x, t.bottom + 44f))
                }
            }

            for (fx in listOf(0f, 0.5f, 1f)) {
                for (fy in listOf(0f, 0.5f, 1f)) {
                    candidates.add(clampRect(safe.left + (safe.width - cw) * fx, safe.top + (safe.height - ch) * fy))
                }
            }

            var passBest: Scored? = null
            for (cand in candidates) {
                var hardArea = 0f
                var marginArea = 0f
                var minGap = Float.MAX_VALUE
                for (t in validAvoid) {
                    hardArea += overlapArea(cand, t)
                    marginArea += overlapArea(cand, Rect(t.left - 12f, t.top - 12f, t.right + 12f, t.bottom + 12f))
                    minGap = minOf(minGap, edgeDistance(cand, t))
                }
                val hardFlag = if (hardArea > 0.01f) 1 else 0
                val gapBonus = -minOf(56f, if (minGap == Float.MAX_VALUE) 0f else minGap)
                val anchorY = if (preferTop) safe.top + ch * 0.5f else safe.center.y
                val dist = kotlin.math.hypot(cand.center.x - safe.center.x, cand.center.y - anchorY)
                val score = Scored(cand, hardFlag, hardArea, marginArea, gapBonus, dist)
                if (passBest == null || isBetter(score, passBest)) passBest = score
            }

            if (passBest != null) {
                if (passBest.hardFlag == 0) return passBest.rect
                if (globalBest == null || isBetter(passBest, globalBest)) globalBest = passBest
            }
        }
        return globalBest?.rect ?: Rect(
            safe.center.x - baseW * 0.5f,
            safe.center.y - baseH * 0.5f,
            safe.center.x + baseW * 0.5f,
            safe.center.y + baseH * 0.5f
        )
    }

    fun arrowAnchor(cardRect: Rect, target: Rect, slotOffset: Float = 0f): TutorialArrow {
        val gapRight = target.left - cardRect.right
        val gapLeft = cardRect.left - target.right
        val gapDown = target.top - cardRect.bottom
        val gapUp = cardRect.top - target.bottom
        val bestGap = maxOf(gapRight, gapLeft, gapDown, gapUp)

        fun safeClamp(v: Float, lo: Float, hi: Float): Float =
            if (lo <= hi) v.coerceIn(lo, hi) else (lo + hi) * 0.5f

        val from: Offset
        val to: Offset
        when {
            bestGap == gapRight && (gapRight >= 0f || kotlin.math.abs(target.center.x - cardRect.center.x) >= kotlin.math.abs(target.center.y - cardRect.center.y)) -> {
                val fy = safeClamp(target.center.y + slotOffset, cardRect.top + 18f, cardRect.bottom - 18f)
                val ty = safeClamp(target.center.y, target.top + 10f, target.bottom - 10f)
                from = Offset(cardRect.right + 6f, fy)
                to = Offset(maxOf(cardRect.right + 10f, target.left - 4f), ty)
            }
            bestGap == gapLeft && (gapLeft >= 0f || kotlin.math.abs(target.center.x - cardRect.center.x) >= kotlin.math.abs(target.center.y - cardRect.center.y)) -> {
                val fy = safeClamp(target.center.y + slotOffset, cardRect.top + 18f, cardRect.bottom - 18f)
                val ty = safeClamp(target.center.y, target.top + 10f, target.bottom - 10f)
                from = Offset(cardRect.left - 6f, fy)
                to = Offset(minOf(cardRect.left - 10f, target.right + 4f), ty)
            }
            bestGap == gapDown && gapDown >= 0f -> {
                val fx = safeClamp(target.center.x + slotOffset, cardRect.left + 20f, cardRect.right - 20f)
                val tx = safeClamp(target.center.x, target.left + 10f, target.right - 10f)
                from = Offset(fx, cardRect.bottom + 6f)
                to = Offset(tx, maxOf(cardRect.bottom + 10f, target.top - 4f))
            }
            gapUp >= 0f -> {
                val fx = safeClamp(target.center.x + slotOffset, cardRect.left + 20f, cardRect.right - 20f)
                val tx = safeClamp(target.center.x, target.left + 10f, target.right - 10f)
                from = Offset(fx, cardRect.top - 6f)
                to = Offset(tx, minOf(cardRect.top - 10f, target.bottom + 4f))
            }
            else -> {
                val dx = target.center.x - cardRect.center.x
                val dy = target.center.y - cardRect.center.y
                if (kotlin.math.abs(dx) >= kotlin.math.abs(dy)) {
                    val right = dx >= 0f
                    val fy = safeClamp(target.center.y + slotOffset, cardRect.top + 18f, cardRect.bottom - 18f)
                    from = Offset(if (right) cardRect.right + 6f else cardRect.left - 6f, fy)
                    to = Offset(if (right) target.left - 4f else target.right + 4f, target.center.y)
                } else {
                    val down = dy >= 0f
                    val fx = safeClamp(target.center.x + slotOffset, cardRect.left + 20f, cardRect.right - 20f)
                    from = Offset(fx, if (down) cardRect.bottom + 6f else cardRect.top - 6f)
                    to = Offset(target.center.x, if (down) target.top - 4f else target.bottom + 4f)
                }
            }
        }

        val mag = kotlin.math.hypot(to.x - from.x, to.y - from.y) * 0.22f
        val bendMag = mag.coerceIn(12f, 26f)
        val pos = TutorialArrow(from, to, bendMag)
        val neg = TutorialArrow(from, to, -bendMag)
        val posSafe = !cardRect.contains(pos.midpoint) && !cardRect.contains(pos.controlPoint)
        val negSafe = !cardRect.contains(neg.midpoint) && !cardRect.contains(neg.controlPoint)
        if (posSafe && !negSafe) return pos
        if (negSafe && !posSafe) return neg
        val posDist = kotlin.math.hypot(pos.midpoint.x - cardRect.center.x, pos.midpoint.y - cardRect.center.y)
        val negDist = kotlin.math.hypot(neg.midpoint.x - cardRect.center.x, neg.midpoint.y - cardRect.center.y)
        return if (posDist >= negDist) pos else neg
    }

    private fun overlapArea(a: Rect, b: Rect): Float {
        val ox = maxOf(0f, minOf(a.right, b.right) - maxOf(a.left, b.left))
        val oy = maxOf(0f, minOf(a.bottom, b.bottom) - maxOf(a.top, b.top))
        return ox * oy
    }

    private fun edgeDistance(a: Rect, b: Rect): Float {
        val dx = maxOf(0f, maxOf(a.left - b.right, b.left - a.right))
        val dy = maxOf(0f, maxOf(a.top - b.bottom, b.top - a.bottom))
        return kotlin.math.hypot(dx, dy)
    }

    private fun isBetter(a: Scored, b: Scored): Boolean {
        if (a.hardFlag != b.hardFlag) return a.hardFlag < b.hardFlag
        if (kotlin.math.abs(a.hardArea - b.hardArea) > 0.1f) return a.hardArea < b.hardArea
        if (kotlin.math.abs(a.marginArea - b.marginArea) > 0.1f) return a.marginArea < b.marginArea
        if (kotlin.math.abs(a.gapBonus - b.gapBonus) > 0.5f) return a.gapBonus < b.gapBonus
        return a.dist < b.dist
    }

    /** Estimates the visible bounds of an open PanelSurface inside [dock].panel so the interactive
     * tutorial card can sit cleanly opposite it with zero occlusion across phones and tablets. */
    fun estimatedOpenPanelRect(
        dock: DockLayout,
        landscape: Boolean,
        screenHeight: Float,
        isDisplay: Boolean,
        isInput: Boolean
    ): Rect {
        val p = dock.panel
        val desiredH = when {
            isDisplay -> minOf(p.height, if (landscape) 440f else minOf(460f, maxOf(320f, screenHeight * 0.54f)))
            isInput -> minOf(p.height, if (landscape) 310f else 340f)
            else -> minOf(p.height, if (landscape) 340f else 390f)
        }
        return if (landscape) {
            Rect(p.left, p.top, p.right, p.top + minOf(p.height, desiredH))
        } else {
            Rect(p.left, maxOf(p.top, p.bottom - desiredH), p.right, p.bottom)
        }
    }
}
