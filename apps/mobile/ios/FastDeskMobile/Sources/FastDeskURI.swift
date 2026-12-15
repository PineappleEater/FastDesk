enum FastDeskURIKind {
    case join
    case relay

    static func classify(_ uri: String) -> Self? {
        // Check the entire route before the payload query or fragment.
        let route = uri.prefix { $0 != "?" && $0 != "#" }.lowercased()
        switch route {
        case "fastdesk://join", "fastdesk://join/", "fastdesk:/join":
            return .join
        case "fastdesk://relay", "fastdesk://relay/", "fastdesk:/relay":
            return .relay
        default:
            return nil
        }
    }
}
