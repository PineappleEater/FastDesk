import Foundation
import os

/// Waits on a thread of its own, so that nothing has to ask at every frame.
final class CursorWatch {
    private let stopped = OSAllocatedUnfairLock(initialState: false)

    init(_ changed: @escaping @MainActor () -> Void) {
        let stopped = stopped
        let thread = Thread {
            var seen: UInt64 = 0
            while !stopped.withLock({ $0 }) {
                let now = fastdesk_mobile_cursor_wait(seen, 1000)
                guard now != seen else { continue }
                seen = now
                DispatchQueue.main.async { MainActor.assumeIsolated { changed() } }
            }
        }
        thread.qualityOfService = .userInteractive
        thread.name = "com.fastdesk.mobile.cursor"
        thread.start()
    }

    func stop() { stopped.withLock { $0 = true } }
}
