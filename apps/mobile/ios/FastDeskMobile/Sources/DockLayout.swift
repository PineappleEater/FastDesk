import CoreGraphics
import Foundation

/// Places the five controls for a running desktop: a horizontal bottom row in portrait, and in
/// landscape an unfixed top-to-bottom floating bar (folding into a freely draggable orb that can
/// rest at the screen edge on the Dynamic Island / camera side while dodging the cutout) alongside
/// symmetric OLED black bezels for curved-screen clearance, invisible left-key click zone, and
/// full-trackpad right-edge scroll zone.
struct DockLayout {
    /// The five-button strip: horizontal in portrait, vertical (top-to-bottom) in landscape.
    let bar: CGRect?
    /// Landscape upper half of the left bezel acting as an invisible tactile left mouse button.
    let leftKey: CGRect?
    /// Landscape lower half of the left bezel acting as an invisible tactile right mouse button.
    let rightKey: CGRect?
    /// Landscape full right black bezel acting as an invisible scroll strip in full-trackpad mode.
    let rightScroll: CGRect?
    /// Collapse button above `bar` when expanded, or resolved orb frame when folded. Landscape only.
    let fold: CGRect?
    /// Left and right black bezel widths (constant across `folded` and orb positions).
    let leftBezel: CGFloat
    let rightBezel: CGFloat
    /// The desktop canvas area (stays constant whether folded or wherever the orb rests).
    let canvas: CGRect
    /// The area a panel may use. Above `bar` in portrait; beside the expanded vertical bar in landscape.
    let panel: CGRect
    /// Convenient corner button opening the All Displays overview when multiple displays are enabled.
    let allDisplays: CGRect?
    /// Landscape quick button placed below `allDisplays` (with anti-misclick gap) to rotate back to portrait.
    let rotateKey: CGRect?
    /// Landscape quick button placed directly above the control orb / expanded 3-button bar.
    let keyboardKey: CGRect?
    /// Camera / Dynamic Island / notch exclusion rect in landscape, if present.
    let cutoutRect: CGRect?

    static let thickness: CGFloat = 56
    static let landscapeBarWidth: CGFloat = 48
    static let orbSize: CGFloat = 44
    static let collapseGap: CGFloat = 6
    static let edgePad: CGFloat = 6
    static let topPad: CGFloat = 8
    private static let gap: CGFloat = 8

    static func landscapeTabHeight(for height: CGFloat) -> CGFloat {
        if height >= 420 { return 68 }
        if height >= 385 { return 60 }
        if height >= 360 { return 48 }
        return 44
    }

    static func orbBounds(in size: CGSize, bottom: CGFloat, orbHeight: CGFloat = orbSize) -> (minX: CGFloat, maxX: CGFloat, minY: CGFloat, maxY: CGFloat) {
        let w = max(1, size.width)
        let h = max(1, size.height)
        let bottomPad: CGFloat = bottom > 0 ? 10 : (h < 340 ? 6 : 8)
        let minX = edgePad
        let maxX = max(minX, w - edgePad - orbSize)
        let minY = topPad
        let maxY = max(minY, h - bottomPad - orbHeight)
        return (minX, maxX, minY, maxY)
    }

    static func cutoutExclusion(in size: CGSize, housingLeft: CGFloat, housingRight: CGFloat,
                                cutoutBand: ClosedRange<CGFloat>?) -> CGRect? {
        let w = max(1, size.width)
        let h = max(1, size.height)
        let cutoutDepth = max(housingLeft, housingRight)
        guard cutoutDepth > 0 else { return nil }
        let x: CGFloat = housingLeft > 0 ? 0 : max(0, w - housingRight)
        let cw: CGFloat = housingLeft > 0 ? min(housingLeft, w) : min(housingRight, w)
        let minY: CGFloat
        let maxY: CGFloat
        if let band = cutoutBand {
            minY = max(0, band.lowerBound - 6)
            maxY = min(h, band.upperBound + 6)
        } else {
            let half: CGFloat
            if cutoutDepth >= 54 {
                half = min(h * 0.22, 70)
            } else if cutoutDepth >= 36 {
                half = min(h * 0.305, 118) + 6
            } else {
                half = min(h * 0.15, 36)
            }
            minY = max(0, h * 0.5 - half)
            maxY = min(h, h * 0.5 + half)
        }
        return CGRect(x: x, y: minY, width: cw, height: max(1, maxY - minY))
    }

    /// Clamps an orb/tab origin to screen edges (allowing the Dynamic Island edge itself) and nudges it
    /// cleanly out of the cutout exclusion zone if it overlaps, accounting for the full `orbHeight`.
    static func resolveOrbOrigin(rawX: CGFloat, rawY: CGFloat, in size: CGSize, bottom: CGFloat,
                                 cutoutRect: CGRect?, orbHeight: CGFloat = orbSize) -> CGPoint {
        let bounds = orbBounds(in: size, bottom: bottom, orbHeight: orbHeight)
        let cx = min(max(rawX, bounds.minX), bounds.maxX)
        let cy = min(max(rawY, bounds.minY), bounds.maxY)
        guard let cutout = cutoutRect else { return CGPoint(x: cx, y: cy) }
        let orbRect = CGRect(x: cx, y: cy, width: orbSize, height: orbHeight)
        guard orbRect.intersects(cutout) else { return CGPoint(x: cx, y: cy) }

        var candidates: [CGPoint] = []
        let aboveY = cutout.minY - 6 - orbHeight
        if aboveY >= bounds.minY {
            candidates.append(CGPoint(x: cx, y: aboveY))
        }
        let belowY = cutout.maxY + 6
        if belowY <= bounds.maxY {
            candidates.append(CGPoint(x: cx, y: belowY))
        }
        let cutoutOnLeft = cutout.minX < size.width * 0.5
        let sideX = cutoutOnLeft ? (cutout.maxX + 6) : (cutout.minX - 6 - orbSize)
        if sideX >= bounds.minX && sideX <= bounds.maxX {
            candidates.append(CGPoint(x: sideX, y: cy))
        }
        guard !candidates.isEmpty else { return CGPoint(x: cx, y: cy) }
        return candidates.min(by: { a, b in
            let da = (a.x - cx) * (a.x - cx) + (a.y - cy) * (a.y - cy)
            let db = (b.x - cx) * (b.x - cx) + (b.y - cy) * (b.y - cy)
            return da < db
        })!
    }

