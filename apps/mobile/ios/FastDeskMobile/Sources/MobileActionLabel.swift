import Foundation

/// The language of the interface. Follows the system unless the user picked one in Settings.
enum AppLanguage {
    static let key = "app.language"

    static var current: String? {
        let saved = UserDefaults.standard.string(forKey: key) ?? ""
        return saved.isEmpty ? Locale.preferredLanguages.first : saved
    }
}

func mobileActionLabel(
    _ chinese: String,
    _ english: String,
    preferredLanguage: String? = AppLanguage.current
) -> String {
    let code = preferredLanguage.flatMap {
        Locale(identifier: $0).language.languageCode?.identifier.lowercased()
    }
    return code == "zh" ? chinese : english
}

func mobileRouteLabel(
    mode: String,
    rttMs: UInt32? = nil,
    preferredLanguage: String? = AppLanguage.current
) -> String {
    let route: String
    switch mode.lowercased() {
    case "lan":
        route = mobileActionLabel("局域网直连", "LAN", preferredLanguage: preferredLanguage)
    case "campus":
        route = mobileActionLabel("校园网直连", "Campus", preferredLanguage: preferredLanguage)
    case "relay":
        route = mobileActionLabel("加密中继", "Relay", preferredLanguage: preferredLanguage)
    default:
        route = mobileActionLabel("P2P 直连", "P2P", preferredLanguage: preferredLanguage)
    }
    if let rttMs {
        return "\(route) · \(rttMs) ms"
    }
    return route
}
