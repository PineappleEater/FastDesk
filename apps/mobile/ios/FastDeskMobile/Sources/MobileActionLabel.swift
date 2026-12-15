import Foundation

func mobileActionLabel(_ chinese: String, _ english: String) -> String {
    let language = Locale.preferredLanguages.first?.split(separator: "-").first
    return language == "en" ? english : chinese
}
