import Foundation
import SwiftUI

enum ThemePreference: String, CaseIterable, Codable {
    case system
    case light
    case dark

    var label: String {
        switch self {
        case .system: return "跟随系统"
        case .light: return "浅色"
        case .dark: return "深色"
        }
    }

    var colorScheme: ColorScheme? {
        switch self {
        case .system: return nil
        case .light: return .light
        case .dark: return .dark
        }
    }

    var iconName: String {
        switch self {
        case .system: return "circle.lefthalf.filled"
        case .light: return "sun.max.fill"
        case .dark: return "moon.fill"
        }
    }
}

enum TouchControlMode: Int, CaseIterable {
    case directTouch = 1
    case trackpadRelative = 0

    var title: String {
        switch self {
        case .directTouch: return "触摸控制"
        case .trackpadRelative: return "触控板鼠标"
        }
    }

    var shortTitle: String {
        switch self {
        case .directTouch: return "触摸"
        case .trackpadRelative: return "鼠标"
        }
    }
}

enum StreamPreset: String, CaseIterable, Identifiable {
    case trueColorOffice = "true_color_office"
    case smoothLowBandwidth = "smooth_low_bandwidth"
    case lowLatencyGaming = "low_latency_gaming"

    var id: String { rawValue }

    var title: String {
        switch self {
        case .trueColorOffice: return "真彩办公"
        case .smoothLowBandwidth: return "低带宽流畅"
        case .lowLatencyGaming: return "低延迟高帧"
        }
    }

    var subtitle: String {
        switch self {
        case .trueColorOffice: return "HEVC 10-bit 4:4:4 · 80 Mbps"
        case .smoothLowBandwidth: return "HEVC 4:2:0 · 20 Mbps · 60 Hz"
        case .lowLatencyGaming: return "120 Hz · 极低抖动缓冲"
        }
    }

    var defaultFps: Int {
        switch self {
        case .smoothLowBandwidth: return 60
        case .trueColorOffice, .lowLatencyGaming: return 120
        }
    }

    var defaultChroma444: Bool {
        self == .trueColorOffice
    }
}

struct WorkspaceConfig: Codable, Equatable {
    var passphrase: String
    var rendezvousURL: String
    var relayURL: String
    var inviteCode: String
    var trustToken: String

    static let `default` = WorkspaceConfig(
        passphrase: "",
        rendezvousURL: "",
        relayURL: "",
        inviteCode: "",
        trustToken: ""
    )
}

struct QrPayloadModel: Codable {
    var v: Int
    var passphrase: String
    var rendezvous_url: String
    var relay_url: String
    var invite_code: String
    var peer_endpoint_id: String?
    var peer_name: String?
    var peer_os: String?
    var peer_direct_addrs: [String]?
    var peer_media_port: UInt16?
    var peer_sidecar_port: UInt16?
}

struct RelayConfigModel: Codable {
    var v: Int
    var relay_url: String
    var rendezvous_url: String
    var access_token: String
    var region_label: String
}

struct SidecarHealthModel: Codable {
    var ok: Bool
    var os: String?
    var hostname: String?
    var version: String?
    var media_ready: Bool?
    var apollo_managed: Bool?
    var host_mode: Bool?
    var media_engine: String?
    var media_port: UInt16?
    var error: String?
}

struct PeerDevice: Codable, Identifiable, Equatable {
    var device_id: String
    var hostname: String
    var os: String
    var endpoint_id: String
    var direct_addrs: [String]
    var relay_url: String
    var media_port: UInt16
    var sidecar_port: UInt16
    var codec_summary: String
    var ssh_user: String
    var media_ready: Bool?
    var media_engine: String?
    var updated_at: UInt64
    var online: Bool
    var link_mode: String
    var rtt_ms: UInt32?

    var id: String { device_id }

    var isMediaReady: Bool { media_ready ?? true }

    static func fromQrPayload(_ qr: QrPayloadModel) -> PeerDevice? {
        guard let ep = qr.peer_endpoint_id?.trimmingCharacters(in: .whitespacesAndNewlines),
              !ep.isEmpty
        else { return nil }
        let name = (qr.peer_name ?? "").trimmingCharacters(in: .whitespacesAndNewlines)
        let osStr = (qr.peer_os ?? "").trimmingCharacters(in: .whitespacesAndNewlines)
        let addrs = qr.peer_direct_addrs ?? []
        let mediaPort = (qr.peer_media_port ?? 0) == 0 ? 27989 : (qr.peer_media_port ?? 27989)
        let sidecarPort = (qr.peer_sidecar_port ?? 0) == 0 ? 27995 : (qr.peer_sidecar_port ?? 27995)
        let isMac = osStr.lowercased().contains("mac") || osStr.lowercased().contains("darwin")
        return PeerDevice(
            device_id: "qr-\(ep.prefix(12))",
            hostname: name.isEmpty ? "FastDesk-\(ep.prefix(6))" : name,
            os: osStr.isEmpty ? "Desktop" : osStr,
            endpoint_id: ep,
            direct_addrs: addrs,
            relay_url: qr.relay_url,
            media_port: mediaPort,
            sidecar_port: sidecarPort,
            codec_summary: isMac ? "HEVC 10-bit 4:4:4 · macOS" : "HEVC 10-bit 4:4:4",
            ssh_user: "",
            media_ready: nil,
            media_engine: nil,
            updated_at: UInt64(Date().timeIntervalSince1970),
            online: true,
            link_mode: addrs.isEmpty ? "relay" : "direct",
            rtt_ms: nil
        )
    }

