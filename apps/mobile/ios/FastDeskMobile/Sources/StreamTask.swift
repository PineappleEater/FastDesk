import Combine
import CoreImage
import Foundation
import UIKit

/// Hands what the user says about the open desktop to Codex on their Mac.
/// Commands run from the Mac. Looking and clicking happens here, on the picture the user sees.
@MainActor
final class StreamTask: ObservableObject {
    struct Picture {
        let jpeg: Data
        let width: Int
        let height: Int
        /// The brightness of the grid `Settle` compares.
        let cells: [UInt8]
    }

    @Published private(set) var running = false
    /// What Codex is doing or what it said last.
    @Published private(set) var line = ""
    @Published private(set) var answered = false
    var visible: Bool { running || !line.isEmpty }

    /// Set by the desktop. Returns nil while there is no picture.
    var look: (() async -> Picture?)?
    /// Only the grid, which is much quicker.
    var glance: (() async -> [UInt8]?)?
    /// Sends the steps and returns how many. Fewer than asked for means the user took over.
    var act: (([TaskAct.Input], Picture) async -> Int)?

    private var config: WorkspaceConfig?
    private var macs: [PeerDevice] = []
    private var device: PeerDevice?
    private var locale = "zh-CN"
    private var tunnel: TunnelConnectionInfo?
    private var connecting: Task<String?, Never>?
    private var following: Task<Void, Never>?
    private var acting: Task<Void, Never>?
    private var generation = 0
    private var sending = 0
    /// Codex points at places in the picture it saw last.
    private var seen: Picture?

    private func label(_ zh: String, _ en: String) -> String { mobileActionLabel(zh, en, preferredLanguage: locale) }

    /// Reaches the Mac while the user is still thinking about what to say.
    func prepare(config: WorkspaceConfig, peers: [PeerDevice], device: PeerDevice, locale: String) {
        self.config = config
        self.device = device
        self.locale = locale
        macs = peers.filter { $0.isMacOS && $0.id != device.id }.sorted { $0.online && !$1.online }
        if !running { line = ""; answered = false }
        connect()
    }

    @discardableResult
    private func connect() -> Task<String?, Never> {
        if let connecting { return connecting }
        let task = Task { [weak self] in await self?.reach() }
        connecting = task
        return task
    }

    /// Returns why it does not work, or nil when a Mac is ready.
    private func reach() async -> String? {
        guard let config, let device else { return nil }
        let own = generation
        var reason = macs.isEmpty
            ? (device.isMacOS ? label("看着 Mac 时，目前只能滚动、点击和输入。", "On a Mac you can scroll, click and type for now.")
                              : label("这件事需要一台装了 Codex 的 Mac。", "This needs a Mac with Codex."))
            : label("连不上你的 Mac。", "Could not reach your Mac.")
        for mac in macs {
            guard let found = try? await RustCoreBridge.connectPeer(
                passphrase: config.passphrase, peer: mac, inviteCode: config.inviteCode, workspaceRelayURL: config.relayURL
            ) else { continue }
            guard own == generation, !Task.isCancelled else {
                RustCoreBridge.disconnectPeer(sessionId: found.session_id)
                return nil
            }
            struct Status: Decodable { var available: Bool; var allowed: Bool? }
            tunnel = found
            let id = device.endpoint_id.addingPercentEncoding(withAllowedCharacters: .alphanumerics) ?? ""
            let name = device.hostname.addingPercentEncoding(withAllowedCharacters: .alphanumerics) ?? ""
            let status: Status? = try? await call("?device=\(id)&name=\(name)", timeout: 12)
            guard own == generation else { return nil }
            if status?.available == true, status?.allowed == true {
                follow()
                return nil
            }
            if status?.available == true {
                reason = status?.allowed == nil ? label("请先更新 Mac 上的 FastDesk。", "Update FastDesk on your Mac first.") : notAllowed
            } else {
                reason = label("Mac 上没有可用的 Codex。", "Codex is not available on your Mac.")
            }
            RustCoreBridge.disconnectPeer(sessionId: found.session_id)
            tunnel = nil
        }
        // The next request tries again.
        if own == generation { connecting = nil }
        return reason
    }

    private var notAllowed: String {
        label("请在 Mac 的 FastDesk「设置 → AI」里打开这台电脑，只需一次。", "Turn this computer on in FastDesk on your Mac, under Settings → AI. Only once.")
    }

    private struct Refusal: Decodable { var error: String }