    /// Snaps a projected release origin magnetically to the nearest symmetric black bezel (left/right)
    /// or top/bottom edge (when released near the center top/bottom), settling cleanly around the
    /// Dynamic Island / notch and any fixed right-column controls (`avoidRects`) using full `orbHeight`.
    static func snapOrbOrigin(projectedX: CGFloat, projectedY: CGFloat, in size: CGSize, bottom: CGFloat,
                              leftBezel: CGFloat, rightBezel: CGFloat, cutoutRect: CGRect?,
                              orbHeight: CGFloat = orbSize, avoidRects: [CGRect] = []) -> CGPoint {
        let w = max(1, size.width)
        let bounds = orbBounds(in: size, bottom: bottom, orbHeight: orbHeight)
        let leftColMidX = max(edgePad + landscapeBarWidth * 0.5,
                              leftBezel >= landscapeBarWidth ? (leftBezel * 0.5) : (edgePad + landscapeBarWidth * 0.5))
        let rightColMidX = min(w - edgePad - landscapeBarWidth * 0.5,
                               rightBezel >= landscapeBarWidth ? (w - rightBezel * 0.5) : (w - edgePad - landscapeBarWidth * 0.5))
        let leftDockX = leftColMidX - orbSize * 0.5
        let rightDockX = rightColMidX - orbSize * 0.5
        let topDockY = bounds.minY
        let bottomDockY = bounds.maxY
        let px = min(max(projectedX, bounds.minX), bounds.maxX)
        let py = min(max(projectedY, bounds.minY), bounds.maxY)

        let dTop = abs(py - topDockY)
        let dBottom = abs(py - bottomDockY)
        let inInteriorX = px >= leftBezel + 20 && px <= w - rightBezel - 20 - orbSize
        var snapX: CGFloat
        var snapY: CGFloat
        if inInteriorX && min(dTop, dBottom) < 34 {
            snapX = px
            snapY = dTop <= dBottom ? topDockY : bottomDockY
        } else {
            snapX = abs(px - leftDockX) <= abs(px - rightDockX) ? leftDockX : rightDockX
            snapY = py
        }

        if let cutout = cutoutRect, CGRect(x: snapX, y: snapY, width: orbSize, height: orbHeight).intersects(cutout) {
            let aboveY = cutout.minY - 6 - orbHeight
            let belowY = cutout.maxY + 6
            let canAbove = aboveY >= bounds.minY
            let canBelow = belowY <= bounds.maxY
            if py <= cutout.midY && canAbove {
                snapY = aboveY
            } else if canBelow {
                snapY = belowY
            } else if canAbove {
                snapY = aboveY
            }
        }
        let resolved = resolveOrbOrigin(rawX: snapX, rawY: snapY, in: size, bottom: bottom,
                                        cutoutRect: cutoutRect, orbHeight: orbHeight)
        guard !avoidRects.isEmpty else { return resolved }

        let hitsAvoid: (CGPoint, CGFloat) -> Bool = { origin, pad in
            let rect = CGRect(x: origin.x, y: origin.y, width: orbSize, height: orbHeight)
            return avoidRects.contains { rect.intersects(pad > 0 ? $0.insetBy(dx: -pad, dy: -pad) : $0) }
        }
        guard hitsAvoid(resolved, 6) else { return resolved }

        let resMidX = resolved.x + orbSize * 0.5
        let sameCol = avoidRects.filter { abs($0.midX - resMidX) <= orbSize + 12 }
        let unionMinY = sameCol.map(\.minY).min() ?? avoidRects.map(\.minY).min()!
        let unionMaxY = sameCol.map(\.maxY).max() ?? avoidRects.map(\.maxY).max()!
        let belowUnion = CGPoint(x: resolved.x, y: unionMaxY + 10)
        let aboveUnion = CGPoint(x: resolved.x, y: unionMinY - 10 - orbHeight)
        let oppositeDockX = abs(resolved.x - leftDockX) <= abs(resolved.x - rightDockX) ? rightDockX : leftDockX

        let orderedNear: [CGPoint] = abs(belowUnion.y - py) <= abs(aboveUnion.y - py)
            ? [belowUnion, aboveUnion]
            : [aboveUnion, belowUnion]
        let candidates: [CGPoint] = orderedNear + [
            CGPoint(x: resolved.x, y: (cutoutRect?.maxY ?? unionMaxY) + 6),
            CGPoint(x: resolved.x, y: (cutoutRect?.minY ?? unionMinY) - 6 - orbHeight),
            CGPoint(x: resolved.x, y: bounds.maxY),
            CGPoint(x: oppositeDockX, y: py),
            CGPoint(x: oppositeDockX, y: bounds.maxY),
        ]
        for raw in candidates {
            let clampedX = min(max(raw.x, bounds.minX), bounds.maxX)
            let clampedY = min(max(raw.y, bounds.minY), bounds.maxY)
            if abs(clampedX - raw.x) > 0.5 || abs(clampedY - raw.y) > 0.5 {
                let adj = resolveOrbOrigin(rawX: clampedX, rawY: clampedY, in: size, bottom: bottom,
                                           cutoutRect: cutoutRect, orbHeight: orbHeight)
                let rect = CGRect(x: adj.x, y: adj.y, width: orbSize, height: orbHeight)
                if (cutoutRect.map { !rect.intersects($0) } ?? true) && !hitsAvoid(adj, 4) {
                    return adj
                }
                continue
            }
            let candRect = CGRect(x: clampedX, y: clampedY, width: orbSize, height: orbHeight)
            if (cutoutRect.map { !candRect.intersects($0) } ?? true) && !hitsAvoid(CGPoint(x: clampedX, y: clampedY), 4) {
                return CGPoint(x: clampedX, y: clampedY)
            }
        }
        return resolved
    }

    init(in size: CGSize, landscape: Bool, housing: CGFloat = 0, bottom: CGFloat = 0,
         mouseKey: Bool = false, folded: Bool = false, typing: Bool = false) {
        self.init(in: size, landscape: landscape, housingLeft: housing, housingRight: 0,
                  cutoutBand: nil, bottom: bottom, mouseKey: mouseKey, rightScrollBezel: false,
                  orbXFraction: nil, orbYFraction: nil, folded: folded, typing: typing,
                  top: 0, showAllDisplays: false, avoidTopTrailing: false)
    }

