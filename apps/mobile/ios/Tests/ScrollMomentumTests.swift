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
                var total = CGPoint.zero
                var last = CGFloat.infinity
                for _ in 0..<(3 * hz) {
                    let delta = projection.advance(seconds: 1.0 / Double(hz))
                    precondition(delta.x <= 0 && delta.y >= 0 && delta.y <= last)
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
        print("Scroll projection, direction and frame-rate checks passed")
    }
}
