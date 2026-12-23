import Foundation

struct ConnectionEvent: Codable, Equatable {
    let ms: UInt64
    let kind: String
    let detail: String
}

struct StreamStatusModel: Codable, Equatable {
    var connection_events: [ConnectionEvent]?
    var ok: Bool
    var running: Bool?
    var connected: Bool?
    var stage: String?
    var status_text: String?
    var last_error: String?
    var codec: String?
    var is_hevc: Bool?
    var width: UInt32?
    var height: UInt32?
    var target_fps: UInt32?
    var live_fps: Float?
    var bitrate_mbps: Float?
    var rtt_ms: UInt32?
    var frames_received: UInt64?
    var idr_frames: UInt64?
    var engine: String?
    var link_mode: String?
    var display_mode: String?
    var active_display_id: String?
    var desktop_state: String?
    var video_health: String?
    var core_fallback_recommended: Bool?
    var host_refused: Bool?
    var taken_over_by: String?
    var clipboard_waiting: Bool?
    var error: String?

    /// The stream loop still sees every sample. Publish only changes that
    /// affect a visible control. A running frame count is a first-frame flag here.
    func presentation(hud: Bool, route: Bool) -> Self {
        var visible = self
        visible.connection_events = nil
        visible.clipboard_waiting = nil
        visible.frames_received = (frames_received ?? 0) > 0 ? 1 : 0
        visible.idr_frames = nil
        if connected == true && stage != "error" && stage != "stopped" {
            visible.status_text = nil
        }
        if !hud {
            visible.live_fps = nil
            visible.bitrate_mbps = nil
        }
        if !route { visible.rtt_ms = nil }
        return visible
    }

    var isCoreEngine: Bool {
        (engine ?? "").lowercased() == "core"
    }

    var engineBadgeLabel: String {
        switch (engine ?? "").lowercased() {
        case "core": return "Core"
        case "moonlight": return "Apollo"
        default: return ""
        }
    }
}
