import Foundation
import Security
import SwiftUI

enum ThemePreference: String, CaseIterable, Codable {
    case system
    case light
    case dark

    var label: String {
        switch self {
        case .system: return mobileActionLabel("跟随系统", "System")
        case .light: return mobileActionLabel("浅色", "Light")
        case .dark: return mobileActionLabel("深色", "Dark")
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
    case fullTrackpad = 2

    /// The pad is below the picture in portrait and beside it in landscape.
    func name(landscape: Bool) -> String {
        switch self {
        case .directTouch: return mobileActionLabel("直接触控", "Direct touch")
        case .trackpadRelative:
            return landscape ? mobileActionLabel("右侧触控板", "Trackpad") : mobileActionLabel("下方触控板", "Trackpad")
        case .fullTrackpad: return mobileActionLabel("全屏触控板", "Full trackpad")
        }
    }
}

enum DisplayModeOption: String, CaseIterable, Codable, Identifiable {
    case superScreen = "super_screen"
    case physical = "physical"
    case physicalPrivacy = "physical_privacy"
    case virtualExtended = "virtual_extended"

    var id: String { rawValue }

    var title: String {
        switch self {
        case .superScreen: return mobileActionLabel("虚拟显示器", "Virtual")
        case .physical: return mobileActionLabel("电脑自己的", "Computer’s own")
        case .physicalPrivacy: return mobileActionLabel("电脑自己的，防窥", "Computer’s own, private")
        case .virtualExtended: return mobileActionLabel("两种都用", "Both")
        }
    }

    var usesVirtualDisplay: Bool {
        self == .superScreen || self == .virtualExtended
    }

    var hidesPhysicalDisplays: Bool {
        self == .superScreen || self == .physicalPrivacy
    }
}

enum StreamBackdrop: String, CaseIterable, Identifiable {
    static let key = "remote.backdrop"

    case gray = "gray"
    case black = "black"

    var id: String { rawValue }

    var title: String {
        switch self {
        case .gray: return mobileActionLabel("灰色", "Gray")
        case .black: return mobileActionLabel("纯黑", "Black")
        }
    }

    var color: Color {
        self == .black ? .black : Color(uiColor: .systemGray6)
    }

    var uiColor: UIColor {
        self == .black ? .black : .systemGray6
    }
}

enum StreamQualityChoices {
    static let fpsOptions: [Int] = [30, 60, 120, 144]
    static let bitrateOptions: [UInt32] = [0, 8_000, 15_000, 30_000, 50_000, 80_000, 120_000, 200_000]

    static func bitrateLabel(_ kbps: UInt32) -> String {
        kbps == 0 ? mobileActionLabel("自动", "Auto") : "\(kbps / 1000) Mbps"
    }
}

enum StreamPreset: String, CaseIterable, Identifiable {
    case custom = "custom"
    case smoothLowBandwidth = "smooth_low_bandwidth"
    case balanced = "balanced"
    case trueColorOffice = "true_color_office"

    var id: String { rawValue }

    var title: String {
        switch self {
        case .custom: return mobileActionLabel("自定义", "Custom")
        case .smoothLowBandwidth: return mobileActionLabel("流畅", "Smooth")
        case .balanced: return mobileActionLabel("均衡", "Balanced")
        case .trueColorOffice: return mobileActionLabel("清晰", "Sharp")
        }
    }

    static func fromSaved(_ raw: String) -> (preset: StreamPreset, migratedHighFps: Bool) {
        if raw == "low_latency_gaming" { return (.custom, true) }
        return (StreamPreset(rawValue: raw) ?? .balanced, false)
    }

    var defaultFps: Int {
        switch self {
        case .custom, .balanced, .trueColorOffice, .smoothLowBandwidth: return 60
        }
    }

    var defaultBitrateKbps: UInt32 {
        switch self {
        case .smoothLowBandwidth: return 8_000
        case .custom, .balanced, .trueColorOffice: return 0
        }
    }

    var resolution: (width: Int, height: Int) {
        switch self {
        case .trueColorOffice: return (3024, 1890)
        case .smoothLowBandwidth: return (1280, 720)
        case .custom, .balanced: return (2560, 1600)
        }
    }

    var defaultChroma444: Bool {
        self == .trueColorOffice
    }

    /// Windows scaling. On a phone, a sharper picture must not make the buttons smaller.
    @MainActor var scaling: UInt32 {
        resolution.width > 1920 && UIDevice.current.userInterfaceIdiom == .phone ? 200 : 150
    }

    /// The connection sets the limit by itself. Mobile data also costs money.
    func bitrateKbps(on network: String, fps: Int = 60) -> UInt32 {
        let metered = network == "cellular"
        switch self {
        case .balanced: return metered ? 20_000 : 200_000
        case .trueColorOffice: return metered ? 60_000 : 200_000
        case .custom:
            if fps >= 120 { return metered ? 45_000 : 200_000 }
            return metered ? 20_000 : 200_000
        case .smoothLowBandwidth: return 8_000
        }
    }
}

struct WorkspaceConfig: Codable, Equatable {
    var passphrase: String
    var rendezvousURL: String
    var relayURL: String
    var inviteCode: String
    var trustToken: String
    var deviceGroupID: String? = nil

    var groupID: String { deviceGroupID ?? "" }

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
    var device_group_id: String? = nil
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
    var mac_addrs: [String]?
    var updated_at: UInt64
    var online: Bool
    var lastSeenOnline: Bool?
    var link_mode: String
    var rtt_ms: UInt32?

    var id: String { endpoint_id.isEmpty ? device_id : endpoint_id }

    var isMediaReady: Bool { media_ready ?? true }

    var isWindows: Bool { isWindowsDesktop(os) }

    var isMacOS: Bool {
        let lower = os.lowercased()
        return lower.contains("mac") || lower.contains("darwin")
    }

    var effectiveMacAddrs: [String] {
        (mac_addrs ?? [])
            .map { $0.trimmingCharacters(in: .whitespacesAndNewlines) }
            .filter { !$0.isEmpty }
    }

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
            mac_addrs: [],
            updated_at: UInt64(Date().timeIntervalSince1970),
            online: true,
            lastSeenOnline: true,
            link_mode: addrs.isEmpty ? "relay" : "direct",
            rtt_ms: nil
        )
    }

