import CoreGraphics
import Foundation

/// Places the five controls for a running desktop: a bottom row in portrait, and a
/// floating top-left horizontal bar (folding into a draggable orb) in landscape with the
/// left mouse key preserved in the bottom-left area.
struct DockLayout {
    /// The horizontal row of five buttons. Nil while typing or folded into the orb.
    let bar: CGRect?
    /// The left mouse key in the bottom-left area in landscape.
    let leftKey: CGRect?
    /// Collapse button next to the top-left bar when expanded, or default top-left orb frame when folded. Landscape only.
    let fold: CGRect?
    /// The desktop canvas area (stays constant whether the landscape bar is expanded or folded).
    let canvas: CGRect
    /// The area a panel may use. Rests above the bar in portrait and below the top-left bar in landscape.
    let panel: CGRect

    static let thickness: CGFloat = 56
    static let landscapeBarHeight: CGFloat = 48
    static let orbSize: CGFloat = 44
    private static let gap: CGFloat = 8

    /// `housing` is the depth of a camera on the left edge, `bottom` the home indicator.
    init(in size: CGSize, landscape: Bool, housing: CGFloat = 0, bottom: CGFloat = 0,
         mouseKey: Bool = false, folded: Bool = false, typing: Bool = false) {
        let gap = Self.gap
        let all = CGRect(x: 0, y: 0, width: max(1, size.width), height: max(1, size.height))
        guard !typing else {
            (bar, leftKey, fold, canvas, panel) = (nil, nil, nil, all, all)
            return
        }
        guard landscape else {
            // The buttons may reach into the wide margin around the home indicator, not over it.
            let y = max(1, all.height - max(gap, bottom - 10) - Self.thickness)
            let width = max(1, min(all.width - 24, 400))
            bar = CGRect(x: (all.width - width) / 2, y: y, width: width, height: Self.thickness)
            (leftKey, fold) = (nil, nil)
            canvas = CGRect(x: 0, y: 0, width: all.width, height: max(1, y - gap))
            let wide = max(1, min(all.width - 24, 420))
            panel = CGRect(x: (all.width - wide) / 2, y: 12, width: wide, height: max(1, y - gap - 12))
            return
        }
        // Landscape: top-left horizontal 5-button bar (folds into a draggable orb) + bottom-left mouse key.
        let x = max(gap, housing)
        let topY: CGFloat = 10
        let barH = Self.landscapeBarHeight
        let orb = Self.orbSize
        let bottomMargin = max(gap, bottom - 10)
        let availForKey = max(0, all.height - (topY + barH + gap) - bottomMargin)
        let hasKey = mouseKey && availForKey >= 56
        let keyHeight = hasKey ? min(120, availForKey) : 0
        leftKey = hasKey
            ? CGRect(x: x, y: all.height - bottomMargin - keyHeight, width: Self.thickness, height: keyHeight)
            : nil
        let canvasLeft = hasKey ? min(x + Self.thickness + gap, all.width - 1) : 0
        canvas = CGRect(x: canvasLeft, y: 0, width: all.width - canvasLeft, height: all.height)

        let panelY = topY + barH + gap
        let panelX = max(x, canvasLeft)
        panel = CGRect(
            x: panelX,
            y: panelY,
            width: max(1, min(all.width - panelX - 12, 420)),
            height: max(1, all.height - panelY - 12)
        )

        if folded {
            bar = nil
            fold = CGRect(x: x, y: topY, width: orb, height: orb)
            return
        }
        let collapseGap: CGFloat = 6
        let maxBarW = max(1, all.width - x - collapseGap - orb - gap)
        let barW = min(maxBarW, 268)
        bar = CGRect(x: x, y: topY, width: barW, height: barH)
        fold = CGRect(x: x + barW + collapseGap, y: topY + (barH - orb) / 2, width: orb, height: orb)
    }
}
