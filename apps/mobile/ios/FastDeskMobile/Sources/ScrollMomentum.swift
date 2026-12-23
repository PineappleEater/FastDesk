import Foundation
#if canImport(UIKit)
import UIKit
#endif

/// The remote desktop has no local content offset. Project the release velocity
/// like UIScrollView, then send the change in that distance each display frame.
/// https://developer.apple.com/videos/play/wwdc2018/803/
struct WheelProjection {
    private(set) var remaining: CGPoint
    let rate: CGFloat

    init(velocity: CGPoint, rate: CGFloat) {
        self.rate = rate
        let factor = rate / (1000 * (1 - rate))
        remaining = CGPoint(x: velocity.x * factor, y: velocity.y * factor)
    }

    init(distance: CGPoint, rate: CGFloat) {
        self.rate = rate
        remaining = distance
    }

    mutating func advance(seconds: TimeInterval) -> CGPoint {
        let before = remaining
        let fraction = CGFloat(pow(Double(rate), max(0, seconds) * 1000))
        remaining.x *= fraction
        remaining.y *= fraction
        return CGPoint(x: before.x - remaining.x, y: before.y - remaining.y)
    }
}

/// How far the page moves for a finger. Kept on this phone for every computer.
enum ScrollSpeed {
    static let key = "remote.scrollSpeed"
    static let range = 0.5...3.0
    /// The strip is short, so it covers more of the page than a finger on it would.
    static let strip: CGFloat = 2

    static var value: CGFloat {
        let saved = UserDefaults.standard.double(forKey: key)
        return saved == 0 ? 1 : CGFloat(min(range.upperBound, max(range.lowerBound, saved)))
    }
}

/// Whole wheel steps for a drag. Slow movement adds up instead of rounding away.
struct StripTravel {
    private var sent = 0

    mutating func step(to total: CGFloat) -> Int16 {
        let step = Int16(clamping: Int(total.rounded(.towardZero)) - sent)
        sent += Int(step)
        return step
    }
}

#if canImport(UIKit)
@MainActor
final class ScrollMomentum: NSObject {
    // Same wheel conversion as an iPad trackpad. Never apply inertia to
    // hardware wheel events: UIKit has already done that for indirect input.
    static let hardwareWheelPerPoint: CGFloat = 2.6
    static var wheelPerPoint: CGFloat { hardwareWheelPerPoint * ScrollSpeed.value }
    private var wheel: CGFloat = 0
    var emit: ((Int16, Int16) -> Void)?
    private var link: CADisplayLink?
    private var lastTime: CFTimeInterval = 0
    private var pending: WheelProjection?
    private var fraction = CGPoint.zero
    private var slide: ((CGPoint) -> Void)?

    var active: Bool { link != nil }

    func stop() {
        link?.invalidate()
        link = nil
        pending = nil
        fraction = .zero
        slide = nil
    }

    /// `slide` receives points instead of wheel steps, to move the picture before the page.
    func start(_ projection: WheelProjection, slide: ((CGPoint) -> Void)? = nil) {
        stop()
        guard !UIAccessibility.isReduceMotionEnabled,
              projection.remaining.x.isFinite, projection.remaining.y.isFinite else { return }
        pending = projection
        self.slide = slide
        wheel = Self.wheelPerPoint
        lastTime = CACurrentMediaTime()
        let next = CADisplayLink(target: self, selector: #selector(step(_:)))
        next.preferredFrameRateRange = CAFrameRateRange(minimum: 60, maximum: 120, preferred: 120)
        link = next
        next.add(to: .main, forMode: .common)
    }

    @objc private func step(_ frame: CADisplayLink) {
        guard var projection = pending else { stop(); return }
        let delta = projection.advance(seconds: frame.targetTimestamp - lastTime)
        lastTime = frame.targetTimestamp
        pending = projection
        if let slide {
            slide(delta)
        } else {
            fraction.x += delta.x * wheel
            fraction.y += delta.y * wheel
            let h = Int16(clamping: Int(fraction.x.rounded(.towardZero)))
            let v = Int16(clamping: Int(fraction.y.rounded(.towardZero)))
            fraction.x -= CGFloat(h)
            fraction.y -= CGFloat(v)
            if v != 0 || h != 0 { emit?(v, h) }
        }
        if max(abs(projection.remaining.x), abs(projection.remaining.y)) * wheel < 1 {
            stop()
        }
    }
}
#endif