    var linkBadgeText: String {
        if !online { return "离线" }
        switch link_mode {
        case "lan":
            return rtt_ms.map { "局域网直连 \($0)ms" } ?? "局域网直连"
        case "campus":
            return rtt_ms.map { "校园网直连 \($0)ms" } ?? "校园网直连"
        case "relay":
            return rtt_ms.map { "加密中继 \($0)ms" } ?? "加密中继"
        default:
            return rtt_ms.map { "P2P 直连 \($0)ms" } ?? "P2P 直连"
        }
    }

    var linkBadgeColor: Color {
        if !online { return .secondary }
        switch link_mode {
        case "lan", "campus": return Color(red: 0.09, green: 0.64, blue: 0.29)
        case "relay": return Color(red: 0.85, green: 0.47, blue: 0.02)
        default: return Color(red: 0.15, green: 0.39, blue: 0.92)
        }
    }

    var osSymbolName: String {
        switch os.lowercased() {
        case "windows": return "desktopcomputer"
        case "macos": return "laptopcomputer"
        case "linux": return "server.rack"
        default: return "display"
        }
    }
}

struct TunnelConnectionInfo: Codable, Equatable {
    var session_id: UInt64
    var peer_endpoint_id: String
    var link_mode: String
    var rtt_ms: UInt32
    var local_sidecar_port: UInt16
    var local_media_http_port: UInt16
    var local_media_https_port: UInt16
    var local_rtsp_port: UInt16
    var local_video_udp_port: UInt16
    var local_control_udp_port: UInt16
    var local_audio_udp_port: UInt16

    var sidecarBaseURL: String {
        "http://127.0.0.1:\(local_sidecar_port)"
    }
}

struct PreviewPayload: Codable {
    var ok: Bool
    var source: String?
    var mime: String?
    var data_base64: String?
    var sha256: String?
    var error: String?
}

struct RemoteFileEntry: Codable, Identifiable {
    var name: String
    var path: String
    var is_dir: Bool
    var size: UInt64
    var modified_ts: UInt64

    var id: String { path }

    var formattedSize: String {
        if is_dir { return "文件夹" }
        if size < 1024 { return "\(size) B" }
        if size < 1024 * 1024 { return String(format: "%.1f KB", Double(size) / 1024.0) }
        return String(format: "%.1f MB", Double(size) / (1024.0 * 1024.0))
    }
}

struct RemoteDirListing: Codable {
    var ok: Bool
    var current_dir: String?
    var parent_dir: String?
    var entries: [RemoteFileEntry]?
    var error: String?
}

struct ClipboardPayloadItem: Codable {
    var kind: String
    var sha256: String
    var text: String?
    var png_base64: String?
}

struct ClipboardFetchResponse: Codable {
    var ok: Bool
    var changed: Bool?
    var payload: ClipboardPayloadItem?
    var error: String?
}

struct ClipHistoryRecord: Identifiable {
    var id: String
    var direction: String
    var kind: String
    var preview: String
    var timeString: String
}

struct DisplayScaleInfo: Codable {
    var ok: Bool
    var percent: UInt32?
    var recommended: UInt32?
    var available: [UInt32]?
    var error: String?
}

struct StreamSessionOptions: Equatable {
    var preset: StreamPreset = .trueColorOffice
    var resolutionWidth: Int = 2560
    var resolutionHeight: Int = 1600
    var fps: Int = 120
    var chroma444: Bool = true
    var privacyScreen: Bool = true
    var localAudioMuted: Bool = false
    var hostAudioMuted: Bool = false
    var dpiPercent: UInt32 = 150
    var touchMode: TouchControlMode = .directTouch
    var dragLock: Bool = false

    var bitrateKbps: UInt32 {
        switch preset {
        case .trueColorOffice: return 60000
        case .lowLatencyGaming: return 45000
        case .smoothLowBandwidth: return 18000
        }
    }
}

struct StreamStartRequestModel: Codable {
    var host_ip: String
    var media_http_port: UInt16
    var media_https_port: UInt16
    var rtsp_port: UInt16
    var sidecar_base_url: String
    var trust_token: String
    var device_name: String
    var storage_dir: String?
    var width: UInt32
    var height: UInt32
    var fps: UInt32
    var bitrate_kbps: UInt32
    var chroma444: Bool
    var virtual_display: Bool
    var wire_format: UInt8
}

struct StreamStatusModel: Codable, Equatable {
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
    var error: String?
}

enum DecodedInputEvent: Equatable {
    case mouseMoveRel(dx: Int16, dy: Int16)
    case mouseMoveAbs(x: Int16, y: Int16, refW: Int16, refH: Int16)
    case mouseButton(pressed: Bool, button: UInt8)
    case highResScroll(deltaV: Int16, deltaH: Int16)
    case keyboard(vk: Int16, down: Bool, modifiers: UInt8)
    case viewportChanged(zoom: Float, panX: Float, panY: Float)
}