    /// `housingLeft` / `housingRight` report the physical cutout depth on each side in landscape.
    init(in size: CGSize, landscape: Bool, housingLeft: CGFloat = 0, housingRight: CGFloat = 0,
         cutoutBand: ClosedRange<CGFloat>? = nil, bottom: CGFloat = 0,
         mouseKey: Bool = false, rightScrollBezel: Bool = false,
         orbXFraction: CGFloat? = nil, orbYFraction: CGFloat? = nil,
         folded: Bool = false, typing: Bool = false,
         top: CGFloat = 0, showAllDisplays: Bool = false, avoidTopTrailing: Bool = false) {
        let gap = Self.gap
        let w = max(1, size.width)
        let h = max(1, size.height)
        let all = CGRect(x: 0, y: 0, width: w, height: h)
        guard !typing else {
            (bar, leftKey, rightKey, rightScroll, fold, allDisplays, rotateKey, keyboardKey) = (nil, nil, nil, nil, nil, nil, nil, nil)
            let lb = landscape ? housingLeft : 0
            let rb = landscape ? housingRight : 0
            (leftBezel, rightBezel) = (lb, rb)
            let safeCanvas = CGRect(x: lb, y: 0, width: max(1, w - lb - rb), height: h)
            (canvas, panel, cutoutRect) = (safeCanvas, safeCanvas, nil)
            return
        }
        guard landscape && h >= 320 && w > 420 else {
            // The buttons may reach into the wide margin around the home indicator, not over it.
            let y = max(1, h - max(gap, bottom - 10) - Self.thickness)
            let width = max(1, min(w - 24, 400))
            bar = CGRect(x: (w - width) / 2, y: y, width: width, height: Self.thickness)
            (leftKey, rightKey, rightScroll, fold, rotateKey, keyboardKey, cutoutRect) = (nil, nil, nil, nil, nil, nil, nil)
            (leftBezel, rightBezel) = (0, 0)
            canvas = CGRect(x: 0, y: 0, width: w, height: max(1, y - gap))
            let wide = max(1, min(w - 24, 420))
            panel = CGRect(x: (w - wide) / 2, y: 12, width: wide, height: max(1, y - gap - 12))
            if showAllDisplays {
                let orb = Self.orbSize
                let topY = max(top, 8) + 6
                let x = max(10, w - 10 - orb - (avoidTopTrailing ? 44 : 0))
                allDisplays = CGRect(x: x, y: topY, width: orb, height: orb)
            } else {
                allDisplays = nil
            }
            return
        }

        let cutoutDepth = max(housingLeft, housingRight)
        let isTablet = min(w, h) >= 560
        let baseBezel: CGFloat = isTablet ? 56 : (w < 700 ? 54 : 56)
        let symmetricBezel = min(max(cutoutDepth, baseBezel), w * 0.14)
        // Reserve the unobstructed left bezel in Landscape-Right for DirectTouch too so default
        // controls (bar / fold / keyboard) never get evicted onto the live desktop canvas.
        let lb: CGFloat = (mouseKey || (housingRight > 0 && housingLeft == 0)) ? symmetricBezel : housingLeft
        let rb: CGFloat = symmetricBezel
        leftBezel = lb
        rightBezel = rb
        canvas = CGRect(x: lb, y: 0, width: max(1, w - lb - rb), height: h)
        let midY = h * 0.5
        leftKey = (mouseKey && lb >= 1) ? CGRect(x: 0, y: 0, width: lb, height: midY) : nil
        rightKey = (mouseKey && lb >= 1) ? CGRect(x: 0, y: midY, width: lb, height: h - midY) : nil
        rightScroll = (rightScrollBezel && rb >= 1) ? CGRect(x: max(0, w - rb), y: 0, width: rb, height: h) : nil

        let cutout = Self.cutoutExclusion(in: all.size, housingLeft: housingLeft, housingRight: housingRight,
                                          cutoutBand: cutoutBand)
        cutoutRect = cutout

        let orb = Self.orbSize
        let tabH = Self.landscapeTabHeight(for: h)
        let barW = Self.landscapeBarWidth
        let bottomPad: CGFloat = bottom > 0 ? 10 : (h < 340 ? 6 : 8)
        let localCollapseGap: CGFloat = h < 340 ? 4 : Self.collapseGap
        let minBarH: CGFloat = h < 360 ? 114 : 128
        let usableH = max(1, h - Self.topPad - bottomPad - tabH - localCollapseGap)
        // Landscape expanded capsule holds 3 buttons (Display, Controls, Input); Rotate & Keyboard live in the right column.
        let preferredBarH = h < 360 ? 114 : (h < 385 ? 132 : min(max(132, h * 0.34), 150))
        let barH = usableH >= minBarH ? min(preferredBarH, usableH) : max(114, usableH)

        // Shared column centerlines align 44pt circles/tabs and the 48pt bar with 0.0pt drift across modes.
        let rightColMidX = min(w - Self.edgePad - barW * 0.5,
                               rb >= barW ? (w - rb * 0.5) : (w - Self.edgePad - barW * 0.5))
        let leftColMidX = max(Self.edgePad + barW * 0.5,
                              lb >= barW ? (lb * 0.5) : (Self.edgePad + barW * 0.5))
        let rightRawX = rightColMidX - orb * 0.5
        let leftRawX = leftColMidX - orb * 0.5
        let topY = max(top, Self.topPad)
        let bounds = Self.orbBounds(in: all.size, bottom: bottom, orbHeight: tabH)
        let circleBounds = Self.orbBounds(in: all.size, bottom: bottom, orbHeight: orb)
        let rightInwardX = max(circleBounds.minX, rightRawX - orb - 10)
        let rawOrbX: CGFloat
        let rawOrbY: CGFloat
        if let fx = orbXFraction, let fy = orbYFraction {
            let clampedFx = min(max(fx, 0), 1)
            let clampedFy = min(max(fy, 0), 1)
            rawOrbX = bounds.minX + (bounds.maxX - bounds.minX) * clampedFx
            rawOrbY = bounds.minY + (bounds.maxY - bounds.minY) * clampedFy
        } else {
            // Default controls to the right edge, unless the right edge holds a physical cutout in a
            // two-bezel trackpad mode where moving the orb stack to the unobstructed left bezel keeps
            // expanded bar + keyboard strictly off the desktop canvas and trackpad scroll strip.
            if housingRight > 0 && housingLeft == 0 && lb >= barW {
                rawOrbX = leftRawX
                rawOrbY = bounds.maxY
            } else {
                rawOrbX = rightRawX
                rawOrbY = bounds.maxY
            }
        }
        let orbOrigin = Self.resolveOrbOrigin(rawX: rawOrbX, rawY: rawOrbY, in: all.size, bottom: bottom,
                                              cutoutRect: cutout, orbHeight: tabH)
        let foldFrame = CGRect(x: orbOrigin.x, y: orbOrigin.y, width: orb, height: tabH)

        // Keep `fold` strictly stationary at the orb position; open `bar` straight below, straight
        // above, or immediately beside it (only shifting past a hardware cutout, never away from a bezel).
        let minBarX = Self.edgePad
        let maxBarX = max(minBarX, w - Self.edgePad - barW)
        let alignedX = min(max(foldFrame.midX - barW * 0.5, minBarX), maxBarX)
        let belowY = foldFrame.maxY + localCollapseGap
        let aboveY = foldFrame.minY - localCollapseGap - barH
        let belowRect = CGRect(x: alignedX, y: belowY, width: barW, height: barH)
        let aboveRect = CGRect(x: alignedX, y: aboveY, width: barW, height: barH)
        let clearsCutout: (CGRect) -> Bool = { rect in
            guard let cutout else { return true }
            return !rect.intersects(cutout)
        }

        let barFrame: CGRect
        if belowY + barH <= h - bottomPad && clearsCutout(belowRect) {
            barFrame = belowRect
        } else if aboveY >= Self.topPad && clearsCutout(aboveRect) {
            barFrame = aboveRect
        } else {
            let openRight = foldFrame.midX <= w * 0.5
            var sideX = min(max(openRight ? (foldFrame.maxX + Self.collapseGap) : (foldFrame.minX - Self.collapseGap - barW),
                                minBarX), maxBarX)
            let maxSideY = max(Self.topPad, h - bottomPad - barH)
            let sideY = min(max(foldFrame.minY, Self.topPad), maxSideY)
            if let cutout, CGRect(x: sideX, y: sideY, width: barW, height: barH).intersects(cutout) {
                sideX = cutout.minX < w * 0.5
                    ? min(max(cutout.maxX + 6, sideX), maxBarX)
                    : max(minBarX, min(cutout.minX - 6 - barW, sideX))
            }
            barFrame = CGRect(x: sideX, y: sideY, width: barW, height: barH)
        }

        let controlsLeft = min(barFrame.minX, foldFrame.minX)
        let controlsRight = max(barFrame.maxX, foldFrame.maxX)
        let leftLimit = max(lb, 12) + 8
        let rightLimit = w - max(rb, 12) - 8
        let anchorMidX = (controlsLeft + controlsRight) * 0.5
        let panelGap: CGFloat = 10
        let sideRightW = rightLimit - (controlsRight + panelGap)
        let sideLeftW = (controlsLeft - panelGap) - leftLimit
        let bestSideW = anchorMidX <= w * 0.5 ? sideRightW : sideLeftW
        let interiorHoriz = (controlsLeft > leftLimit + 16) && (controlsRight < rightLimit - 16)
        let controlsTop = min(foldFrame.minY, folded ? foldFrame.minY : barFrame.minY)
        let controlsBottom = max(foldFrame.maxY, folded ? foldFrame.maxY : barFrame.maxY)
        let roomAbove = controlsTop - 8 - 12
        let roomBelow = (h - 12) - (controlsBottom + 8)
        let minFullBand: CGFloat = max(sideLeftW, sideRightW) < 260 ? 88 : 140
        if interiorHoriz && bestSideW < 300 && max(roomAbove, roomBelow) >= minFullBand {
            // Orb docked near center top/bottom: center panel horizontally above or below controls with zero overlap!
            let fullW = max(1, min(rightLimit - leftLimit, 400))
            let cx = max(leftLimit, (leftLimit + rightLimit - fullW) * 0.5)
            if roomBelow >= roomAbove {
                let py = controlsBottom + 8
                panel = CGRect(x: cx, y: py, width: fullW, height: max(1, roomBelow))
            } else {
                panel = CGRect(x: cx, y: 12, width: fullW, height: max(1, roomAbove))
            }
        } else {
            let px: CGFloat
            let pw: CGFloat
            if anchorMidX <= w * 0.5 {
                px = controlsRight + panelGap
                pw = max(1, min(sideRightW, 400))
            } else {
                pw = max(1, min(sideLeftW, 400))
                px = max(leftLimit, controlsLeft - panelGap - pw)
            }
            panel = CGRect(x: px, y: 12, width: pw, height: max(1, h - 24))
        }

        fold = foldFrame
        bar = folded ? nil : barFrame

        let isClearOfDock: (CGPoint, CGFloat, [CGRect], CGFloat) -> Bool = { origin, height, extra, extraPad in
            let b = Self.orbBounds(in: all.size, bottom: bottom, orbHeight: height)
            let rect = CGRect(x: origin.x, y: origin.y, width: orb, height: height)
            if rect.minX < b.minX - 0.5 || rect.maxX > b.maxX + orb + 0.5
                || rect.minY < b.minY - 0.5 || rect.maxY > b.maxY + height + 0.5 {
                return false
            }
            if rect.intersects(foldFrame) { return false }
            if !folded && rect.intersects(barFrame) { return false }
            if let cutout, rect.intersects(cutout) { return false }
            for other in extra {
                let padded = extraPad > 0 ? other.insetBy(dx: -extraPad, dy: -extraPad) : other
                if rect.intersects(padded) { return false }
            }
            return true
        }

        if showAllDisplays {
            let rightCand = Self.resolveOrbOrigin(rawX: rightRawX, rawY: topY, in: all.size, bottom: bottom, cutoutRect: cutout, orbHeight: tabH)
            let leftCand = Self.resolveOrbOrigin(rawX: leftRawX, rawY: topY, in: all.size, bottom: bottom, cutoutRect: cutout, orbHeight: tabH)
            let rightLowerCand = Self.resolveOrbOrigin(rawX: rightCand.x, rawY: rightCand.y + tabH + 46,
                                                       in: all.size, bottom: bottom, cutoutRect: cutout, orbHeight: tabH)
            let rightInwardTop = Self.resolveOrbOrigin(rawX: rightInwardX, rawY: topY,
                                                       in: all.size, bottom: bottom, cutoutRect: cutout, orbHeight: tabH)
            let chosen: CGPoint
            if !avoidTopTrailing && isClearOfDock(rightCand, tabH, [], 0) {
                chosen = rightCand
            } else if isClearOfDock(rightLowerCand, tabH, [], 0) {
                chosen = rightLowerCand
            } else if isClearOfDock(leftCand, tabH, [], 0) {
                chosen = leftCand
            } else if isClearOfDock(rightInwardTop, tabH, [], 0) {
                chosen = rightInwardTop
            } else if isClearOfDock(rightCand, tabH, [], 0) {
                chosen = rightCand
            } else {
                let clearY = max(foldFrame.maxY, folded ? foldFrame.maxY : barFrame.maxY) + 6
                let belowFold = Self.resolveOrbOrigin(rawX: rightCand.x, rawY: clearY, in: all.size, bottom: bottom, cutoutRect: cutout, orbHeight: tabH)
                if isClearOfDock(belowFold, tabH, [], 0) {
                    chosen = belowFold
                } else {
                    let bottomRight = Self.resolveOrbOrigin(rawX: rightCand.x, rawY: bounds.maxY, in: all.size, bottom: bottom, cutoutRect: cutout, orbHeight: tabH)
                    chosen = isClearOfDock(bottomRight, tabH, [], 0) ? bottomRight : Self.resolveOrbOrigin(rawX: leftCand.x, rawY: bounds.maxY, in: all.size, bottom: bottom, cutoutRect: cutout, orbHeight: tabH)
                }
            }
            allDisplays = CGRect(x: chosen.x, y: chosen.y, width: orb, height: tabH)
        } else {
            allDisplays = nil
        }

        let usedAfterAll: [CGRect] = allDisplays.map { [$0] } ?? []
        let pickSpot: ([(CGPoint, Bool)], CGFloat, [CGRect], CGFloat) -> CGRect? = { rawCandidates, height, extra, extraPad in
            let b = Self.orbBounds(in: all.size, bottom: bottom, orbHeight: height)
            for (raw, resolveCutout) in rawCandidates {
                let clamped = CGPoint(x: min(max(raw.x, b.minX), b.maxX),
                                      y: min(max(raw.y, b.minY), b.maxY))
                let p = resolveCutout
                    ? Self.resolveOrbOrigin(rawX: raw.x, rawY: raw.y, in: all.size, bottom: bottom, cutoutRect: cutout, orbHeight: height)
                    : clamped
                if !resolveCutout && (abs(p.x - raw.x) > 0.5 || abs(p.y - raw.y) > 0.5) {
                    continue
                }
                if isClearOfDock(p, height, extra, extraPad) {
                    return CGRect(x: p.x, y: p.y, width: orb, height: height)
                }
            }
            return nil
        }

        let cutoutLeftX: CGFloat? = (cutout != nil && cutout!.minX >= w * 0.5) ? (cutout!.minX - 6 - orb) : nil
        let rotFrame: CGRect
        if let allRect = allDisplays {
            var pass1: [(CGPoint, Bool)] = h < 340
                ? [(CGPoint(x: allRect.minX, y: allRect.maxY + 4), false)]
                : [
                    (CGPoint(x: allRect.minX, y: allRect.maxY + 10), false),
                    (CGPoint(x: allRect.minX, y: allRect.maxY + 8), false),
                ]
            if housingRight > 0 && housingLeft == 0 && lb >= barW {
                // On notched phones in Landscape-Right, place Rotate on the unobstructed left bezel rather than over canvas.
                pass1.append((CGPoint(x: leftRawX, y: topY), false))
            }
            if let cx = cutoutLeftX {
                pass1.append((CGPoint(x: cx, y: allRect.maxY + 10), false))
            }
            pass1.append((CGPoint(x: rightInwardX, y: allRect.maxY + 10), false))
            pass1.append((CGPoint(x: rightRawX, y: (cutout?.maxY ?? (allRect.maxY + 10)) + 8), false))
            pass1.append((CGPoint(x: rightInwardX, y: topY), false))
            pass1.append((CGPoint(x: rightRawX, y: topY), true))

            var pass2: [(CGPoint, Bool)] = [
                (CGPoint(x: allRect.minX, y: allRect.maxY + 6), false),
                (CGPoint(x: allRect.minX, y: allRect.maxY + 4), false),
            ]
            if let cx = cutoutLeftX {
                pass2.append((CGPoint(x: cx, y: allRect.maxY + 8), false))
            }
            pass2.append((CGPoint(x: rightInwardX, y: topY), true))
            pass2.append((CGPoint(x: rightInwardX, y: circleBounds.maxY), true))
            pass2.append((CGPoint(x: leftRawX, y: topY), true))
            pass2.append((CGPoint(x: leftRawX, y: circleBounds.maxY), true))

            if let hit = pickSpot(pass1, orb, usedAfterAll, h < 340 ? 2 : 6) ?? pickSpot(pass2, orb, usedAfterAll, 0) {
                rotFrame = hit
            } else {
                let fb = Self.resolveOrbOrigin(rawX: leftRawX, rawY: topY, in: all.size, bottom: bottom, cutoutRect: cutout, orbHeight: orb)
                rotFrame = CGRect(x: fb.x, y: fb.y, width: orb, height: orb)
            }
        } else {
            let singleCandidates: [(CGPoint, Bool)] = [
                (CGPoint(x: rightRawX, y: avoidTopTrailing ? (topY + orb + 16) : topY), false),
                (CGPoint(x: rightRawX, y: topY), false),
                (CGPoint(x: rightInwardX, y: topY), false),
                (CGPoint(x: rightRawX, y: topY), true),
                (CGPoint(x: rightInwardX, y: circleBounds.maxY), true),
                (CGPoint(x: leftRawX, y: topY), true),
                (CGPoint(x: leftRawX, y: circleBounds.maxY), true),
            ]
            if let hit = pickSpot(singleCandidates, orb, [], 0) {
                rotFrame = hit
            } else {
                let fb = Self.resolveOrbOrigin(rawX: rightRawX, rawY: topY, in: all.size, bottom: bottom, cutoutRect: cutout, orbHeight: orb)
                rotFrame = CGRect(x: fb.x, y: fb.y, width: orb, height: orb)
            }
        }
        rotateKey = rotFrame

        // Place Keyboard directly above the control tab / expanded 3-button floating capsule.
        let controlsRect = folded ? foldFrame : foldFrame.union(barFrame)
        let stackSameColumn = !folded && abs(barFrame.midX - foldFrame.midX) <= 8
        let primaryTopY = stackSameColumn ? min(foldFrame.minY, barFrame.minY) : foldFrame.minY
        let inwardX = controlsRect.midX >= w * 0.5
            ? max(circleBounds.minX, controlsRect.minX - 8 - orb)
            : min(circleBounds.maxX, controlsRect.maxX + 8)
        let barAlignedX = min(max(barFrame.midX - orb * 0.5, circleBounds.minX), circleBounds.maxX)
        let kbCandidates: [(CGPoint, Bool)] = [
            (CGPoint(x: foldFrame.minX, y: primaryTopY - 10 - orb), false),
            (CGPoint(x: foldFrame.minX, y: foldFrame.minY - 10 - orb), false),
            (CGPoint(x: foldFrame.minX, y: primaryTopY - 6 - orb), false),
            (CGPoint(x: foldFrame.minX, y: primaryTopY - 4 - orb), false),
            (CGPoint(x: foldFrame.minX, y: primaryTopY - 2 - orb), false),
            (CGPoint(x: foldFrame.minX, y: primaryTopY - orb), false),
            (CGPoint(x: barAlignedX, y: barFrame.minY - 10 - orb), false),
            (CGPoint(x: barAlignedX, y: barFrame.minY - 4 - orb), false),
            (CGPoint(x: inwardX, y: primaryTopY), false),
            (CGPoint(x: inwardX, y: foldFrame.minY), false),
            (CGPoint(x: inwardX, y: max(circleBounds.minY, primaryTopY - orb - 6)), false),
            (CGPoint(x: foldFrame.minX, y: controlsRect.maxY + 10), false),
            (CGPoint(x: foldFrame.minX, y: controlsRect.maxY + 4), false),
            (CGPoint(x: rightRawX, y: circleBounds.maxY), true),
            (CGPoint(x: rightInwardX, y: circleBounds.maxY), true),
            (CGPoint(x: rightInwardX, y: circleBounds.minY + (circleBounds.maxY - circleBounds.minY) * 0.5), true),
            (CGPoint(x: leftRawX, y: circleBounds.maxY), true),
            (CGPoint(x: leftRawX, y: topY), true),
        ]
        if let hit = pickSpot(kbCandidates, orb, usedAfterAll + [rotFrame], 0) {
            keyboardKey = hit
        } else {
            let fb = Self.resolveOrbOrigin(rawX: leftRawX, rawY: circleBounds.maxY, in: all.size, bottom: bottom, cutoutRect: cutout, orbHeight: orb)
            keyboardKey = CGRect(x: fb.x, y: fb.y, width: orb, height: orb)
        }
    }

