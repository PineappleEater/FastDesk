import Foundation

/// When to try again after a desktop drops or does not open. `ReconnectPlan.kt` follows the same steps.
struct ReconnectPlan {
    static let steps: [Double] = [0, 1, 2, 4]
    static let longest: Double = 8
    /// Several minutes with the app open and the network up. After that the
    /// computer is most likely off, and the screen offers a manual retry.
    static let limit = 20
    /// A computer that just started or woke up may need a moment. Do not wait longer for one that is off.
    static let firstLimit = 3

    private var tries = 0

    /// Seconds before the next try, or nil to stop trying.
    mutating func next(opened: Bool = true) -> Double? {
        guard tries < (opened ? Self.limit : Self.firstLimit) else { return nil }
        defer { tries += 1 }
        return tries < Self.steps.count ? Self.steps[tries] : Self.longest
    }

    mutating func reset() { tries = 0 }

    /// A returning network, a reopened app or Try now ends the wait early.
    /// Without a network, try rarely in case the system reports it wrongly.
    static func due(waited: Double, delay: Double, online: Bool, visible: Bool, nudged: Bool) -> Bool {
        guard visible else { return false }
        return online ? nudged || waited >= delay : waited >= 30
    }
}
