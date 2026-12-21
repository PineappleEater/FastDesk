import AVFoundation
import CoreImage
import ImageIO

/// A single foreground Core session. The WebView never sees keys, raw audio,
/// frames, or tool arguments. Text feedback follows the existing orb channel.
@MainActor
final class MacLiveVoice {
    private typealias Failure = MacLiveConfig.Failure
    private let english: Bool
    private let frame: () -> CVPixelBuffer?
    private let emit: ([String: Any]) -> Void
    private let network = MacLiveConfig.transport()
    private var socket: URLSessionWebSocketTask?
    private var microphone: VoiceMicrophone?
    private static let audioQueue = DispatchQueue(label: "io.fastdesk.voice.live")
    private var connection: Task<Void, Never>?
    private var recording: Task<Void, Never>?
    private var executing: Task<Void, Never>?
    private var ticker: Task<Void, Never>?
    private var image: Task<String?, Never>?
    private var lastImageID: String?
    private var turn = MacLiveTurn()
    private var scroll = VoiceScroll()
    private var wasMoving = false
    private var input = VoiceInput()
    private var full = false
    // Full Access is a per-session opt-in for Return. A spoken request cannot
    // enable it or answer a pending confirmation.
    private(set) var requestingPermission = false
    private var closed = false
    private var ready = false
    private var message = ""
    private var activity = 0.0
    private var waitingSince: Double?
    private var now: Double { ProcessInfo.processInfo.systemUptime }

    init(english: Bool, frame: @escaping () -> CVPixelBuffer?, emit: @escaping ([String: Any]) -> Void) {
        self.english = english
        self.frame = frame
        self.emit = emit
    }

    private func tr(_ zh: String, _ en: String) -> String { english ? en : zh }
    private var listening: String { tr("在听…", "Listening…") }
    private var scrolling: String { tr("滚动中", "Scrolling") }

    private func status(_ text: String? = nil, failed: Bool = false) {
        guard !closed else { return }
        if let text { message = text }
        let pending = input.pending == .send
        emit(["op":"status", "visible":true, "cloud":true, "failed":failed,
              "message":pending && !failed ? tr("确认按回车？", "Press Return?") : message,
              "prompt":pending ? "send" : "", "full":full, "direct":full])
    }

    func begin() {
        requestingPermission = true
        status(tr("准备麦克风…", "Preparing microphone…"))
        connection = Task { [weak self] in
            let authorized = await AVCaptureDevice.requestAccess(for: .audio)
            guard let self, !closed, !Task.isCancelled else { return }
            requestingPermission = false
            guard authorized else { fail(.microphone); return }
            await run()
        }
    }

    // The fixture runner injects the same 24 kHz stream as VoiceMicrophone.
    // No caller outside this native module can supply audio.
    func run(sample: AsyncStream<Data>? = nil) async {
        activity = now
        status(tr("正在连接原声…", "Connecting…"))
        VoiceVision.prepare()
        ticker = Task { [weak self] in
            while !Task.isCancelled {
                try? await Task.sleep(nanoseconds: 50_000_000)
                guard !Task.isCancelled, let self, !closed else { break }
                tick()
            }
        }
        do {
            let ws = try await MacLiveConfig.connect(network)
            guard !closed else { ws.cancel(with: .normalClosure, reason: nil); return }
            socket = ws
            while !closed {
                let packet = try await ws.receive()
                guard !closed else { return }
                let data: Data
                switch packet {
                case .data(let bytes): data = bytes
                case .string(let string): data = Data(string.utf8)
                @unknown default: continue
                }
                guard let event = try JSONSerialization.jsonObject(with: data) as? [String: Any] else { continue }
                try await handle(event, sample: sample)
            }
        } catch {
            if !closed { fail(error as? Failure ?? .network) }
        }
    }

    private func send(_ event: [String: Any]) async throws {
        guard !closed, let socket else { throw CancellationError() }
        let encoded = try JSONSerialization.data(withJSONObject: event)
        try await socket.send(.string(String(decoding: encoded, as: UTF8.self)))
    }

    private func startRecording(_ sample: AsyncStream<Data>?) {
        var source: AsyncStream<Data>
        if let sample {
            source = sample
            status(listening)
        } else {
            let (stream, write) = AsyncStream<Data>.makeStream(bufferingPolicy: .bufferingOldest(24))
            let mic = VoiceMicrophone(pcm: write) { [weak self] success in
                Task { @MainActor in
                    guard let self, !self.closed else { return }
                    if success { self.status(self.listening) }
                    else { self.fail(.microphone) }
                }
            }
            microphone = mic
            Self.audioQueue.async { mic.start() }
            source = stream
        }
        recording = Task { [weak self] in
            do {
                for await chunk in source {
                    guard !Task.isCancelled, let self, !closed else { break }
                    try await send(["type":"input_audio_buffer.append", "audio":chunk.base64EncodedString()])
                }
            } catch { self?.fail(.network) }
        }
    }