    private func call<T: Decodable>(_ path: String, body: [String: Any]? = nil, timeout: TimeInterval) async throws -> T {
        guard let tunnel, let url = URL(string: tunnel.sidecarBaseURL + "/v1/assistant" + path) else {
            throw URLError(.notConnectedToInternet)
        }
        var request = URLRequest(url: url, cachePolicy: .reloadIgnoringLocalCacheData, timeoutInterval: timeout)
        if let token = config?.trustToken, !token.isEmpty { request.setValue(token, forHTTPHeaderField: "X-FastDesk-Token") }
        if let body {
            request.httpMethod = "POST"
            request.httpBody = try JSONSerialization.data(withJSONObject: body)
            request.setValue("application/json", forHTTPHeaderField: "Content-Type")
        }
        let (data, response) = try await URLSession.shared.data(for: request)
        guard (response as? HTTPURLResponse)?.statusCode == 200 else {
            throw RustBridgeError.message((try? JSONDecoder().decode(Refusal.self, from: data).error) ?? "")
        }
        return try JSONDecoder().decode(T.self, from: data)
    }

    // MARK: Talking

    func say(_ text: String) {
        guard let device else { return }
        running = true
        answered = false
        line = label("正在想…", "Thinking…")
        sending += 1
        let own = generation
        Task {
            defer { if own == generation { sending -= 1 } }
            // What the user saw while speaking.
            let picture = await look?()
            if let reason = await connect().value {
                if own == generation { finish(reason) }
                return
            }
            guard own == generation else { return }
            struct Accepted: Decodable { var after: UInt64 }
            var body: [String: Any] = ["text": text, "device": ["id": device.endpoint_id, "name": device.hostname],
                                       "confirm": UserDefaults.standard.bool(forKey: "voice.askBeforeReturn")]
            if let picture {
                seen = picture
                body["image"] = picture.jpeg.base64EncodedString()
            }
            do {
                let _: Accepted = try await call("/say", body: body, timeout: 60)
            } catch {
                guard own == generation else { return }
                var reason = label("没有送到 Mac，请再说一次。", "It did not reach the Mac. Please say it again.")
                if case RustBridgeError.message(let detail) = error, !detail.isEmpty {
                    reason = detail == "not_allowed" ? notAllowed : detail
                }
                finish(reason)
            }
        }
    }

    func stop() {
        guard running else { return }
        acting?.cancel()
        line = label("正在停下…", "Stopping…")
        UIImpactFeedbackGenerator(style: .heavy).impactOccurred()
        let own = generation
        Task {
            struct Done: Decodable { var ok: Bool }
            for _ in 0..<3 {
                if (try? await call("/stop", body: [:], timeout: 4) as Done) != nil { return }
                guard own == generation else { return }
            }
            // Never let the user believe it stopped when nobody confirmed it.
            line = label("没能确认停下，请看一下电脑。", "Could not confirm the stop. Please check the computer.")
        }
    }

    func dismiss() {
        guard !running else { return }
        line = ""
        answered = false
    }

    /// The desktop is gone, so Codex can no longer see or touch it.
    func close() {
        if running, let tunnel, tunnel.session_id != 0 {
            stop()
            // Leave the request a moment on its way.
            let session = tunnel.session_id
            Task { try? await Task.sleep(nanoseconds: 1_500_000_000); RustCoreBridge.disconnectPeer(sessionId: session) }
        } else if let tunnel {
            RustCoreBridge.disconnectPeer(sessionId: tunnel.session_id)
        }
        generation += 1
        following?.cancel()
        acting?.cancel()
        connecting = nil
        tunnel = nil
        running = false
        sending = 0
        line = ""
        answered = false
        seen = nil
    }

    private func finish(_ text: String) {
        running = false
        line = text
        answered = !text.isEmpty
    }

    // MARK: Following

    private func follow() {
        following?.cancel()
        let own = generation
        following = Task { [weak self] in
            var after: UInt64?
            var misses = 0
            while !Task.isCancelled {
                guard let self, own == generation else { return }
                do {
                    let first = after == nil
                    let update: TaskUpdate = try await call("/events?after=\(after ?? 0)&wait_secs=\(first ? 0 : 20)", timeout: 32)
                    guard own == generation, !Task.isCancelled else { return }
                    misses = 0
                    // Join a running task without repeating what was said before.
                    if !first { for event in update.events { receive(event, open: update.open ?? []) } }
                    if sending == 0 && running != update.running { running = update.running }
                    after = update.last
                } catch {
                    guard own == generation, !Task.isCancelled else { return }
                    misses += 1
                    if misses >= 3 {
                        if let tunnel { RustCoreBridge.disconnectPeer(sessionId: tunnel.session_id) }
                        tunnel = nil
                        connecting = nil
                        if running { line = label("连接断了，正在重连…", "Reconnecting…") }
                        // Reaching the Mac again starts a new loop.
                        if let reason = await connect().value, own == generation, running { finish(reason) }
                        return
                    }
                    try? await Task.sleep(nanoseconds: 700_000_000)
                }
            }
        }
    }

