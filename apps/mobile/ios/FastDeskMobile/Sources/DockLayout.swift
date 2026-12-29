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
    /// Landscape lower half of the left black bezel acting as an invisible tactile left mouse button.
    let leftKey: CGRect?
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
    /// Camera / Dynamic Island / notch exclusion rect in landscape, if present.
    let cutoutRect: CGRect?

    static let thickness: CGFloat = 56
    static let landscapeBarWidth: CGFloat = 48
    static let orbSize: CGFloat = 44
    static let collapseGap: CGFloat = 6
    static let edgePad: CGFloat = 6
    static let topPad: CGFloat = 8
    private static let gap: CGFloat = 8

    static func orbBounds(in size: CGSize, bottom: CGFloat) -> (minX: CGFloat, maxX: CGFloat, minY: CGFloat, maxY: CGFloat) {
        let w = max(1, size.width)
        let h = max(1, size.height)
        let bottomPad: CGFloat = bottom > 0 ? 10 : 8
        let minX = edgePad
        let maxX = max(minX, w - edgePad - orbSize)
        let minY = topPad
        let maxY = max(minY, h - bottomPad - orbSize)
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
                half = min(h * 0.27, 106)
            } else {
                half = min(h * 0.15, 36)
            }
            minY = max(0, h * 0.5 - half)
            maxY = min(h, h * 0.5 + half)
        }
        return CGRect(x: x, y: minY, width: cw, height: max(1, maxY - minY))
    }

    /// Clamps an orb origin to screen edges (allowing the Dynamic Island edge itself) and nudges it
    /// cleanly out of the cutout exclusion zone if it overlaps.
    static func resolveOrbOrigin(rawX: CGFloat, rawY: CGFloat, in size: CGSize, bottom: CGFloat,
                                 cutoutRect: CGRect?) -> CGPoint {
        let bounds = orbBounds(in: size, bottom: bottom)
        let cx = min(max(rawX, bounds.minX), bounds.maxX)
        let cy = min(max(rawY, bounds.minY), bounds.maxY)
        guard let cutout = cutoutRect else { return CGPoint(x: cx, y: cy) }
        let orbRect = CGRect(x: cx, y: cy, width: orbSize, height: orbSize)
        guard orbRect.intersects(cutout) else { return CGPoint(x: cx, y: cy) }

        var candidates: [CGPoint] = []
        let aboveY = cutout.minY - 6 - orbSize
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
    /// or top/bottom edge (when released near the center top/bottom), settling cleanly into the bezel
    /// pocket above or below the Dynamic Island / notch when applicable.
    static func snapOrbOrigin(projectedX: CGFloat, projectedY: CGFloat, in size: CGSize, bottom: CGFloat,
                              leftBezel: CGFloat, rightBezel: CGFloat, cutoutRect: CGRect?) -> CGPoint {
        let w = max(1, size.width)
        let bounds = orbBounds(in: size, bottom: bottom)
        let leftDockX = leftBezel >= orbSize + 4 ? (leftBezel - orbSize) * 0.5 : edgePad
        let rightDockX = rightBezel >= orbSize + 4
            ? (w - rightBezel + (rightBezel - orbSize) * 0.5)
            : bounds.maxX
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

        if let cutout = cutoutRect, CGRect(x: snapX, y: snapY, width: orbSize, height: orbSize).intersects(cutout) {
            let aboveY = cutout.minY - 6 - orbSize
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
        return resolveOrbOrigin(rawX: snapX, rawY: snapY, in: size, bottom: bottom, cutoutRect: cutoutRect)
    }

    init(in size: CGSize, landscape: Bool, housing: CGFloat = 0, bottom: CGFloat = 0,
         mouseKey: Bool = false, folded: Bool = false, typing: Bool = false) {
        self.init(in: size, landscape: landscape, housingLeft: housing, housingRight: 0,
                  cutoutBand: nil, bottom: bottom, mouseKey: mouseKey, rightScrollBezel: false,
                  orbXFraction: nil, orbYFraction: nil, folded: folded, typing: typing)
    }

    /// `housingLeft` / `housingRight` report the physical cutout depth on each side in landscape.
    init(in size: CGSize, landscape: Bool, housingLeft: CGFloat = 0, housingRight: CGFloat = 0,
         cutoutBand: ClosedRange<CGFloat>? = nil, bottom: CGFloat = 0,
         mouseKey: Bool = false, rightScrollBezel: Bool = false,
         orbXFraction: CGFloat? = nil, orbYFraction: CGFloat? = nil,
         folded: Bool = false, typing: Bool = false) {
        let gap = Self.gap
        let w = max(1, size.width)
        let h = max(1, size.height)
        let all = CGRect(x: 0, y: 0, width: w, height: h)
        guard !typing else {
            (bar, leftKey, rightScroll, fold) = (nil, nil, nil, nil)
            (leftBezel, rightBezel) = (0, 0)
            (canvas, panel, cutoutRect) = (all, all, nil)
            return
        }
        guard landscape else {
            // The buttons may reach into the wide margin around the home indicator, not over it.
            let y = max(1, h - max(gap, bottom - 10) - Self.thickness)
            let width = max(1, min(w - 24, 400))
            bar = CGRect(x: (w - width) / 2, y: y, width: width, height: Self.thickness)
            (leftKey, rightScroll, fold, cutoutRect) = (nil, nil, nil, nil)
            (leftBezel, rightBezel) = (0, 0)
            canvas = CGRect(x: 0, y: 0, width: w, height: max(1, y - gap))
            let wide = max(1, min(w - 24, 420))
            panel = CGRect(x: (w - wide) / 2, y: 12, width: wide, height: max(1, y - gap - 12))
            return
        }

        let cutoutDepth = max(housingLeft, housingRight)
        let isTablet = min(w, h) >= 560
        let baseBezel: CGFloat = isTablet ? 44 : (w < 700 ? 40 : 48)
        let symmetricBezel = min(max(cutoutDepth, baseBezel), w * 0.14)
        let lb: CGFloat
        let rb: CGFloat
        if rightScrollBezel {
            lb = symmetricBezel
            rb = symmetricBezel
        } else if mouseKey {
            lb = symmetricBezel
            rb = housingRight
        } else {
            lb = housingLeft
            rb = housingRight
        }
        leftBezel = lb
        rightBezel = rb
        canvas = CGRect(x: lb, y: 0, width: max(1, w - lb - rb), height: h)
        leftKey = (mouseKey && lb >= 1) ? CGRect(x: 0, y: h * 0.5, width: lb, height: h - h * 0.5) : nil
        rightScroll = (rightScrollBezel && rb >= 1) ? CGRect(x: max(0, w - rb), y: 0, width: rb, height: h) : nil

        let cutout = Self.cutoutExclusion(in: all.size, housingLeft: housingLeft, housingRight: housingRight,
                                          cutoutBand: cutoutBand)
        cutoutRect = cutout

        let orb = Self.orbSize
        let barW = Self.landscapeBarWidth
        let bottomPad: CGFloat = bottom > 0 ? 10 : 8
        let usableH = max(1, h - Self.topPad - bottomPad - orb - Self.collapseGap)
        let preferredBarH = min(max(220, h * 0.56), 248)
        let barH = usableH >= 220 ? min(preferredBarH, usableH) : max(160, usableH)
        let totalH = orb + Self.collapseGap + barH

        let bounds = Self.orbBounds(in: all.size, bottom: bottom)
        let rawOrbX: CGFloat
        let rawOrbY: CGFloat
        if let fx = orbXFraction, let fy = orbYFraction {
            let clampedFx = min(max(fx, 0), 1)
            let clampedFy = min(max(fy, 0), 1)
            rawOrbX = bounds.minX + (bounds.maxX - bounds.minX) * clampedFx
            rawOrbY = bounds.minY + (bounds.maxY - bounds.minY) * clampedFy
        } else {
            rawOrbX = lb >= orb + 4 ? (lb - orb) * 0.5 : Self.edgePad
            let centeredTop = max(bounds.minY, (h - totalH) * 0.5)
            if let cutout, cutout.minX < w * 0.5 {
                rawOrbY = max(bounds.minY, min(centeredTop, cutout.minY - 8 - orb))
            } else {
                rawOrbY = min(centeredTop, max(bounds.minY, h * 0.5 - orb - 10))
            }
        }
        let orbOrigin = Self.resolveOrbOrigin(rawX: rawOrbX, rawY: rawOrbY, in: all.size, bottom: bottom,
                                              cutoutRect: cutout)
        let foldFrame = CGRect(x: orbOrigin.x, y: orbOrigin.y, width: orb, height: orb)

        // Keep `fold` strictly stationary at the orb position; open `bar` straight below, straight
        // above, or immediately beside it (only shifting past a hardware cutout, never away from a bezel).
        let minBarX = Self.edgePad
        let maxBarX = max(minBarX, w - Self.edgePad - barW)
        let alignedX = min(max(foldFrame.midX - barW * 0.5, minBarX), maxBarX)
        let belowY = foldFrame.maxY + Self.collapseGap
        let aboveY = foldFrame.minY - Self.collapseGap - barH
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
        let px: CGFloat
        let pw: CGFloat
        if anchorMidX <= w * 0.5 {
            px = controlsRight + panelGap
            pw = max(1, min(rightLimit - px, 400))
        } else {
            pw = max(1, min(controlsLeft - panelGap - leftLimit, 400))
            px = max(leftLimit, controlsLeft - panelGap - pw)
        }
        panel = CGRect(x: px, y: 12, width: pw, height: max(1, h - 24))

        fold = foldFrame
        bar = folded ? nil : barFrame
    }
}