    /// Exact frame of slot `index` inside `bar`:
    /// - Landscape (3 slots): 0=Display, 1=Controls, 2=Input.
    /// - Portrait (5 slots): 0=Display, 1=Rotate, 2=Controls, 3=Input, 4=Keyboard.
    func barItemRect(index: Int, landscape: Bool) -> CGRect? {
        let count = landscape ? 3 : 5
        guard let bar, (0..<count).contains(index) else { return nil }
        let inner = landscape ? bar.insetBy(dx: 0, dy: 2) : bar.insetBy(dx: 4, dy: 0)
        guard inner.width > 0 && inner.height > 0 else { return nil }
        if landscape {
            let slotH = inner.height / CGFloat(count)
            return CGRect(x: inner.minX, y: inner.minY + CGFloat(index) * slotH, width: inner.width, height: slotH)
        } else {
            let slotW = inner.width / CGFloat(count)
            return CGRect(x: inner.minX + CGFloat(index) * slotW, y: inner.minY, width: slotW, height: inner.height)
        }
    }
}

/// Geometry of a curved Bezier callout arrow pointing from a tutorial card edge to a highlighted control.
struct TutorialArrow: Equatable {
    let from: CGPoint
    let to: CGPoint
    let bend: CGFloat

    var controlPoint: CGPoint {
        let dx = to.x - from.x
        let dy = to.y - from.y
        let len = max(1, hypot(dx, dy))
        let nx = -dy / len
        let ny = dx / len
        return CGPoint(
            x: (from.x + to.x) * 0.5 + nx * bend,
            y: (from.y + to.y) * 0.5 + ny * bend
        )
    }

