import CoreGraphics
import Foundation

/// Enlarges the picture around the pointer while the user moves it or types.
struct AutoFocus {
    // The names under which earlier versions stored the choice.
    static let enabledKey = "voice.focusEnabled", scaleKey = "voice.focusScale"
    static let followKey = "remote.followPointer", followStyleKey = "remote.followStyle"
    /// The whole picture returns soon after the finger lifts, but not between two strokes on the pad.
    static let delay: TimeInterval = 0.7
    static let typingDelay: TimeInterval = 2.5
    /// Whether an enlarged picture moves along with the mouse and the caret.
    static var follows: Bool { UserDefaults.standard.object(forKey: followKey) as? Bool ?? true }
    static var followStyle: FollowStyle {
        UserDefaults.standard.string(forKey: followStyleKey).flatMap(FollowStyle.init) ?? .always
    }
    var pointer = CGPoint(x: 0.5, y: 0.5)

    mutating func move(x: CGFloat, y: CGFloat, relative: Bool) {
        let origin = relative ? pointer : CGPoint(x: 0, y: 0)
        pointer = CGPoint(x: min(1, max(0, origin.x + x)), y: min(1, max(0, origin.y + y)))
    }

    func pan(fit: CGSize, zoom: CGFloat) -> CGPoint {
        CGPoint(x: (0.5 - pointer.x) * fit.width * zoom,
                y: (0.5 - pointer.y) * fit.height * zoom)
    }
}
