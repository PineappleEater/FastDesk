import Foundation

@main
struct StreamStatusTests {
    static func main() {
        var sample = StreamStatusModel(ok: true, connected: true, stage: "streaming", frames_received: 1)
        let settings = sample.presentation(route: false)
        for tick in 1...120 {
            sample.frames_received = UInt64(tick * 60)
            sample.idr_frames = UInt64(tick)
            sample.live_fps = Float(tick)
            sample.bitrate_mbps = Float(tick)
            sample.rtt_ms = UInt32(tick)
            precondition(settings == sample.presentation(route: false))
            precondition(sample.presentation(route: true).rtt_ms == sample.rtt_ms)
        }
        sample.frames_received = 0
        precondition(settings != sample.presentation(route: false))
        sample.frames_received = 50
        sample.desktop_state = "lock_screen"
        precondition(settings != sample.presentation(route: false))
        sample.stage = "error"
        sample.status_text = "lost"
        precondition(sample.presentation(route: false).status_text == "lost")
        print("120 telemetry-only samples passed")
    }
}