    var midpoint: CGPoint {
        let c = controlPoint
        return CGPoint(
            x: 0.25 * from.x + 0.5 * c.x + 0.25 * to.x,
            y: 0.25 * from.y + 0.5 * c.y + 0.25 * to.y
        )
    }
}

/// Computes strictly non-overlapping placement for the live tutorial card and outward-curving arrows.
enum TutorialCardLayout {
    static func place(
        in size: CGSize,
        safeTop: CGFloat,
        safeBottom: CGFloat,
        safeLeading: CGFloat,
        safeTrailing: CGFloat,
        landscape: Bool,
        avoid: [CGRect],
        preferredSize: CGSize,
        preferTop: Bool = false
    ) -> CGRect {
        let w = max(1, size.width)
        let h = max(1, size.height)
        let minX = max(12, safeLeading + 8)
        let maxX = max(minX + 120, w - max(12, safeTrailing + 8))
        let minY = max(safeTop + 10, 12)
        let maxY = max(minY + 100, h - max(safeBottom, 8) - 8)
        let safe = CGRect(x: minX, y: minY, width: max(1, maxX - minX), height: max(1, maxY - minY))

        let baseW = min(preferredSize.width, safe.width)
        let baseH = min(preferredSize.height, safe.height)
        if avoid.isEmpty {
            let cx = safe.midX - baseW * 0.5
            let cy: CGFloat = preferTop ? safe.minY : (safe.midY - baseH * 0.5)
            return CGRect(x: cx, y: cy, width: baseW, height: baseH)
        }

        let validAvoid = avoid.filter { !$0.isNull && $0.width > 0 && $0.height > 0 }
        guard !validAvoid.isEmpty else {
            let cx = safe.midX - baseW * 0.5
            let cy: CGFloat = preferTop ? safe.minY : (safe.midY - baseH * 0.5)
            return CGRect(x: cx, y: cy, width: baseW, height: baseH)
        }

        var unionRect = validAvoid[0]
        for r in validAvoid.dropFirst() { unionRect = unionRect.union(r) }

        let scales: [(CGFloat, CGFloat)] = [
            (1.0, 1.0),
            (0.90, 0.90),
            (0.82, 0.86),
            (0.76, 0.82),
            (0.72, 0.78),
            (0.68, 0.74),
        ]
        var globalBest: (rect: CGRect, hardFlag: Int, hardArea: CGFloat, marginArea: CGFloat, gapBonus: CGFloat, dist: CGFloat)?

        for (passIdx, scale) in scales.enumerated() {
            let (sw, sh) = scale
            let isUltraCompact = passIdx == scales.count - 1
            let minCardW = min(isUltraCompact ? 188 : 220, safe.width)
            let minCardH = min(isUltraCompact ? 124 : 134, safe.height)
            let cw = min(safe.width, max(minCardW, baseW * sw))
            let ch = min(safe.height, max(minCardH, baseH * sh))

            func clampRect(x: CGFloat, y: CGFloat) -> CGRect {
                let cx = min(max(x, safe.minX), max(safe.minX, safe.maxX - cw))
                let cy = min(max(y, safe.minY), max(safe.minY, safe.maxY - ch))
                return CGRect(x: cx, y: cy, width: cw, height: ch)
            }

            var candidates: [CGRect] = []
            let arrowGap: CGFloat = 44
            let tightGap: CGFloat = 16
            let ys = [unionRect.midY - ch * 0.5, safe.midY - ch * 0.5, safe.minY, safe.maxY - ch]
            let xs = [unionRect.midX - cw * 0.5, safe.midX - cw * 0.5, safe.minX, safe.maxX - cw]

            for g in [arrowGap, tightGap] {
                for y in ys {
                    candidates.append(clampRect(x: unionRect.maxX + g, y: y))
                    candidates.append(clampRect(x: unionRect.minX - g - cw, y: y))
                }
                for x in xs {
                    candidates.append(clampRect(x: x, y: unionRect.minY - g - ch))
                    candidates.append(clampRect(x: x, y: unionRect.maxY + g))
                }
            }

            if validAvoid.count >= 2 {
                let sortedX = validAvoid.sorted { $0.minX < $1.minX }
                for i in 0..<(sortedX.count - 1) {
                    let leftEdge = sortedX[i].maxX
                    let rightEdge = sortedX[i + 1].minX
                    if rightEdge - leftEdge >= cw + 8 {
                        let midX = (leftEdge + rightEdge - cw) * 0.5
                        for y in [safe.midY - ch * 0.5, safe.minY, safe.maxY - ch] {
                            candidates.append(clampRect(x: midX, y: y))
                        }
                    }
                }
                let sortedY = validAvoid.sorted { $0.minY < $1.minY }
                for i in 0..<(sortedY.count - 1) {
                    let topEdge = sortedY[i].maxY
                    let bottomEdge = sortedY[i + 1].minY
                    if bottomEdge - topEdge >= ch + 8 {
                        let midY = (topEdge + bottomEdge - ch) * 0.5
                        for x in [safe.midX - cw * 0.5, safe.minX, safe.maxX - cw] {
                            candidates.append(clampRect(x: x, y: midY))
                        }
                    }
                }
            }

            // Individual target side offsets (useful when two targets sit opposite on the screen)
            for t in validAvoid {
                for y in [safe.midY - ch * 0.5, safe.minY, safe.maxY - ch] {
                    candidates.append(clampRect(x: t.maxX + arrowGap, y: y))
                    candidates.append(clampRect(x: t.minX - arrowGap - cw, y: y))
                }
                for x in [safe.midX - cw * 0.5, safe.minX, safe.maxX - cw] {
                    candidates.append(clampRect(x: x, y: t.minY - arrowGap - ch))
                    candidates.append(clampRect(x: x, y: t.maxY + arrowGap))
                }
            }

            // 3x3 grid inside safe bounds
            for fx in [CGFloat(0), 0.5, 1.0] {
                for fy in [CGFloat(0), 0.5, 1.0] {
                    candidates.append(clampRect(
                        x: safe.minX + (safe.width - cw) * fx,
                        y: safe.minY + (safe.height - ch) * fy
                    ))
                }
            }

            var passBest: (rect: CGRect, hardFlag: Int, hardArea: CGFloat, marginArea: CGFloat, gapBonus: CGFloat, dist: CGFloat)?
            for cand in candidates {
                var hardArea: CGFloat = 0
                var marginArea: CGFloat = 0
                var minGap: CGFloat = .greatestFiniteMagnitude
                for t in validAvoid {
                    let inter = cand.intersection(t)
                    if !inter.isNull && !inter.isEmpty {
                        hardArea += inter.width * inter.height
                    }
                    let expanded = t.insetBy(dx: -12, dy: -12)
                    let mInter = cand.intersection(expanded)
                    if !mInter.isNull && !mInter.isEmpty {
                        marginArea += mInter.width * mInter.height
                    }
                    minGap = min(minGap, edgeDistance(cand, t))
                }
                let hardFlag = hardArea > 0.01 ? 1 : 0
                let gapBonus = -min(56, minGap == .greatestFiniteMagnitude ? 0 : minGap)
                let anchorY = preferTop ? (safe.minY + ch * 0.5) : safe.midY
                let dist = hypot(cand.midX - safe.midX, cand.midY - anchorY)
                let score = (cand, hardFlag, hardArea, marginArea, gapBonus, dist)
                if let b = passBest {
                    if isBetter(score, than: b) { passBest = score }
                } else {
                    passBest = score
                }
            }

            if let pb = passBest {
                if pb.hardFlag == 0 {
                    return pb.rect
                }
                if let gb = globalBest {
                    if isBetter(pb, than: gb) { globalBest = pb }
                } else {
                    globalBest = pb
                }
            }
        }
        return globalBest?.rect ?? CGRect(x: safe.midX - baseW * 0.5, y: safe.midY - baseH * 0.5, width: baseW, height: baseH)
    }

