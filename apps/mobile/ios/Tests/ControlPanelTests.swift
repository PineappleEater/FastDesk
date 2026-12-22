import CoreGraphics
import Foundation

@main
struct ControlPanelTests {
    static func main() {
        let center = CGPoint(x: 0.5, y: 0.5)
        for bounds in [CGSize(width: 320, height: 568), CGSize(width: 430, height: 900),
                       CGSize(width: 860, height: 350), CGSize(width: 1024, height: 1366),
                       CGSize(width: 500, height: 320), CGSize(width: 0, height: 0)] {
            for expanded in [false, true] {
                let panel = ControlPanelPlacement(in: bounds, expanded: expanded)
                for x: CGFloat in [-2000, 0, 28, 2000] {
                    for y: CGFloat in [-2000, 0, 48, 2000] {
                        let delta = CGSize(width: x, height: y)
                        let drag = panel.origin(center, moving: delta)
                        let end = panel.origin(panel.moved(center, by: delta))
                        precondition(drag.x >= 0 && drag.y >= 0)
                        precondition(drag.x + panel.size.width <= bounds.width)
                        precondition(drag.y + panel.size.height <= bounds.height)
                        precondition(abs(end.x - drag.x) < 0.001 && abs(end.y - drag.y) < 0.001)
                        // Released, it rests at a side and stays there.
                        let rest = panel.snapped(panel.moved(center, by: delta))
                        precondition(rest.x == 0 || rest.x == 1)
                        precondition((0...1).contains(rest.y) && panel.snapped(rest) == rest)
                    }
                }
            }
        }

        var sample = StreamStatusModel(ok: true, connected: true, stage: "streaming", frames_received: 1)
        let settings = sample.presentation(hud: false, route: false)
        for tick in 1...120 {
            sample.frames_received = UInt64(tick * 60)
            sample.idr_frames = UInt64(tick)
            sample.live_fps = Float(tick)
            sample.bitrate_mbps = Float(tick)
            sample.rtt_ms = UInt32(tick)
            precondition(settings == sample.presentation(hud: false, route: false))
            precondition(sample.presentation(hud: true, route: true).live_fps == sample.live_fps)
            precondition(sample.presentation(hud: false, route: true).rtt_ms == sample.rtt_ms)
        }
        sample.frames_received = 0
        precondition(settings != sample.presentation(hud: false, route: false))
        sample.frames_received = 50
        sample.desktop_state = "lock_screen"
        precondition(settings != sample.presentation(hud: false, route: false))
        sample.stage = "error"
        sample.status_text = "lost"
        precondition(sample.presentation(hud: false, route: false).status_text == "lost")
        print("192 panel positions and 120 telemetry-only samples passed")
    }
}
