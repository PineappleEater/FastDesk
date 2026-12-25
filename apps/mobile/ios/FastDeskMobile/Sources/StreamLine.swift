import Foundation

/// The way to the computer that the user picked. The phone core uses the same names.
enum StreamLine: String, CaseIterable, Identifiable {
    case auto, direct, tailscale, relay

    var id: String { rawValue }

    /// Tailscale is only a choice for a computer that has it.
    static func choices(addresses: [String]) -> [StreamLine] {
        allCases.filter { $0 != .tailscale || addresses.contains(where: isTailscale) }
    }

    /// 100.64.0.0/10 and fd7a:115c:a1e0::/48, with a port.
    static func isTailscale(_ address: String) -> Bool {
        if address.lowercased().hasPrefix("[fd7a:115c:a1e0:") { return true }
        let parts = address.split(separator: ".").compactMap { Int($0) }
        return address.hasPrefix("100.") && parts.count >= 3 && (64...127).contains(parts[1])
    }

    static func key(_ computer: String) -> String { "remote.line." + computer }

    /// The last one that worked with this computer.
    static func saved(for computer: String) -> StreamLine {
        UserDefaults.standard.string(forKey: key(computer)).flatMap(StreamLine.init) ?? .auto
    }
}

struct LineStatusModel: Codable, Equatable {
    var chosen = ""
    var switching = false
    var failed = ""
    var relay_ms: UInt32?
    /// Empty, "trying", "good", "poor" or "none".
    var direct = ""
    var direct_ms: UInt32?
    var direct_lost_percent: UInt32?

    var line: StreamLine { StreamLine(rawValue: chosen) ?? .auto }

    enum Note: Equatable {
        case switching(StreamLine), failed(StreamLine)
        case tryingDirect, directLoses(UInt32), directIsSlower, noDirect
    }

    /// What to add to the route in use. Nil when there is nothing to explain.
    var note: Note? {
        if switching { return .switching(line) }
        if let failed = StreamLine(rawValue: failed) { return .failed(failed) }
        switch (line, direct) {
        case (.auto, "trying"): return .tryingDirect
        case (.auto, "none"): return .noDirect
        case (.auto, "poor"), (.direct, "poor"):
            // The phone core puts up with 3 percent.
            if let lost = direct_lost_percent, lost > 3 { return .directLoses(lost) }
            return line == .auto ? .directIsSlower : nil
        default: return nil
        }
    }
}
