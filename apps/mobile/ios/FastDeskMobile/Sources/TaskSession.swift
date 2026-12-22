import AVFoundation
import Combine
import Speech
import UIKit

/// Sends spoken tasks to Codex on the user's Mac and reads the answers aloud.
@MainActor
final class TaskSession: NSObject, ObservableObject {
    enum Phase: Equatable { case connecting, listening, failed(String) }
    struct Line: Identifiable, Equatable {
        let id = UUID()
        let mine: Bool
        let text: String
    }

    @Published private(set) var phase: Phase = .connecting
    @Published private(set) var lines: [Line] = []
    @Published private(set) var heard = ""
    @Published private(set) var step = ""
    @Published private(set) var running = false
    @Published private(set) var macName = ""
    @Published private(set) var speaking = false

    private var talk = TaskTalk()
    private var tunnel: TunnelConnectionInfo?
    private var token = ""
    private var microphone: VoiceMicrophone?
    private var recognizer: SFSpeechRecognizer?
    private var recognition: SFSpeechRecognitionTask?
    private var phraseID: UInt64 = 0
    private var turnStart = 0.0
    private var work: [Task<Void, Never>] = []
    private var sending = 0
    private let voice = AVSpeechSynthesizer()
    private var locale = "zh-CN"
    private var now: TimeInterval { ProcessInfo.processInfo.systemUptime }

    private func label(_ zh: String, _ en: String) -> String {
        mobileActionLabel(zh, en, preferredLanguage: locale)
    }

    func open(config: WorkspaceConfig, peers: [PeerDevice], locale: String) {
        close()
        self.locale = locale
        token = config.trustToken
        phase = .connecting
        voice.delegate = self
        UIApplication.shared.isIdleTimerDisabled = true
        work.append(Task { [weak self] in
            guard let self else { return }
            // Ask first, so a system prompt does not interrupt a running task.
            guard await Self.permitted() else {
                fail(label("请在系统设置里允许麦克风和语音识别", "Allow the microphone and speech recognition in Settings"))
                return
            }
            guard await connect(config, peers), !Task.isCancelled else { return }
            startMicrophone()
            await follow(config, peers)
        })
    }

    func close() {
        work.forEach { $0.cancel() }
        work = []
        stopMicrophone()
        voice.stopSpeaking(at: .immediate)
        speaking = false
        running = false
        heard = ""
        step = ""
        UIApplication.shared.isIdleTimerDisabled = false
        if let tunnel { RustCoreBridge.disconnectPeer(sessionId: tunnel.session_id) }
        tunnel = nil
    }

    private func fail(_ reason: String) {
        close()
        phase = .failed(reason)
    }

    // MARK: Mac

    private func connect(_ config: WorkspaceConfig, _ peers: [PeerDevice]) async -> Bool {
        let macs = peers.filter { $0.online && ($0.os.lowercased().contains("mac") || $0.os.lowercased().contains("darwin")) }
        guard !macs.isEmpty else {
            fail(label("没有在线的 Mac。需要一台开着 FastDesk 和 Codex 的 Mac。",
                       "No Mac is online. This needs a Mac with FastDesk and Codex."))
            return false
        }
        var reached = false
        for mac in macs {
            guard !Task.isCancelled else { return false }
            guard let found = try? await RustCoreBridge.connectPeer(
                passphrase: config.passphrase, peer: mac,
                inviteCode: config.inviteCode, workspaceRelayURL: config.relayURL
            ) else { continue }
            guard !Task.isCancelled else {
                RustCoreBridge.disconnectPeer(sessionId: found.session_id)
                return false
            }
            reached = true
            struct Status: Decodable { var available: Bool }
            tunnel = found
            if let status: Status = try? await call("", timeout: 12), status.available {
                macName = mac.hostname
                return true
            }
            RustCoreBridge.disconnectPeer(sessionId: found.session_id)
            tunnel = nil
        }
        guard !Task.isCancelled else { return false }
        fail(reached ? label("Mac 上没有可用的 Codex，或者 FastDesk 需要更新。", "Codex is not available on the Mac, or FastDesk needs an update there.")
                     : label("连不上你的 Mac。", "Could not reach your Mac."))
        return false
    }

    private struct Refusal: Decodable { var error: String }

