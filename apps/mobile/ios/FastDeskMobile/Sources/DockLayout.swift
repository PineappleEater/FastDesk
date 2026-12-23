import CoreGraphics
import Foundation

/// Places the five controls beside a running desktop, never over it. They are a row at
/// the bottom in portrait and a column at the left in landscape, in the same order.
struct DockLayout {
    /// The row or column of buttons. Nil while typing or folded away.
    let bar: CGRect?
    /// The left mouse key under the column.
    let leftKey: CGRect?
    /// Folds the column away and brings it back. Landscape only.
    let fold: CGRect?
    /// The rest of the window, for the picture and the pad.
    let canvas: CGRect
    /// The area a panel may use. It rests against the bar.
    let panel: CGRect

    static let thickness: CGFloat = 56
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
        if folded {
            // Below the camera, above the corner where Windows keeps its Start button.
            fold = CGRect(x: 0, y: min(all.height - 44, all.height * 0.78 - 22), width: 44, height: 44)
            (bar, leftKey, canvas, panel) = (nil, nil, all, all)
            return
        }
        // The column, the mouse key and the fold button stand together in the middle of the edge.
        let margin: CGFloat = 16
        let x = max(gap, housing)
        let room = max(1, all.height - margin - 4 - 44 - gap)
        let hasKey = mouseKey && room >= 228 + gap + 60
        let height = min(hasKey ? 258 : 288, hasKey ? room - gap - 60 : room)
        let keyHeight = hasKey ? min(120, room - height - gap) : 0
        let group = height + (hasKey ? gap + keyHeight : 0)
        let y = max(margin, min((all.height - group) / 2, margin + room - group))
        let column = CGRect(x: x, y: y, width: Self.thickness, height: height)
        bar = column
        leftKey = hasKey ? CGRect(x: x, y: column.maxY + gap, width: Self.thickness, height: keyHeight) : nil
        fold = CGRect(x: x, y: y + group + 4, width: Self.thickness, height: 44)
        let left = min(column.maxX + gap, all.width - 1)
        canvas = CGRect(x: left, y: 0, width: all.width - left, height: all.height)
        panel = CGRect(x: left, y: 12, width: max(1, min(all.width - left - 12, 420)), height: max(1, all.height - 24))
    }
}