    private func receive(_ event: TaskEvent, open: [UInt64]) {
        switch event.kind {
        case "says":
            line = event.text
            answered = true
        case "step":
            line = event.text == "send_file" || event.text == "get_file"
                ? label("正在传文件…", "Copying a file…") : label("正在运行命令…", "Running a command…")
            answered = false
        case "act":
            guard let number = TaskAct.number(of: event.text), open.contains(number) else { return }
            guard let request = try? JSONDecoder().decode(TaskAct.self, from: Data(event.text.utf8)) else {
                Task { await reply(number, ok: false, text: "Nothing was sent. The arguments could not be read.", picture: nil) }
                return
            }
            line = request.tool == "screen" ? label("正在看屏幕…", "Looking at the screen…") : label("正在操作…", "Working…")
            answered = false
            let before = acting
            acting = Task { [weak self] in
                await before?.value
                await self?.perform(request)
            }
        case "done":
            running = false
            if !answered { line = "" }
        case "stopped": finish(label("已停下", "Stopped"))
        case "failed":
            let reason = label("没做成，请再说一次。", "That did not work. Please try again.")
            finish(event.text.isEmpty ? reason : reason + "\n" + event.text)
        default: break
        }
    }

    private func perform(_ request: TaskAct) async {
        var ok = true
        var text = ""
        if request.tool == "screen" {
            // Waiting below is all it takes.
        } else if let seen, let inputs = request.inputs(width: seen.width, height: seen.height) {
            let sent = await act?(inputs, seen) ?? 0
            if sent < inputs.count {
                ok = false
                text = (sent == 0 ? "Nothing was sent" : "Only the first steps were sent") +
                    ", because the user is using this desktop. See what changed and continue from there."
            }
        } else {
            ok = false
            text = seen == nil ? "Nothing was sent. Call screen first." : "Nothing was sent. The arguments are not valid for the latest picture."
        }
        await settle(request.arguments.wait)
        guard !Task.isCancelled else { return }
        let picture = await look?()
        seen = picture ?? seen
        if let picture {
            text += (text.isEmpty ? "" : " ") + "The desktop now, \(picture.width)x\(picture.height) pixels."
        } else {
            ok = false
            text += " No picture is available. The desktop may be locked or reconnecting."
        }
        guard !Task.isCancelled else { return }
        await reply(request.call, ok: ok, text: text, picture: picture)
    }

    /// Until the desktop shows something new and rests.
    private func settle(_ reaction: Double) async {
        var settle = Settle(before: seen?.cells ?? [], reaction: reaction, now: ProcessInfo.processInfo.systemUptime)
        while !Task.isCancelled, let cells = await glance?(), !settle.done(cells, now: ProcessInfo.processInfo.systemUptime) {
            try? await Task.sleep(nanoseconds: 100_000_000)
        }
    }

    private func reply(_ number: UInt64, ok: Bool, text: String, picture: Picture?) async {
        var body: [String: Any] = ["call": number, "ok": ok, "text": text]
        if let picture { body["image"] = picture.jpeg.base64EncodedString() }
        struct Done: Decodable { var ok: Bool }
        let _: Done? = try? await call("/done", body: body, timeout: 15)
    }

    nonisolated static func cells(of buffer: CVPixelBuffer, context: CIContext) -> [UInt8] {
        let full = CIImage(cvPixelBuffer: buffer)
        let (columns, rows, each) = (Settle.columns, Settle.rows, 5)
        let (width, height) = (columns * each, rows * each)
        let small = full.transformed(by: CGAffineTransform(scaleX: CGFloat(width) / max(full.extent.width, 1),
                                                           y: CGFloat(height) / max(full.extent.height, 1)))
        var points = [UInt8](repeating: 0, count: width * height)
        context.render(small, toBitmap: &points, rowBytes: width, bounds: CGRect(x: 0, y: 0, width: width, height: height),
                       format: .L8, colorSpace: CGColorSpace(name: CGColorSpace.genericGrayGamma2_2))
        return (0..<columns * rows).map { cell in
            let (left, top) = (cell % columns * each, cell / columns * each)
            var sum = 0
            for y in top..<top + each { for x in left..<left + each { sum += Int(points[y * width + x]) } }
            return UInt8(sum / (each * each))
        }
    }

    /// Small enough to send quickly, large enough to read the text.
    nonisolated static func picture(of buffer: CVPixelBuffer, context: CIContext) -> Picture? {
        let full = CIImage(cvPixelBuffer: buffer)
        let scale = min(1, 1600 / max(full.extent.width, full.extent.height, 1))
        let image = full.transformed(by: CGAffineTransform(scaleX: scale, y: scale))
        let area = image.extent.integral
        guard let space = CGColorSpace(name: CGColorSpace.sRGB),
              let data = context.jpegRepresentation(of: image.cropped(to: area), colorSpace: space,
                                                    options: [kCGImageDestinationLossyCompressionQuality as CIImageRepresentationOption: 0.65])
        else { return nil }
        return Picture(jpeg: data, width: Int(area.width), height: Int(area.height), cells: cells(of: buffer, context: context))
    }
}