    private func tick() {
        if !ready && now - activity > 18 { fail(.timeout); return }
        if now - activity > 90 { stop(); return }
        if let sent = waitingSince, now - sent >= 8 {
            turn.interrupt()
            waitingSince = nil
            status(tr("响应超时，请重试", "Timed out. Try again."))
        }
        if input.expire(now: now) { status(tr("已取消", "Cancelled")) }
        if let delta = scroll.tick(now: now) {
            emit(["op":"scroll", "delta":delta])
        } else if message == scrolling {
            status(tr("已暂停", "Paused"))
        }
    }

    func control(_ operation: Int32) {
        guard !closed else { return }
        switch operation {
        case 3, 4:
            guard input.pending == .send else { return }
            let effect = input.apply(operation == 3 ? .confirmSend : .cancel, text: nil, fullAccess: full, now: now)
            if case .enter = effect { emit(["op":"enter"]); status(tr("已按回车", "Return sent")) }
            else { status(tr("已取消", "Cancelled")) }
        case 5:
            full.toggle()
            status(full ? tr("完全访问 · 回车免确认", "Full Access · Return without confirmation")
                        : tr("回车前需确认", "Confirm before Return"))
        default: stop()
        }
    }

    private func fail(_ error: Failure) {
        guard !closed else { return }
        let reason: String
        switch error {
        case .missingKey: reason = tr("未配置原声凭据，可切换到本机语音", "Set up cloud voice or choose On Device")
        case .denied: reason = tr("请检查原声凭据和模型权限", "Check your API key and model access")
        case .quota: reason = tr("原声额度不足或请求过多", "Check your API balance or rate limit")
        case .network: reason = tr("原声连接已断开，请重试", "Cloud voice disconnected. Try again.")
        case .microphone: reason = tr("请检查麦克风权限和输入设备", "Check microphone access and input device")
        case .timeout: reason = tr("连接原声超时", "Connection timed out")
        }
        status(reason, failed: true)
        stop(notify: false)
    }

    func stop(notify: Bool = true) {
        guard !closed else { return }
        closed = true
        turn.interrupt()
        connection?.cancel()
        recording?.cancel()
        ticker?.cancel()
        executing?.cancel()
        image?.cancel()
        image = nil
        socket?.cancel(with: .normalClosure, reason: nil)
        network.invalidateAndCancel()
        if let microphone { Self.audioQueue.async { microphone.stop() } }
        microphone = nil
        if notify { emit(["op":"status","visible":false]) }
    }
}

private extension MacLiveVoice {
    // The only visual input is the remote decoder's frame. Downsample off the
    // main thread, once at the beginning of each utterance, never while idle.
    struct Snapshot: @unchecked Sendable {
        let buffer: CVPixelBuffer
        private static let context = CIContext(options: [.cacheIntermediates: false])
        func encode() -> String? {
            let source = CIImage(cvPixelBuffer: buffer)
            let factor = min(1, 1440 / max(source.extent.width, source.extent.height))
            let scaled = source.transformed(by: .init(scaleX: factor, y: factor))
            let quality = CIImageRepresentationOption(rawValue: kCGImageDestinationLossyCompressionQuality as String)
            guard !Task.isCancelled, let jpeg = Self.context.jpegRepresentation(
                of: scaled, colorSpace: CGColorSpace(name: CGColorSpace.sRGB)!, options: [quality: 0.72]),
                jpeg.count < 2_000_000 else { return nil }
            return "data:image/jpeg;base64," + jpeg.base64EncodedString()
        }
    }

