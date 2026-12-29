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

    var currentVelocity: CGPoint {
        let scale = rate > 0 && rate < 1 ? CGFloat(-1000.0 * log(Double(rate))) : 0
        return CGPoint(x: remaining.x * scale, y: remaining.y * scale)
    }

    mutating func advance(seconds: TimeInterval) -> CGPoint {
        let before = remaining
        let fraction = CGFloat(pow(Double(rate), max(0, seconds) * 1000))
        remaining.x *= fraction
        remaining.y *= fraction
        return CGPoint(x: before.x - remaining.x, y: before.y - remaining.y)
    }
}

/// Computes release velocity from raw touch samples (including 120 Hz coalesced touches)
/// without relying on UIPanGestureRecognizer, which misses sibling relay views cleanly.
struct ScrollVelocityTracker {
    private struct Sample {
        let y: CGFloat
        let time: TimeInterval
    }

    private var samples: [Sample] = []

    mutating func reset() {
        samples.removeAll(keepingCapacity: true)
    }

    mutating func begin(y: CGFloat, time: TimeInterval) {
        reset()
        add(y: y, time: time)
    }

    mutating func add(y: CGFloat, time: TimeInterval) {
        guard y.isFinite, time.isFinite else { return }
        if let last = samples.last {
            if time < last.time { return }
            if time == last.time {
                samples[samples.count - 1] = Sample(y: y, time: time)
                return
            }
        }
        samples.append(Sample(y: y, time: time))
        let cutoff = time - 0.11
        while samples.count > 2, let first = samples.first, first.time < cutoff {
            samples.removeFirst()
        }
        if samples.count > 24 {
            samples.removeFirst(samples.count - 24)
        }
    }

    func velocityY(endTime: TimeInterval) -> CGFloat {
        guard samples.count >= 2, endTime.isFinite, let last = samples.last else { return 0 }
        guard endTime - last.time <= 0.065 else { return 0 }

        var lastDir: CGFloat = 0
        var endIdx = samples.count - 1
        while endIdx > 0 {
            let d = samples[endIdx].y - samples[endIdx - 1].y
            if d != 0 {
                lastDir = d > 0 ? 1 : -1
                break
            }
            endIdx -= 1
        }
        guard lastDir != 0 else { return 0 }

        var startIdx = endIdx
        while startIdx > 0 && last.time - samples[startIdx - 1].time <= 0.09 {
            let d = samples[startIdx].y - samples[startIdx - 1].y
            if d * lastDir < 0 { break }
            startIdx -= 1
        }

        let first = samples[startIdx]
        let dy = last.y - first.y
        let dt = last.time - first.time
        guard dt >= 0.004, abs(dy) >= 2.0 else { return 0 }
        let v = dy / CGFloat(dt)
        guard abs(v) >= 60 else { return 0 }
        return min(max(v, -6000), 6000)
    }
}

#if canImport(UIKit)
@MainActor
final class ScrollMomentum: NSObject {
    // Same wheel conversion as an iPad trackpad. Never apply inertia to
    // hardware wheel events: UIKit has already done that for indirect input.
    static let hardwareWheelPerPoint: CGFloat = 2.6
    static func wheelPerPoint(_ mode: TouchControlMode) -> CGFloat { hardwareWheelPerPoint * ScrollSpeed.value(mode) }
    private var wheel: CGFloat = 0
    var emit: ((Int16, Int16) -> Void)?
    private var link: CADisplayLink?
    private var lastTime: CFTimeInterval = 0
    private var pending: WheelProjection?
    private var fraction = CGPoint.zero
    private var slide: ((CGPoint) -> Void)?

    var active: Bool { link != nil }
    var activeVelocity: CGPoint { pending?.currentVelocity ?? .zero }

    func stop() {
        link?.invalidate()
        link = nil
        pending = nil
        fraction = .zero
        slide = nil
    }

    /// `slide` receives points instead of wheel steps, to move the picture before the page.
    func start(_ projection: WheelProjection, wheel: CGFloat, slide: ((CGPoint) -> Void)? = nil) {
        stop()
        guard !UIAccessibility.isReduceMotionEnabled,
              projection.remaining.x.isFinite, projection.remaining.y.isFinite else { return }
        pending = projection
        self.slide = slide
        self.wheel = wheel
        lastTime = CACurrentMediaTime()
        let next = CADisplayLink(target: self, selector: #selector(step(_:)))
        next.preferredFrameRateRange = CAFrameRateRange(minimum: 60, maximum: 120, preferred: 120)
        link = next
        next.add(to: .main, forMode: .common)
    }

    @objc private func step(_ frame: CADisplayLink) {
        guard var projection = pending else { stop(); return }
        let dt = min(max(frame.targetTimestamp - lastTime, 0), 0.05)
        let delta = projection.advance(seconds: dt)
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
        if max(abs(projection.remaining.x), abs(projection.remaining.y)) * wheel < 0.5 {
            stop()
        }
    }
}
#endif
