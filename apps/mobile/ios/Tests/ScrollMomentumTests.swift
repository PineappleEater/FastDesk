import Foundation
import CoreGraphics

@main
struct ScrollMomentumTests {
    static func main() {
        // Sample rates are test inputs. The client reads its rate from UIKit.
        for rate in [CGFloat(0.998), CGFloat(0.99)] {
            let velocity = CGPoint(x: -300, y: 1250)
            let expected = velocity.y * rate / (1000 * (1 - rate))
            for hz in [60, 90, 120] {
                var projection = WheelProjection(velocity: velocity, rate: rate)
                let initialSpeed = projection.currentVelocity
                precondition(abs(initialSpeed.y - velocity.y) / velocity.y < 0.015)
                var prevSpeed = abs(initialSpeed.y)
                var total = CGPoint.zero
                var last = CGFloat.infinity
                for _ in 0..<(3 * hz) {
                    let delta = projection.advance(seconds: 1.0 / Double(hz))
                    let speedNow = abs(projection.currentVelocity.y)
                    precondition(delta.x <= 0 && delta.y >= 0 && delta.y <= last)
                    precondition(speedNow <= prevSpeed + 0.0001)
                    prevSpeed = speedNow
                    last = delta.y
                    total.x += delta.x
                    total.y += delta.y
                }
                precondition(abs(total.y + projection.remaining.y - expected) < 0.0001)
                precondition(abs(total.x / total.y - velocity.x / velocity.y) < 0.0001)
                var single = WheelProjection(velocity: velocity, rate: rate)
                precondition(abs(single.advance(seconds: 3).y - total.y) < 0.0001)
            }
        }
        var rest = WheelProjection(velocity: .zero, rate: 0.998)
        precondition(rest.advance(seconds: 1) == .zero)
        precondition(rest.currentVelocity == .zero)

        // ScrollVelocityTracker: 120 Hz fast flick up & down
        var tracker = ScrollVelocityTracker()
        let step: TimeInterval = 1.0 / 120.0
        tracker.begin(y: 400, time: 1.0)
        for i in 1...10 {
            tracker.add(y: 400 - CGFloat(i) * 10, time: 1.0 + Double(i) * step)
        }
        let vUp = tracker.velocityY(endTime: 1.0 + 10 * step + 0.008)
        precondition(vUp < -1100 && vUp > -1300, "unexpected vUp=\(vUp)")

        tracker.begin(y: 100, time: 2.0)
        for i in 1...10 {
            tracker.add(y: 100 + CGFloat(i) * 12, time: 2.0 + Double(i) * step)
        }
        let vDown = tracker.velocityY(endTime: 2.0 + 10 * step + 0.008)
        precondition(vDown > 1350 && vDown < 1550, "unexpected vDown=\(vDown)")

        // Pause >= 70 ms before lift kills inertia
        precondition(tracker.velocityY(endTime: 2.0 + 10 * step + 0.075) == 0)

        // Mid-stroke direction reversal uses only post-reversal samples
        tracker.begin(y: 200, time: 3.0)
        for i in 1...5 {
            tracker.add(y: 200 + CGFloat(i) * 15, time: 3.0 + Double(i) * step)
        }
        let revStartY: CGFloat = 275
        for j in 1...4 {
            tracker.add(y: revStartY - CGFloat(j) * 10, time: 3.0 + Double(5 + j) * step)
        }
        let vRev = tracker.velocityY(endTime: 3.0 + 9 * step)
        precondition(vRev < -1100 && vRev > -1300, "unexpected vRev=\(vRev)")

        // Sub-threshold micro-movement yields 0
        tracker.begin(y: 500, time: 4.0)
        for i in 1...10 {
            tracker.add(y: 500 + CGFloat(i) * 0.25, time: 4.0 + Double(i) * step)
        }
        precondition(tracker.velocityY(endTime: 4.0 + 10 * step) == 0)

        print("Scroll projection, direction, velocity tracker and frame-rate checks passed")
    }
}