    static func arrowAnchor(from cardRect: CGRect, toward target: CGRect, slotOffset: CGFloat = 0) -> TutorialArrow {
        let gapRight = target.minX - cardRect.maxX
        let gapLeft = cardRect.minX - target.maxX
        let gapDown = target.minY - cardRect.maxY
        let gapUp = cardRect.minY - target.maxY

        let bestGap = max(gapRight, gapLeft, gapDown, gapUp)
        let from: CGPoint
        let to: CGPoint

        func safeClamp(_ v: CGFloat, _ lo: CGFloat, _ hi: CGFloat) -> CGFloat {
            lo <= hi ? min(max(v, lo), hi) : (lo + hi) * 0.5
        }

        if bestGap == gapRight && (gapRight >= 0 || abs(target.midX - cardRect.midX) >= abs(target.midY - cardRect.midY)) {
            let fy = safeClamp(target.midY + slotOffset, cardRect.minY + 18, cardRect.maxY - 18)
            let ty = safeClamp(target.midY, target.minY + 10, target.maxY - 10)
            from = CGPoint(x: cardRect.maxX + 6, y: fy)
            to = CGPoint(x: max(cardRect.maxX + 10, target.minX - 4), y: ty)
        } else if bestGap == gapLeft && (gapLeft >= 0 || abs(target.midX - cardRect.midX) >= abs(target.midY - cardRect.midY)) {
            let fy = safeClamp(target.midY + slotOffset, cardRect.minY + 18, cardRect.maxY - 18)
            let ty = safeClamp(target.midY, target.minY + 10, target.maxY - 10)
            from = CGPoint(x: cardRect.minX - 6, y: fy)
            to = CGPoint(x: min(cardRect.minX - 10, target.maxX + 4), y: ty)
        } else if bestGap == gapDown && gapDown >= 0 {
            let fx = safeClamp(target.midX + slotOffset, cardRect.minX + 20, cardRect.maxX - 20)
            let tx = safeClamp(target.midX, target.minX + 10, target.maxX - 10)
            from = CGPoint(x: fx, y: cardRect.maxY + 6)
            to = CGPoint(x: tx, y: max(cardRect.maxY + 10, target.minY - 4))
        } else if gapUp >= 0 {
            let fx = safeClamp(target.midX + slotOffset, cardRect.minX + 20, cardRect.maxX - 20)
            let tx = safeClamp(target.midX, target.minX + 10, target.maxX - 10)
            from = CGPoint(x: fx, y: cardRect.minY - 6)
            to = CGPoint(x: tx, y: min(cardRect.minY - 10, target.maxY + 4))
        } else {
            let dx = target.midX - cardRect.midX
            let dy = target.midY - cardRect.midY
            if abs(dx) >= abs(dy) {
                let right = dx >= 0
                let fy = safeClamp(target.midY + slotOffset, cardRect.minY + 18, cardRect.maxY - 18)
                from = CGPoint(x: right ? cardRect.maxX + 6 : cardRect.minX - 6, y: fy)
                to = CGPoint(x: right ? target.minX - 4 : target.maxX + 4, y: target.midY)
            } else {
                let down = dy >= 0
                let fx = safeClamp(target.midX + slotOffset, cardRect.minX + 20, cardRect.maxX - 20)
                from = CGPoint(x: fx, y: down ? cardRect.maxY + 6 : cardRect.minY - 6)
                to = CGPoint(x: target.midX, y: down ? target.minY - 4 : target.maxY + 4)
            }
        }

        let mag = min(26, max(12, hypot(to.x - from.x, to.y - from.y) * 0.22))
        let pos = TutorialArrow(from: from, to: to, bend: mag)
        let neg = TutorialArrow(from: from, to: to, bend: -mag)
        let center = CGPoint(x: cardRect.midX, y: cardRect.midY)

        let posSafe = !cardRect.contains(pos.midpoint) && !cardRect.contains(pos.controlPoint)
        let negSafe = !cardRect.contains(neg.midpoint) && !cardRect.contains(neg.controlPoint)
        if posSafe && !negSafe { return pos }
        if negSafe && !posSafe { return neg }
        let posDist = hypot(pos.midpoint.x - center.x, pos.midpoint.y - center.y)
        let negDist = hypot(neg.midpoint.x - center.x, neg.midpoint.y - center.y)
        return posDist >= negDist ? pos : neg
    }

