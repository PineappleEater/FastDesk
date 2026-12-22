import CoreGraphics
import Foundation

/// Where the floating shortcut rests after a drag: at the nearest free place on the
/// left or right edge. The other controls keep their places, so it goes around them.
struct ShortcutDock {
    /// Allowed centers.
    let travel: CGRect
    let size: CGFloat
    /// Controls the shortcut must not cover.
    var others: [CGRect] = []
    /// Extra resting places between other controls, such as the end of a button row.
    var slots: [CGPoint] = []
    private let gap: CGFloat = 8

    init(travel: CGRect, size: CGFloat, others: [CGRect] = [], slots: [CGPoint] = []) {
        self.travel = travel
        self.size = size
        self.others = others
        self.slots = slots
    }

    private var blocked: [CGRect] {
        let reach = size / 2 + gap
        return others.map { CGRect(x: $0.minX - reach, y: $0.minY - reach,
                                   width: $0.width + 2 * reach, height: $0.height + 2 * reach) }
    }

    /// A shortcut that only touches the border of a blocked area is fine.
    func isFree(_ p: CGPoint) -> Bool {
        !blocked.contains { p.x > $0.minX && p.x < $0.maxX && p.y > $0.minY && p.y < $0.maxY }
    }

    func rest(near p: CGPoint) -> CGPoint {
        let y = min(travel.maxY, max(travel.minY, p.y))
        let heights = [y] + blocked.flatMap { [$0.minY, $0.maxY] }.filter { $0 >= travel.minY && $0 <= travel.maxY }
        let edges = [travel.maxX, travel.minX].flatMap { x in heights.map { CGPoint(x: x, y: $0) } }
        return (slots + edges.filter(isFree)).min { distance($0, p) < distance($1, p) } ?? CGPoint(x: travel.maxX, y: y)
    }

    private func distance(_ a: CGPoint, _ b: CGPoint) -> CGFloat {
        let (dx, dy) = (a.x - b.x, a.y - b.y)
        return dx * dx + dy * dy
    }
}

/// The controls over a running desktop, in the coordinates of the floating layer.
/// That layer ends above the home indicator in portrait.
struct StreamControls {
    let size: CGSize
    let landscape: Bool
    let typing: Bool
    let separatePad: Bool
    let topBar: Bool
    let voiceBar: Bool
    let leading: CGFloat
    let bottom: CGFloat
    let phone: Bool
    let video: CGSize
    let zoom: CGFloat

    private var hudHeight: CGFloat { topBar && !landscape ? 58 : 0 }

    func display(_ button: CGFloat) -> CGPoint {
        CGPoint(x: size.width - min(10 + button / 2, size.width / 2),
                y: min(size.height, (landscape ? 44 : 30) + hudHeight))
    }

    /// Landscape only. In portrait the microphone belongs to the button row at the bottom.
    func voice(_ button: CGFloat) -> CGPoint {
        let shown = display(button)
        return CGPoint(x: shown.x - button - 8, y: shown.y)
    }

    static let voiceHeight: CGFloat = 72

    /// Space below the voice bar: the trackpad or the button row stays free.
    static func voiceLift(in full: CGSize, landscape: Bool, typing: Bool, separatePad: Bool, bottom: CGFloat) -> CGFloat {
        if landscape || typing { return 8 }
        let pad = TrackpadLayout(in: full, video: .zero, zoom: 1, enabled: separatePad, landscape: false)
        return pad.visible ? pad.bottom : max(8, bottom) + 44 + 8
    }

    func dock(_ button: CGFloat) -> ShortcutDock {
        let half = button / 2
        let margin = min(10 + half, size.width / 2)
        let top = min(landscape ? 44 : 30, size.height / 2)
        let split = phone && !typing && size.height >= 352
        let rail = landscape ? TrackpadLayout.rail + (split ? 0 : leading) : 0
        let left = min(rail + margin, size.width - margin)
        var dock = ShortcutDock(travel: CGRect(x: left, y: top, width: size.width - margin - left,
                                               height: size.height - 2 * top), size: button)
        let shown = display(button)
        dock.others = [CGRect(x: shown.x - half, y: shown.y - half, width: button, height: button)]
        if landscape {
            let mic = voice(button)
            dock.others.append(CGRect(x: mic.x - half, y: mic.y - half, width: button, height: button))
        }
        if hudHeight > 0 {
            dock.others.append(CGRect(x: 0, y: 0, width: size.width, height: hudHeight))
        }
        let full = CGSize(width: max(1, size.width - (landscape ? TrackpadLayout.rail : 0)),
                          height: size.height + (landscape ? 0 : bottom))
        if voiceBar {
            let lift = Self.voiceLift(in: full, landscape: landscape, typing: typing, separatePad: separatePad, bottom: bottom)
            dock.others.append(CGRect(x: 0, y: full.height - lift - Self.voiceHeight, width: size.width, height: Self.voiceHeight))
        }
        let pad = TrackpadLayout(in: full, video: video, zoom: zoom, enabled: separatePad, landscape: landscape, typing: typing)
        let gap = TrackpadLayout.gap
        if pad.onRight {
            let inset = gap + min(68, max(0, size.height - 64) / 2)
            dock.others.append(CGRect(x: size.width - 56, y: inset, width: 48, height: max(0, size.height - 2 * inset)))
        } else if pad.visible {
            let surface = pad.surface(safeBottom: bottom)
            let keys = typing ? 0 : pad.keys(safeBottom: bottom)
            let row = full.height - TrackpadLayout.lift(bottom) - TrackpadLayout.row
            dock.others += [CGRect(x: 18, y: row, width: 200, height: TrackpadLayout.row),
                            CGRect(x: size.width - 60, y: full.height - pad.bottom + gap, width: 48, height: surface),
                            CGRect(x: 12, y: row - gap - keys, width: size.width - 80, height: keys)]
            // The free end of the button row.
            dock.slots = [CGPoint(x: size.width - 12 - half, y: row + TrackpadLayout.row / 2)]
        } else if !landscape {
            dock.others.append(CGRect(x: 12, y: full.height - max(8, bottom) - 44, width: 96, height: 44))
        }
        return dock
    }
}
