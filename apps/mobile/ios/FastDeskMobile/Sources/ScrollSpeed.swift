import Foundation

/// How far the page moves for a finger. Kept on this phone for every computer, and separately
/// for each input mode: a finger on the full screen travels much further than one on a small pad.
enum ScrollSpeed {
    static let range = 0.25...3.0
    /// Between the two system rates. The page settles sooner than in a phone app,
    /// because the remote picture follows a moment later.
    static let coast: CGFloat = 0.9965
    /// An enlarged picture is only a few screens wide, so it settles sooner than a page.
    static let pictureCoast: CGFloat = 0.995
    /// The strip is short, so it covers more of the page than a finger on it would.
    static let strip: CGFloat = 2

    static func key(_ mode: TouchControlMode) -> String {
        switch mode {
        case .directTouch: return "remote.scrollSpeed"
        case .trackpadRelative: return "remote.scrollSpeed.pad"
        case .fullTrackpad: return "remote.scrollSpeed.full"
        }
    }

    static func standard(_ mode: TouchControlMode) -> Double { mode == .fullTrackpad ? 0.5 : 1 }

    static func value(_ mode: TouchControlMode) -> CGFloat {
        let saved = UserDefaults.standard.double(forKey: key(mode))
        return CGFloat(saved == 0 ? standard(mode) : min(range.upperBound, max(range.lowerBound, saved)))
    }
}

/// How far the mouse goes for a finger on a trackpad. The setting of the computer has no part in it,
/// because the phone says where the mouse is.
enum PointerSpeed {
    static let key = "remote.pointerSpeed"
    static let range = 0.5...2.0
    static var value: Double {
        let saved = UserDefaults.standard.double(forKey: key)
        return saved == 0 ? 1 : min(range.upperBound, max(range.lowerBound, saved))
    }
}
