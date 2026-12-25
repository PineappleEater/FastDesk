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
        lines()
        print("120 telemetry-only samples passed")
    }

    static func lines() {
        let home = ["192.168.1.4:51820", "100.128.0.1:51820", "[fe80::1]:51820"]
        precondition(StreamLine.choices(addresses: home) == [.auto, .direct, .relay])
        for address in ["100.64.0.9:51820", "100.127.255.1:1", "[fd7a:115c:a1e0::5]:51820"] {
            precondition(StreamLine.choices(addresses: home + [address]) == StreamLine.allCases, address)
        }

        var line = LineStatusModel(chosen: "auto", relay_ms: 90)
        precondition(line.note == nil)
        line.direct = "trying"
        precondition(line.note == .tryingDirect)
        line.direct = "none"
        precondition(line.note == .noDirect)
        (line.direct, line.direct_ms, line.direct_lost_percent) = ("poor", 68, 41)
        precondition(line.note == .directLoses(41))
        (line.direct_ms, line.direct_lost_percent) = (180, 0)
        precondition(line.note == .directIsSlower)
        line.direct = "good"
        precondition(line.note == nil)
        // What the user asked for comes before what the phone core tries by itself.
        (line.chosen, line.failed, line.direct) = ("auto", "direct", "none")
        precondition(line.note == .failed(.direct))
        (line.chosen, line.failed, line.switching) = ("relay", "", true)
        precondition(line.note == .switching(.relay))
        line.switching = false
        precondition(line.note == nil)
        // The user stays on a direct route that drops packets, and is told so.
        (line.chosen, line.direct, line.direct_lost_percent) = ("direct", "poor", 41)
        precondition(line.note == .directLoses(41))

        let json = #"{"ok":true,"line":{"chosen":"auto","switching":false,"failed":"","relay_ms":90,"direct":"","direct_ms":null,"direct_lost_percent":null}}"#
        let status = try! JSONDecoder().decode(StreamStatusModel.self, from: Data(json.utf8))
        precondition(status.line == LineStatusModel(chosen: "auto", relay_ms: 90))
        // The panel shows the route. Elsewhere its changes must not redraw anything.
        precondition(status.presentation(route: false).line == nil && status.presentation(route: true).line != nil)
    }
}
