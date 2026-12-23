import Foundation

/// Keep the panel within the usable stream area across rotations, keyboard
/// changes, and split view resizing. Position is a fraction of the free space.
struct ControlPanelPlacement {
    let size: CGSize
    private let room: CGSize
    private let margin: CGFloat

    init(in bounds: CGSize, expanded: Bool) {
        let inset = min(8, max(0, min(bounds.width, bounds.height) / 4))
        let w = max(0, bounds.width - 2 * inset)
        let h = max(0, bounds.height - 2 * inset)
        margin = inset
        // Leave a touch target of travel even in portrait or short landscape.
        let roomy = w >= 680 && h >= 600
        let normalWidth: CGFloat = roomy ? 480 : 380
        let normalHeight: CGFloat = roomy ? 620 : 480
        size = CGSize(width: min(w, expanded ? 560 : min(normalWidth, max(320, w - 44))),
                      height: min(h, expanded ? 740 : min(normalHeight, max(280, h - 44))))
        room = CGSize(width: w - size.width, height: h - size.height)
    }

    func origin(_ position: CGPoint, moving delta: CGSize = CGSize(width: 0, height: 0)) -> CGPoint {
        CGPoint(x: margin + min(room.width, max(0, room.width * position.x + delta.width)),
                y: margin + min(room.height, max(0, room.height * position.y + delta.height)))
    }

    /// The panel always rests at a side, and at the top or bottom when it is close to it.
    func snapped(_ position: CGPoint) -> CGPoint {
        let near = room.height > 0 ? 40 / room.height : 0
        return CGPoint(x: position.x < 0.5 ? 0 : 1,
                       y: position.y < near ? 0 : position.y > 1 - near ? 1 : position.y)
    }

    func moved(_ position: CGPoint, by delta: CGSize) -> CGPoint {
        let p = origin(position, moving: delta)
        return CGPoint(x: room.width > 0 ? (p.x - margin) / room.width : position.x,
                       y: room.height > 0 ? (p.y - margin) / room.height : position.y)
    }
}
