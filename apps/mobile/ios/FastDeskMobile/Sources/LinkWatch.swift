import Network
import UIKit

/// Tells the reconnect loop when trying again is worthwhile.
@MainActor
final class LinkWatch: ObservableObject {
    @Published private(set) var online = true
    /// The network in use, without its name.
    @Published private(set) var kind = ""
    private var nudges = 0
    private var path: NWPath?
    private let monitor = NWPathMonitor()
    private var observer: NSObjectProtocol?

    init() {
        monitor.pathUpdateHandler = { [weak self] path in
            MainActor.assumeIsolated { self?.update(path) }
        }
        monitor.start(queue: .main)
        observer = NotificationCenter.default.addObserver(
            forName: UIApplication.didBecomeActiveNotification, object: nil, queue: .main
        ) { [weak self] _ in
            MainActor.assumeIsolated { self?.nudge() }
        }
    }

    deinit {
        monitor.cancel()
        if let observer { NotificationCenter.default.removeObserver(observer) }
    }

    func nudge() { nudges += 1 }

    private static func kind(of path: NWPath) -> String {
        if path.usesInterfaceType(.wifi) { return "wifi" }
        if path.usesInterfaceType(.cellular) { return "cellular" }
        return path.usesInterfaceType(.wiredEthernet) ? "wired" : "other"
    }

    private func update(_ next: NWPath) {
        let up = next.status != .unsatisfied
        if online != up { online = up }
        if let path, path != next, up { nudge() }
        path = next
        let now = Self.kind(of: next)
        if kind != now { kind = now }
    }

    /// Returns true when something changed that makes a fresh series of tries worthwhile.
    func wait(_ delay: Double) async throws -> Bool {
        let seen = nudges
        let clock = ContinuousClock()
        let start = clock.now
        while true {
            let waited = start.duration(to: clock.now) / .seconds(1)
            if ReconnectPlan.due(waited: waited, delay: delay, online: online,
                                 visible: UIApplication.shared.applicationState != .background,
                                 nudged: nudges != seen) {
                return nudges != seen
            }
            try await Task.sleep(nanoseconds: 200_000_000)
        }
    }
}