    private func call<T: Decodable>(_ path: String, body: [String: Any]? = nil, timeout: TimeInterval) async throws -> T {
        guard let tunnel, let url = URL(string: tunnel.sidecarBaseURL + "/v1/assistant" + path) else {
            throw URLError(.notConnectedToInternet)
        }
        var request = URLRequest(url: url, cachePolicy: .reloadIgnoringLocalCacheData, timeoutInterval: timeout)
        if !token.isEmpty { request.setValue(token, forHTTPHeaderField: "X-FastDesk-Token") }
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

    /// Follows the task until the page closes, across short losses of the connection.
    private func follow(_ config: WorkspaceConfig, _ peers: [PeerDevice]) async {
        var after: UInt64?
        var misses = 0
        while !Task.isCancelled {
            do {
                let first = after == nil
                let update: TaskUpdate = try await call("/events?after=\(after ?? 0)&wait_secs=\(first ? 0 : 20)", timeout: 32)
                misses = 0
                // Join a running task without reading old answers again.
                if !first { update.events.forEach(receive) }
                if sending == 0 { running = update.running }
                after = update.last
            } catch {
                guard !Task.isCancelled else { return }
                misses += 1
                if misses >= 3 {
                    if let tunnel { RustCoreBridge.disconnectPeer(sessionId: tunnel.session_id) }
                    tunnel = nil
                    step = label("连接断了，正在重连", "Reconnecting")
                    guard await connect(config, peers) else { return }
                    misses = 0
                }
                try? await Task.sleep(nanoseconds: 700_000_000)
            }
        }
    }

    private func receive(_ event: TaskEvent) {
        switch event.kind {
        case "says":
            lines.append(Line(mine: false, text: event.text))
            speak(event.text)
        case "step": step = stepName(event.text)
        case "done": step = ""
        case "stopped":
            step = ""
            lines.append(Line(mine: false, text: label("已停下", "Stopped")))
        case "failed":
            step = ""
            let reason = label("没做成，请再说一次。", "That did not work. Please try again.")
            lines.append(Line(mine: false, text: event.text.isEmpty ? reason : reason + "\n" + event.text))
            speak(reason)
        default: break
        }
    }

    private func stepName(_ tool: String) -> String {
        switch tool {
        case "run_command", "check_command": return label("正在运行命令", "Running a command")
        case "send_file", "get_file": return label("正在传文件", "Copying a file")
        case "screenshot": return label("正在看屏幕", "Looking at the screen")
        case "mouse", "key", "type_text": return label("正在操作", "Using the desktop")
        case "devices", "connect": return label("正在连接电脑", "Connecting")
        default: return label("正在做", "Working")
        }
    }

    // MARK: What the user says

    func say(_ text: String) {
        voice.stopSpeaking(at: .immediate)
        lines.append(Line(mine: true, text: text))
        running = true
        step = label("正在想", "Thinking")
        sending += 1
        work.append(Task { [weak self] in
            guard let self else { return }
            defer { sending -= 1 }
            struct Accepted: Decodable { var after: UInt64 }
            do {
                let _: Accepted = try await call("/say", body: ["text": text], timeout: 60)
            } catch {
                guard !Task.isCancelled else { return }
                running = false
                step = ""
                var reason = label("没有送到 Mac，请再说一次。", "It did not reach the Mac. Please say it again.")
                if case RustBridgeError.message(let detail) = error, !detail.isEmpty { reason = detail }
                lines.append(Line(mine: false, text: reason))
                speak(label("没有送到，请再说一次。", "It did not arrive. Please say it again."))
            }
        })
    }

    func stop() {
        voice.stopSpeaking(at: .immediate)
        guard running else { return }
        step = label("正在停下", "Stopping")
        UIImpactFeedbackGenerator(style: .heavy).impactOccurred()
        work.append(Task { [weak self] in
            struct Done: Decodable { var ok: Bool }
            for _ in 0..<3 {
                guard let self, !Task.isCancelled else { return }
                if (try? await call("/stop", body: [:], timeout: 4) as Done) != nil { return }
            }
            guard let self, !Task.isCancelled else { return }
            // Never let the user believe it stopped when nobody confirmed it.
            step = label("没能确认停下", "Could not confirm the stop")
            speak(label("没能确认停下，请看一下电脑。", "I could not confirm the stop. Please check the computer."))
        })
    }

    private func speak(_ text: String) {
        let line = AVSpeechUtterance(string: text)
        line.voice = AVSpeechSynthesisVoice(language: locale)
        speaking = true
        voice.speak(line)
    }

    // MARK: Listening

    private static func permitted() async -> Bool {
        let microphone = await withCheckedContinuation { done in
            AVAudioSession.sharedInstance().requestRecordPermission { done.resume(returning: $0) }
        }
        guard microphone else { return false }
        return await withCheckedContinuation { done in
            SFSpeechRecognizer.requestAuthorization { done.resume(returning: $0 == .authorized) }
        }
    }

    private func startMicrophone() {
        guard let speech = SFSpeechRecognizer(locale: Locale(identifier: locale)),
              speech.isAvailable, speech.supportsOnDeviceRecognition else {
            fail(label("这种语言不能在手机上识别，请在系统设置里下载听写语言。",
                       "This language cannot be recognized on the phone. Download it under Dictation in Settings."))
            return
        }
        recognizer = speech
        let mic = VoiceMicrophone(pcm: nil, conversation: true) { [weak self] started in
            Task { @MainActor in
                guard let self, self.microphone != nil else { return }
                guard started else { self.restartMicrophone(); return }
                self.phase = .listening
                self.listen()
            }
        }
        microphone = mic
        StreamAudioPlayer.shared.record(mic)
        if work.count < 2 {
            work.append(Task { [weak self] in
                while !Task.isCancelled {
                    try? await Task.sleep(nanoseconds: 60_000_000)
                    guard let self, !Task.isCancelled else { return }
                    tick()
                }
            })
        }
    }

    private func stopMicrophone() {
        phraseID &+= 1
        recognition?.cancel()
        recognition = nil
        recognizer = nil
        talk.clear()
        if let microphone { StreamAudioPlayer.shared.release(microphone) }
        microphone = nil
    }

    /// Headphones were plugged in or a call ended. The task on the Mac goes on.
    private func restartMicrophone() {
        stopMicrophone()
        work.append(Task { [weak self] in
            try? await Task.sleep(nanoseconds: 600_000_000)
            guard let self, !Task.isCancelled, microphone == nil else { return }
            startMicrophone()
        })
    }

    private func listen() {
        guard let recognizer, let microphone else { return }
        phraseID &+= 1
        let id = phraseID
        recognition?.cancel()
        talk.clear()
        heard = ""
        turnStart = now
        let request = SFSpeechAudioBufferRecognitionRequest()
        request.requiresOnDeviceRecognition = true
        request.shouldReportPartialResults = true
        request.taskHint = .dictation
        request.contextualStrings = locale.hasPrefix("zh") ? ["停", "停下", "确认", "取消"] : ["stop", "yes", "cancel"]
        microphone.redirect(to: request)
        recognition = recognizer.recognitionTask(with: request) { [weak self] result, error in
            let text = result?.bestTranscription.formattedString
            let ended = result?.isFinal == true || error != nil
            Task { @MainActor in
                guard let self, self.phraseID == id else { return }
                if let text { self.hear(text) }
                if ended && self.phraseID == id {
                    self.handle(self.talk.settle(now: self.now, final: true))
                    if self.phraseID == id { self.listen() }
                }
            }
        }
    }

    private func hear(_ text: String) {
        let event = talk.hear(text, running: running || speaking, now: now)
        // The phone can hear itself. While it speaks, only a stop word counts.
        if speaking && event == nil { talk.clear(); return }
        heard = talk.text
        handle(event)
    }

    private func handle(_ event: TaskTalk.Event?) {
        guard let event else { return }
        switch event {
        case .stop: stop()
        case .say(let text): say(text)
        }
        listen()
    }

    private func tick() {
        guard phase == .listening, microphone != nil else { return }
        if !speaking { handle(talk.settle(now: now)) }
        // On-device recognition gets slower on long recordings of silence.
        if heard.isEmpty && now - turnStart > 50 { listen() }
    }
}

extension TaskSession: AVSpeechSynthesizerDelegate {
    nonisolated func speechSynthesizer(_ s: AVSpeechSynthesizer, didFinish _: AVSpeechUtterance) { spoken() }
    nonisolated func speechSynthesizer(_ s: AVSpeechSynthesizer, didCancel _: AVSpeechUtterance) { spoken() }
    nonisolated private func spoken() {
        Task { @MainActor in
            guard !self.voice.isSpeaking else { return }
            self.speaking = false
            // Drop what the microphone picked up from the speaker.
            if self.microphone != nil && self.phase == .listening { self.listen() }
        }
    }
}
