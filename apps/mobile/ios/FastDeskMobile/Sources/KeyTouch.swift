import CoreGraphics
import Foundation

/// What a finger on a mouse key means. A key on glass cannot be felt, so resting a thumb on it,
/// brushing over it or swiping up from the edge of the screen must not click.
/// Keep it the same as `KeyTouch.kt`.
struct KeyTouch {
    enum Step { case nothing, press, release, click }

    /// A still finger holds the button down after this long, for dragging with another finger.
    static let holdAfter: TimeInterval = 0.25
    /// A finger that slides further than this did not mean the key.
    static let slop: CGFloat = 10
    /// How long a click keeps the button down. Some programs look at the button only once per picture.
    static let click: TimeInterval = 0.05

    private var start: CGPoint?
    private(set) var held = false

    /// On the key and not sliding away: worth showing.
    var touched: Bool { held || start != nil }

    mutating func began(at point: CGPoint) {
        start = point
        held = false
    }

    mutating func moved(to point: CGPoint) {
        guard !held, let start, hypot(point.x - start.x, point.y - start.y) > Self.slop else { return }
        self.start = nil
    }

    mutating func rested() -> Step {
        guard start != nil, !held else { return .nothing }
        held = true
        return .press
    }

    mutating func ended() -> Step {
        defer { self = KeyTouch() }
        return held ? .release : start != nil ? .click : .nothing
    }

    /// The system took the finger away, for example to go to the home screen.
    mutating func cancelled() -> Step {
        defer { self = KeyTouch() }
        return held ? .release : .nothing
    }
}