    private static func edgeDistance(_ a: CGRect, _ b: CGRect) -> CGFloat {
        let dx = max(0, max(a.minX - b.maxX, b.minX - a.maxX))
        let dy = max(0, max(a.minY - b.maxY, b.minY - a.maxY))
        return hypot(dx, dy)
    }

    private static func isBetter(
        _ a: (rect: CGRect, hardFlag: Int, hardArea: CGFloat, marginArea: CGFloat, gapBonus: CGFloat, dist: CGFloat),
        than b: (rect: CGRect, hardFlag: Int, hardArea: CGFloat, marginArea: CGFloat, gapBonus: CGFloat, dist: CGFloat)
    ) -> Bool {
        if a.hardFlag != b.hardFlag { return a.hardFlag < b.hardFlag }
        if abs(a.hardArea - b.hardArea) > 0.1 { return a.hardArea < b.hardArea }
        if abs(a.marginArea - b.marginArea) > 0.1 { return a.marginArea < b.marginArea }
        if abs(a.gapBonus - b.gapBonus) > 0.5 { return a.gapBonus < b.gapBonus }
        return a.dist < b.dist
    }

    /// Estimates the visible bounds of an open `PanelSurface` inside `dock.panel` so the interactive
    /// tutorial card can sit cleanly opposite it with zero occlusion across phones and tablets.
    static func estimatedOpenPanelRect(
        dock: DockLayout,
        landscape: Bool,
        screenHeight: CGFloat,
        isDisplay: Bool,
        isInput: Bool
    ) -> CGRect {
        let p = dock.panel
        let desiredH: CGFloat
        if isDisplay {
            desiredH = min(p.height, landscape ? 440 : min(460, max(320, screenHeight * 0.54)))
        } else if isInput {
            desiredH = min(p.height, landscape ? 310 : 340)
        } else {
            desiredH = min(p.height, landscape ? 340 : 390)
        }
        if landscape {
            return CGRect(x: p.minX, y: p.minY, width: p.width, height: min(p.height, desiredH))
        }
        return CGRect(x: p.minX, y: max(p.minY, p.maxY - desiredH), width: p.width, height: min(p.height, desiredH))
    }
}

/// Computes true relative arrangement and proportions for the All Displays board.
/// Uses OS-provided logical bounds (`boundsWidth`/`boundsHeight`) whenever available, and falls back
/// to resolving mixed Retina 2x pixel vs logical origin coordinates on legacy macOS hosts.
struct DisplayRectInput: Equatable {
    let id: String
    let left: CGFloat
    let top: CGFloat
    let width: CGFloat
    let height: CGFloat
    let boundsWidth: CGFloat
    let boundsHeight: CGFloat
}