    func handle(_ event: [String: Any], sample: AsyncStream<Data>?) async throws {
        let id = event["item_id"] as? String
        switch event["type"] as? String {
        case "session.created":
            try await send(MacLivePlan.configuration)
        case "session.updated" where !ready:
            ready = true
            activity = now
            startRecording(sample)
        case "input_audio_buffer.speech_started":
            guard ready, let id else { return }
            activity = now
            turn.begin(id)
            emit(["op":"interrupt"])
            waitingSince = nil
            executing?.cancel()
            image?.cancel()
            input = VoiceInput()
            wasMoving = scroll.moving
            scroll.apply(.pause, now: now)
            status(listening)
            image = frame().map { buffer in
                let shot = Snapshot(buffer: buffer)
                return Task.detached(priority: .userInitiated) { shot.encode() }
            }
        case "input_audio_buffer.committed":
            guard let id, turn.commit(id, now: now) else { return }
            activity = now
            waitingSince = now
            status(tr("正在理解…", "Thinking…"))
            if let lastImageID {
                try await send(["type":"conversation.item.delete", "item_id":lastImageID])
                self.lastImageID = nil
            }
            if let jpeg = await image?.value {
                let key = "fd_screen_\(turn.epoch)"
                let item: [String: Any] = ["type":"message", "id":key, "role":"user",
                                           "content":[["type":"input_image","image_url":jpeg]]]
                try await send(["type":"conversation.item.create", "item":item])
                lastImageID = key
            }
            image = nil
            try await send(["type":"response.create", "response":["metadata":["utterance":id]]])
        case "response.done":
            guard let response = event["response"] as? [String: Any],
                  let metadata = response["metadata"] as? [String: Any],
                  let key = metadata["utterance"] as? String, turn.take(key, now: now) else { return }
            waitingSince = nil
            guard response["status"] as? String == "completed",
                  let output = response["output"] as? [[String: Any]] else {
                status(tr("未完成，请再说一次", "Please try again"))
                return
            }
            let calls = output.filter { $0["type"] as? String == "function_call" }
            guard calls.count == 1, let call = calls.first, call["name"] as? String == "operate",
                  let callID = call["call_id"] as? String, let args = call["arguments"] as? String,
                  let plan = MacLivePlan.parse(args) else {
                status(tr("没听懂，请再说一次", "Please repeat that"))
                return
            }
            let epoch = turn.epoch
            executing = Task { [weak self] in
                guard let self, valid(epoch) else { return }
                let result = await execute(plan, epoch: epoch)
                guard valid(epoch) else { return }
                let item = ["type":"function_call_output", "call_id":callID, "output":result]
                do { try await send(["type":"conversation.item.create", "item":item]) }
                catch { if valid(epoch) { fail(.network) } }
            }
        case "error":
            let code = (event["error"] as? [String: Any])?["code"] as? String
            if code == "rate_limit_exceeded" || code == "insufficient_quota" { throw Failure.quota }
            throw Failure.network
        default: break
        }
    }

    func valid(_ epoch: Int) -> Bool { !closed && !Task.isCancelled && turn.epoch == epoch }

    func execute(_ plan: MacLivePlan, epoch: Int) async -> String {
        for (i, step) in plan.steps.enumerated() {
            if i > 0 { try? await Task.sleep(nanoseconds: 360_000_000) }
            guard valid(epoch) else { return "cancelled" }
            switch step.action {
            case .move, .click, .doubleClick:
                let count = step.action == .move ? 0 : step.action == .click ? 1 : 2
                guard let target = MacLivePlan.target(step.target ?? "", clicks: count), !target.requiresManualAction else {
                    status(tr("请手动操作该按钮", "Use this button manually"))
                    return "manual action required"
                }
                status(tr("正在定位", "Locating") + " · " + target.name)
                let requested = now
                await VoiceVision.ready()
                guard valid(epoch) else { return "cancelled" }
                guard now - requested < 4 else {
                    status(tr("识别已就绪，请再说一次", "Ready. Please repeat."))
                    return "recognition was warming up"
                }
                guard let buffer = frame() else {
                    status(tr("暂时读不到远端画面", "Remote frame unavailable"))
                    return "no current image"
                }
                let captured = now
                let hits = await VoiceVision.read(buffer, target: target)
                guard valid(epoch) else { return "cancelled" }
                guard now - captured < 2 else {
                    status(tr("画面已过期，请再说一次", "View expired. Please repeat."))
                    return "expired image"
                }
                let index = target.ordinal ?? 0
                guard hits.indices.contains(index) else {
                    status(tr("没看到", "Not found") + " · " + target.name)
                    return "no matching label"
                }
                guard hits.count == 1 || target.ordinal != nil else {
                    status(tr("有多个同名项，请说方位", "Which one? Specify a position."))
                    return "ambiguous, ask for a position"
                }
                let hit = hits[index]
                emit(["op":"target", "x":Int((hit.x*10000).rounded()), "y":Int((hit.y*10000).rounded()), "count":count])
                status((count == 0 ? tr("移到", "Move") : tr("点击", "Click")) + " · " + hit.label)
            case .type:
                guard let text = step.text, let value = VoiceDraft.prepare(text) else { return "invalid text" }
                emit(["op":"insert", "text":value])
                status(tr("输入", "Type") + " · " + value)
            case .pressReturn:
                if case .enter = input.apply(.send, text:nil, fullAccess:full, askBeforeReturn:!full, now:now) {
                    emit(["op":"enter"])
                    status(tr("已按回车", "Return sent"))
                } else { status(); return "pending user confirmation" }
            case .scrollUp, .scrollDown, .slower, .faster, .resume:
                if wasMoving { scroll.apply(.resume, now: now) }
                let cmd: VoiceCommand
                switch step.action {
                case .scrollUp: cmd = .up
                case .scrollDown: cmd = .down
                case .slower: cmd = .slower
                case .faster: cmd = .faster
                default: cmd = .resume
                }
                scroll.apply(cmd, now: now)
                status(scroll.moving ? scrolling : listening)
            case .ask: status(step.text)
            case .cancel, .pause: status(tr("已暂停", "Paused"))
            case .ignore: status(listening)
            case .finish: stop()
            case .controls: emit(["op":"controls"]); stop()
            }
        }
        return "requested inputs dispatched, verify against the next screenshot"
    }
}