    var linkBadgeText: String {
        if !online { return mobileActionLabel("离线", "Offline") }
        return mobileRouteLabel(mode: link_mode, rttMs: rtt_ms)
    }

    var osSymbolName: String {
        let lower = os.lowercased()
        if isWindows { return "desktopcomputer" }
        if lower.contains("mac") || lower.contains("darwin") { return "laptopcomputer" }
        if lower.contains("linux") { return "server.rack" }
        return "display"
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
        if is_dir { return mobileActionLabel("文件夹", "Folder") }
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
    var preset: StreamPreset = .balanced
    var resolutionWidth: Int = 2560
    var resolutionHeight: Int = 1600
    var fps: Int = 60
    var bitrateKbps: UInt32 = 0
    var chroma444: Bool = false
    var displayMode: DisplayModeOption = .superScreen
    var targetDisplayId: String? = nil
    var privacyScreen: Bool = true
    var localAudioMuted: Bool = false
    var hostAudioMuted: Bool = false
    var dpiPercent: UInt32 = 150
    var touchMode: TouchControlMode = .directTouch

    func effectiveBitrateKbps(on network: String) -> UInt32 {
        bitrateKbps > 0 ? bitrateKbps : preset.bitrateKbps(on: network, fps: fps)
    }

    func saveAsDefaults() {
        let defaults = UserDefaults.standard
        defaults.set(preset.rawValue, forKey: "remote.quality")
        defaults.set(fps, forKey: "remote.fps")
        defaults.set(Int(bitrateKbps), forKey: "remote.bitrateKbps")
        defaults.set(chroma444, forKey: "remote.chroma444")
        defaults.set(resolutionWidth, forKey: "remote.resolutionWidth")
        defaults.set(resolutionHeight, forKey: "remote.resolutionHeight")
    }

    @MainActor static func homeDefaults() -> Self {
        let defaults = UserDefaults.standard
        let saved = defaults.string(forKey: "remote.quality") ?? ""
        let (preset, migratedHighFps) = StreamPreset.fromSaved(saved)
        var options = Self()
        options.preset = preset
        if migratedHighFps {
            options.fps = 120
            options.resolutionWidth = 2560
            options.resolutionHeight = 1440
            options.bitrateKbps = 0
            options.chroma444 = false
            options.dpiPercent = 200
            options.saveAsDefaults()
        } else if preset == .custom {
            let savedFps = defaults.integer(forKey: "remote.fps")
            options.fps = StreamQualityChoices.fpsOptions.contains(savedFps) ? savedFps : 60
            let savedBitrate = defaults.integer(forKey: "remote.bitrateKbps")
            let br = savedBitrate > 0 ? UInt32(savedBitrate) : 0
            options.bitrateKbps = StreamQualityChoices.bitrateOptions.contains(br) ? br : 0
            options.chroma444 = defaults.bool(forKey: "remote.chroma444")
            let savedW = defaults.integer(forKey: "remote.resolutionWidth")
            let savedH = defaults.integer(forKey: "remote.resolutionHeight")
            options.resolutionWidth = savedW >= 640 ? savedW : preset.resolution.width
            options.resolutionHeight = savedH >= 480 ? savedH : preset.resolution.height
            options.dpiPercent = options.resolutionWidth > 1920 && UIDevice.current.userInterfaceIdiom == .phone ? 200 : 150
        } else {
            options.fps = preset.defaultFps
            options.bitrateKbps = preset.defaultBitrateKbps
            options.chroma444 = preset.defaultChroma444
            options.resolutionWidth = preset.resolution.width
            options.resolutionHeight = preset.resolution.height
            options.dpiPercent = preset.scaling
        }
        let fitWindow = defaults.object(forKey: "remote.fitWindow") as? Bool ?? true
        if !fitWindow {
            options.displayMode = .physical
            options.privacyScreen = false
        }
        return options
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

struct CoreStreamStartRequestModel: Codable {
    var passphrase: String
    var peer_endpoint_id: String
    var direct_addrs: [String]
    var relay_url: String?
    var invite_code: String?
    var secret_key_hex: String?
    var client_name: String
    var client_os: String?
    var width: UInt32
    var height: UInt32
    var fps: UInt32
    var bitrate_kbps: UInt32
    var codec: String
    var chroma444: Bool
    var ten_bit: Bool
    var color_full_range: Bool
    var display_mode: String?
    var virtual_display: Bool?
    var privacy_screen: Bool?
    var dpi_percent: UInt32?
    var target_display_id: String?
    var vfr_enabled: Bool?
    var fec_group_size: UInt8?
    var unlock_password: String?
    var wire_format: UInt8
    var automatic: Bool
    /// Only for the note about a lost connection in the computer's log.
    var network: String?
    var line: String
    var fallback_moonlight: StreamStartRequestModel?
}

struct RemoteDisplayInfo: Codable, Identifiable, Equatable {
    var id: String
    var name: String
    var width: UInt32
    var height: UInt32
    var fps: UInt32
    var left: Int32
    var top: Int32
    var bounds_width: UInt32?
    var bounds_height: UInt32?
    var is_primary: Bool
    var is_virtual: Bool
    var enabled: Bool?

    var isEnabled: Bool { enabled ?? true }

    var resolutionLabel: String {
        "\(width)×\(height) · \(fps)Hz"
    }
}

struct CoreConnectResult: Codable, Equatable {
    var ok: Bool
    var session_gen: UInt64?
    var session_id: UInt64?
    var host_name: String?
    var host_os: String?
    var codec: String?
    var width: UInt32?
    var height: UInt32?
    var fps: UInt32?
    var link_mode: String?
    var rtt_ms: UInt32?
    var display_mode: String?
    var active_display_id: String?
    var displays: [RemoteDisplayInfo]?
    var supports_virtual_display: Bool?
    var supports_privacy_screen: Bool?
    var supports_microphone: Bool?
    var pre_unlock_attempted: Bool?
    var pre_unlock_ok: Bool?
    var deferred_display_pending: Bool?
    var fallback_recommended: Bool?
    var error: String?
}

struct CoreDisplaysSnapshotModel: Codable, Equatable {
    var ok: Bool
    var active: Bool?
    var session_id: UInt64?
    var host_name: String?
    var host_os: String?
    var displays: [RemoteDisplayInfo]?
    var active_display_id: String?
    var display_mode: String?
    var codec: String?
    var width: UInt32?
    var height: UInt32?
    var fps: UInt32?
    var dpi_percent: UInt32?
    var privacy_screen: Bool?
    var supports_virtual_display: Bool?
    var supports_privacy_screen: Bool?
    var supports_microphone: Bool?
    var mic_active: Bool?
    var mic_device: String?
    var mic_message: String?
    var desktop_state: String?
    var last_unlock_ok: Bool?
    var last_unlock_message: String?
    var error: String?
}

struct CoreMicResp: Codable {
    var ok: Bool
    var active: Bool?
    var device_name: String?
    var message: String?
    var error: String?
}

struct TerminalSessionInfo: Codable, Identifiable, Equatable {
    var id: String
    var title: String?
    var shell: String?
    var cwd: String?
    var cols: UInt16?
    var rows: UInt16?
    var alive: Bool?
    var exit_code: Int32?
    var created_at_ms: UInt64?
    var last_activity_ms: UInt64?
    var attached_clients: Int?
    var total_bytes: UInt64?

    var isAlive: Bool { alive ?? true }

    var displayTitle: String {
        let trimmedTitle = (title ?? "").trimmingCharacters(in: .whitespacesAndNewlines)
        if !trimmedTitle.isEmpty { return trimmedTitle }
        let trimmedShell = (shell ?? "").trimmingCharacters(in: .whitespacesAndNewlines)
        if !trimmedShell.isEmpty { return trimmedShell }
        return "Shell"
    }
}

struct TerminalListResponse: Codable {
    var ok: Bool
    var host_os: String?
    var default_shell: String?
    var available_shells: [String]?
    var sessions: [TerminalSessionInfo]?
    var error: String?
}

struct TerminalOutputPage: Codable {
    var ok: Bool
    var data: String?
    var data_b64: String?
    var data_base64: String?
    var next_offset: UInt64?
    var truncated: Bool?
    var alive: Bool?
    var exit_code: Int32?
    var cols: UInt16?
    var rows: UInt16?
    var error: String?

    var decodedText: String {
        if let d = data, !d.isEmpty { return d }
        let rawB64 = !(data_b64 ?? "").isEmpty ? (data_b64 ?? "") : (data_base64 ?? "")
        if !rawB64.isEmpty, let bytes = Data(base64Encoded: rawB64) {
            return String(decoding: bytes, as: UTF8.self)
        }
        return ""
    }
}

struct UnlockDesktopResult: Codable {
    var ok: Bool
    var message: String?
    var error: String?
}

struct CustomMacro: Codable, Identifiable, Equatable {
    static let modShift: UInt8 = 0x01
    static let modCtrl: UInt8 = 0x02
    static let modAlt: UInt8 = 0x04
    static let modMeta: UInt8 = 0x08

    var id: String
    var label: String
    var vk: Int16
    var modifiers: UInt8
    var macModifiers: UInt8?

    func toInputEvents(isMacHost: Bool) -> [DecodedInputEvent] {
        let mask = isMacHost ? (macModifiers ?? modifiers) : modifiers
        var events: [DecodedInputEvent] = []
        let modKeys: [(bit: UInt8, vk: Int16)] = [
            (Self.modCtrl, 0xA2),
            (Self.modAlt, 0xA4),
            (Self.modMeta, 0x5B),
            (Self.modShift, 0xA0),
        ]
        var activeMask: UInt8 = 0
        for item in modKeys where (mask & item.bit) != 0 {
            activeMask |= item.bit
            events.append(.keyboard(vk: item.vk, down: true, modifiers: activeMask))
        }
        events.append(.keyboard(vk: vk, down: true, modifiers: mask))
        events.append(.keyboard(vk: vk, down: false, modifiers: mask))
        for item in modKeys.reversed() where (mask & item.bit) != 0 {
            activeMask &= ~item.bit
            events.append(.keyboard(vk: item.vk, down: false, modifiers: activeMask))
        }
        return events
    }

    static let defaults: [CustomMacro] = [
        CustomMacro(id: "macro-copy", label: "Ctrl+C", vk: 0x43, modifiers: modCtrl, macModifiers: modMeta),
        CustomMacro(id: "macro-paste", label: "Ctrl+V", vk: 0x56, modifiers: modCtrl, macModifiers: modMeta),
        CustomMacro(id: "macro-cmd-k", label: "Cmd/Ctrl+K", vk: 0x4B, modifiers: modCtrl, macModifiers: modMeta),
        CustomMacro(id: "macro-palette", label: "Ctrl+Shift+P", vk: 0x50, modifiers: modCtrl | modShift, macModifiers: modMeta | modShift),
        CustomMacro(id: "macro-alt-tab", label: "Alt+Tab", vk: 0x09, modifiers: modAlt, macModifiers: modMeta),
        CustomMacro(id: "macro-win-d", label: "Win+D", vk: 0x44, modifiers: modMeta, macModifiers: modMeta),
    ]
}

enum MacroStore {
    private static let key = "fd_custom_macros_v1"

    static func load() -> [CustomMacro] {
        guard let data = UserDefaults.standard.data(forKey: key),
              let decoded = try? JSONDecoder().decode([CustomMacro].self, from: data),
              !decoded.isEmpty
        else {
            return CustomMacro.defaults
        }
        return decoded
    }

    static func save(_ macros: [CustomMacro]) {
        if let data = try? JSONEncoder().encode(macros) {
            UserDefaults.standard.set(data, forKey: key)
        }
    }

    static func reset() -> [CustomMacro] {
        UserDefaults.standard.removeObject(forKey: key)
        return CustomMacro.defaults
    }
}

enum KeychainPasswordStore {
    private static let service = "com.fastdesk.mobile.unlock"

    @discardableResult
    static func save(password: String, for account: String) -> Bool {
        let trimmedAccount = account.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmedAccount.isEmpty, let data = password.data(using: .utf8) else { return false }
        let query: [String: Any] = [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: service,
            kSecAttrAccount as String: trimmedAccount,
        ]
        let attributes: [String: Any] = [
            kSecValueData as String: data,
            kSecAttrAccessible as String: kSecAttrAccessibleWhenUnlockedThisDeviceOnly,
        ]
        let status = SecItemUpdate(query as CFDictionary, attributes as CFDictionary)
        if status == errSecItemNotFound {
            var addQuery = query
            addQuery[kSecValueData as String] = data
            addQuery[kSecAttrAccessible as String] = kSecAttrAccessibleWhenUnlockedThisDeviceOnly
            return SecItemAdd(addQuery as CFDictionary, nil) == errSecSuccess
        }
        return status == errSecSuccess
    }

    static func load(for account: String) -> String? {
        let trimmedAccount = account.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmedAccount.isEmpty else { return nil }
        let query: [String: Any] = [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: service,
            kSecAttrAccount as String: trimmedAccount,
            kSecReturnData as String: true,
            kSecMatchLimit as String: kSecMatchLimitOne,
        ]
        var result: AnyObject?
        let status = SecItemCopyMatching(query as CFDictionary, &result)
        guard status == errSecSuccess, let data = result as? Data else { return nil }
        let text = String(data: data, encoding: .utf8)
        return (text?.isEmpty == false) ? text : nil
    }

    static func delete(for account: String) {
        let trimmedAccount = account.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmedAccount.isEmpty else { return }
        let query: [String: Any] = [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: service,
            kSecAttrAccount as String: trimmedAccount,
        ]
        _ = SecItemDelete(query as CFDictionary)
    }

    static func hasSavedPassword(for account: String) -> Bool {
        load(for: account) != nil
    }
}

enum DecodedInputEvent: Equatable {
    case mouseMoveRel(dx: Int16, dy: Int16)
    case mouseMoveAbs(x: Int16, y: Int16, refW: Int16, refH: Int16)
    case mouseButton(pressed: Bool, button: UInt8)
    case highResScroll(deltaV: Int16, deltaH: Int16)
    case keyboard(vk: Int16, down: Bool, modifiers: UInt8)
    case viewportChanged(zoom: Float, panX: Float, panY: Float)
}