struct DisplayBoardPlacement: Equatable {
    let desktop: CGRect
    let rects: [String: CGRect]
}

enum DisplayBoardLayout {
    static func resolve(_ inputs: [DisplayRectInput]) -> DisplayBoardPlacement {
        guard !inputs.isEmpty else { return DisplayBoardPlacement(desktop: .zero, rects: [:]) }

        if inputs.allSatisfy({ $0.boundsWidth > 0 && $0.boundsHeight > 0 }) {
            var map: [String: CGRect] = [:]
            var union = CGRect.null
            for item in inputs {
                let r = CGRect(x: item.left, y: item.top, width: item.boundsWidth, height: item.boundsHeight)
                map[item.id] = r
                union = union.union(r)
            }
            return DisplayBoardPlacement(desktop: union, rects: map)
        }

        let raw = inputs.map { CGRect(x: $0.left, y: $0.top, width: $0.width, height: $0.height) }
        if !hasSignificantOverlap(raw) {
            return makePlacement(inputs: inputs, rects: raw)
        }

        let eligible = inputs.indices.filter { max(inputs[$0].width, inputs[$0].height) >= 1600 }
        var bestRects = raw
        var bestScore = score(raw, twoXCount: 0)

        if eligible.count <= 8 {
            let combos = 1 << eligible.count
            for mask in 1..<combos {
                var cand = raw
                var twoX = 0
                for (bit, idx) in eligible.enumerated() where (mask & (1 << bit)) != 0 {
                    let item = inputs[idx]
                    cand[idx] = CGRect(x: item.left, y: item.top, width: item.width * 0.5, height: item.height * 0.5)
                    twoX += 1
                }
                let s = score(cand, twoXCount: twoX)
                if isBetter(s, than: bestScore) {
                    bestScore = s
                    bestRects = cand
                }
            }
        } else {
            var cand = raw
            var twoX = 0
            for idx in eligible {
                let item = inputs[idx]
                var trial = cand
                trial[idx] = CGRect(x: item.left, y: item.top, width: item.width * 0.5, height: item.height * 0.5)
                let s = score(trial, twoXCount: twoX + 1)
                if isBetter(s, than: bestScore) {
                    cand = trial
                    bestScore = s
                    bestRects = trial
                    twoX += 1
                }
            }
        }
        return makePlacement(inputs: inputs, rects: bestRects)
    }

    private static func makePlacement(inputs: [DisplayRectInput], rects: [CGRect]) -> DisplayBoardPlacement {
        var map: [String: CGRect] = [:]
        var union = CGRect.null
        for (item, r) in zip(inputs, rects) {
            map[item.id] = r
            union = union.union(r)
        }
        return DisplayBoardPlacement(desktop: union, rects: map)
    }

    private static func overlapArea(_ a: CGRect, _ b: CGRect) -> CGFloat {
        let ox = max(0, min(a.maxX, b.maxX) - max(a.minX, b.minX))
        let oy = max(0, min(a.maxY, b.maxY) - max(a.minY, b.minY))
        return ox * oy
    }

    private static func hasSignificantOverlap(_ rects: [CGRect]) -> Bool {
        for i in 0..<rects.count {
            for j in (i + 1)..<rects.count {
                let area = overlapArea(rects[i], rects[j])
                let smaller = min(rects[i].width * rects[i].height, rects[j].width * rects[j].height)
                if smaller > 0 && area > smaller * 0.01 { return true }
            }
        }
        return false
    }

    private static func score(_ rects: [CGRect], twoXCount: Int) -> (overlap: CGFloat, touches: Int, twoX: Int) {
        var totalOverlap: CGFloat = 0
        var touches = 0
        for i in 0..<rects.count {
            for j in (i + 1)..<rects.count {
                let a = rects[i], b = rects[j]
                totalOverlap += overlapArea(a, b)
                let vOverlap = min(a.maxY, b.maxY) - max(a.minY, b.minY)
                let hOverlap = min(a.maxX, b.maxX) - max(a.minX, b.minX)
                if (vOverlap > 0 && (abs(a.maxX - b.minX) <= 4 || abs(b.maxX - a.minX) <= 4))
                    || (hOverlap > 0 && (abs(a.maxY - b.minY) <= 4 || abs(b.maxY - a.minY) <= 4)) {
                    touches += 1
                }
            }
        }
        return (totalOverlap, touches, twoXCount)
    }

    private static func isBetter(_ a: (overlap: CGFloat, touches: Int, twoX: Int),
                                 than b: (overlap: CGFloat, touches: Int, twoX: Int)) -> Bool {
        if abs(a.overlap - b.overlap) > 1.0 { return a.overlap < b.overlap }
        if a.touches != b.touches { return a.touches > b.touches }
        return a.twoX < b.twoX
    }
}

/// Computes the visual positions and expanded hit areas for the All Displays overview header
/// controls, plus the landscape same-position close hotspot matching the stream's All Displays button.
struct DisplayOverviewCloseLayout: Equatable {
    let fitVisualRect: CGRect
    let closeVisualRect: CGRect
    let closeHitRect: CGRect
    let hotspotHitRect: CGRect?

    init(in size: CGSize, trailingEdge: CGFloat, landscape: Bool, allDisplays: CGRect?) {
        let w = max(1, size.width)
        let h = max(1, size.height)
        let trailing = max(8, trailingEdge)
        let closeRect = CGRect(x: max(0, w - trailing - 44), y: 0, width: 44, height: 44)
        let fitRect = CGRect(x: max(0, closeRect.minX - 12 - 44), y: 0, width: 44, height: 44)
        let hitLeft = max(fitRect.maxX + 6, closeRect.minX - 6)
        let expandedClose = CGRect(x: hitLeft, y: 0, width: max(44, w - hitLeft), height: min(h, 60))

        fitVisualRect = fitRect
        closeVisualRect = closeRect
        closeHitRect = expandedClose

        guard landscape, let rawAll = allDisplays else {
            hotspotHitRect = nil
            return
        }
        let screen = CGRect(x: 0, y: 0, width: w, height: h)
        var spot = rawAll.insetBy(dx: -8, dy: -8).intersection(screen)
        if !spot.isNull && spot.intersects(fitRect) {
            let hRight = CGRect(x: fitRect.maxX + 4, y: spot.minY,
                                width: spot.maxX - (fitRect.maxX + 4), height: spot.height)
            let hLeft = CGRect(x: spot.minX, y: spot.minY,
                               width: (fitRect.minX - 4) - spot.minX, height: spot.height)
            let vBelow = CGRect(x: spot.minX, y: fitRect.maxY + 4,
                                width: spot.width, height: spot.maxY - (fitRect.maxY + 4))
            if rawAll.midX >= fitRect.midX && hRight.width >= 24 {
                spot = hRight
            } else if rawAll.midX < fitRect.midX && hLeft.width >= 24 {
                spot = hLeft
            } else if vBelow.height >= 24 {
                spot = vBelow
            } else if hRight.width >= 24 {
                spot = hRight
            } else if hLeft.width >= 24 {
                spot = hLeft
            } else {
                spot = .null
            }
        }
        if spot.isNull || spot.isEmpty || spot.width < 24 || spot.height < 24 || expandedClose.contains(spot) {
            hotspotHitRect = nil
        } else {
            hotspotHitRect = spot
        }
    }
}
