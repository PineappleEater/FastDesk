import Foundation

/// Carries the picture from where it is to where it belongs, however often the goal changes on the
/// way. A critically damped spring keeps its speed when that happens, so nothing jumps or restarts.
struct PictureGlide {
    /// Settles in about a third of a second.
    static let calm: CGFloat = 15
    /// Keeps up with a mouse that crosses the screen in one stroke.
    static let quick: CGFloat = 30
    var rate = calm
    private(set) var shown: CGRect
    private var speed: (x: CGFloat, y: CGFloat, w: CGFloat, h: CGFloat) = (0, 0, 0, 0)

    init(from shown: CGRect) { self.shown = shown }

    /// A finger moves the picture meanwhile. The rest of the way stays the same.
    mutating func shift(from old: CGRect, to new: CGRect) {
        shown = CGRect(x: shown.minX + new.minX - old.minX, y: shown.minY + new.minY - old.minY,
                       width: max(1, shown.width + new.width - old.width), height: max(1, shown.height + new.height - old.height))
    }

    /// Returns false once the picture has arrived.
    mutating func advance(to goal: CGRect, seconds: TimeInterval) -> Bool {
        let dt = CGFloat(min(0.05, max(0, seconds)))
        let fade = CGFloat(exp(-Double(rate * dt)))
        func step(_ at: CGFloat, _ goal: CGFloat, _ speed: inout CGFloat) -> CGFloat {
            let away = at - goal
            let drive = speed + rate * away
            speed = (speed - rate * drive * dt) * fade
            return goal + (away + drive * dt) * fade
        }
        shown = CGRect(x: step(shown.minX, goal.minX, &speed.x), y: step(shown.minY, goal.minY, &speed.y),
                       width: step(shown.width, goal.width, &speed.w), height: step(shown.height, goal.height, &speed.h))
        let left = max(abs(shown.minX - goal.minX), abs(shown.minY - goal.minY), abs(shown.maxX - goal.maxX), abs(shown.maxY - goal.maxY))
        let fastest = max(abs(speed.x), abs(speed.y), abs(speed.w), abs(speed.h))
        guard left > 0.25 || fastest > 4 else {
            shown = goal
            return false
        }
        return true
    }
}
