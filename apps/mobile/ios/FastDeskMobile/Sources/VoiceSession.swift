import AVFoundation
import Combine
import Speech
#if os(iOS)
import UIKit
#endif

struct VoiceStart {
    var locale: String
    var secret: String?
}

@MainActor
final class VoiceSession: ObservableObject {
    enum Action {
        case halt, scroll(Int16), keyboard, reset, enter
        case move(Int16, Int16), click(button: UInt8, count: Int)
        case zoom(CGFloat, CGPoint?)
        case insert(String)
    }

    enum Phase: Equatable { case off, permission, connecting, listening, failed }
    @Published private(set) var phase: Phase = .off
    @Published private(set) var message = ""
    @Published private(set) var pointing = false
    @Published private(set) var anchor: CGPoint?
    @Published private(set) var heard = ""
    @Published private(set) var input = VoiceInput()
    @Published var fullAccess = false {
        didSet { if !fullAccess { askBeforeReturn = true } }
    }
    @Published var askBeforeReturn = true
    @Published var focusEnabled = UserDefaults.standard.bool(forKey: "voice.focusEnabled") {
        didSet { UserDefaults.standard.set(focusEnabled, forKey: "voice.focusEnabled") }
    }
    @Published var focusScale: Double = {
        let saved = UserDefaults.standard.double(forKey: "voice.focusScale")
        return VoiceFocus.scales.contains(saved) ? saved : 1.5
    }() {
        didSet { UserDefaults.standard.set(focusScale, forKey: "voice.focusScale") }
    }

    private var language = Locale.preferredLanguages.first

    private func label(_ zh: String, _ en: String) -> String {
        mobileActionLabel(zh, en, preferredLanguage: language)
    }

    var status: String {
        switch input.pending {
        case .text(let value): return value
        case .send: return label("确认发送？将按回车", "Send Return?")
        case nil: return heard.isEmpty ? message : heard
        }
    }
    @Published private(set) var cloud = false
    let actions = PassthroughSubject<Action, Never>()
    var visible: Bool { phase != .off }
    var moving: Bool { scroll.moving }
    private var scroll = VoiceScroll()
    private var phrases = VoicePhrases()
    private var microphone: VoiceMicrophone?
    private var live: VoiceRealtime?
    private var recognizer: SFSpeechRecognizer?
    private var recognition: SFSpeechRecognitionTask?
    private var ticker: Task<Void, Never>?
    private var preparation: Task<Void, Never>?
    private var generation: UInt64 = 0
    private var phraseID: UInt64 = 0
    private var turnStart = 0.0
    private var lastActivity = 0.0
    private var anchorDeadline = 0.0
    private var zoomAfterPoint = false
    private var wasMoving = false
    private var now: TimeInterval { ProcessInfo.processInfo.systemUptime }

    func begin(_ mode: VoiceStart) {
        stop()
        language = mode.locale
        let token = generation
        phase = .permission
        cloud = mode.secret != nil
        message = label("准备麦克风…", "Preparing microphone…")
        preparation = Task { [weak self] in
            let mic = await Self.microphonePermission()
            guard !Task.isCancelled, self?.generation == token else { return }
            guard mic else {
                self?.fail(mobileActionLabel("请在系统设置中允许麦克风", "Allow microphone access in Settings"))
                return
            }
            if mode.secret == nil {
                let speech = await Self.speechPermission()
                guard !Task.isCancelled, self?.generation == token else { return }
                guard speech == .authorized else {
                    self?.fail(mobileActionLabel("请在系统设置中允许语音识别", "Allow speech recognition in Settings"))
                    return
                }
            }
            #if os(iOS)
            // System permission sheets temporarily inactivate the scene.
            for _ in 0..<20 where UIApplication.shared.applicationState == .inactive {
                try? await Task.sleep(nanoseconds: 100_000_000)
                guard !Task.isCancelled else { return }
            }
            guard let self, generation == token else { return }
            guard UIApplication.shared.applicationState == .active else { stop(); return }
            #else
            guard let self, generation == token else { return }
            #endif
            phase = .connecting
            if let key = mode.secret {
                startLive(key, token: token)
            } else {
                guard let speech = SFSpeechRecognizer(locale: Locale(identifier: mode.locale)),
                      speech.isAvailable, speech.supportsOnDeviceRecognition else {
                    fail(label("此语言的本机识别不可用", "On-device speech unavailable for this language"))
                    return
                }
                recognizer = speech
                capture(token: token)
            }
        }
    }

    private static func microphonePermission() async -> Bool {
        await withCheckedContinuation { continuation in
            #if os(iOS)
            AVAudioSession.sharedInstance().requestRecordPermission { continuation.resume(returning: $0) }
            #else
            AVCaptureDevice.requestAccess(for: .audio) { continuation.resume(returning: $0) }
            #endif
        }
    }

    private static func speechPermission() async -> SFSpeechRecognizerAuthorizationStatus {
        await withCheckedContinuation { continuation in
            SFSpeechRecognizer.requestAuthorization { continuation.resume(returning: $0) }
        }
    }

    private func startLive(_ key: String, token: UInt64) {
        message = label("连接原声模式…", "Connecting live audio…")
        let (audio, writer) = AsyncStream<Data>.makeStream(bufferingPolicy: .bufferingOldest(12))
        let service = VoiceRealtime()
        live = service
        service.open(secret: key, audio: audio) { [weak self] event in
            guard let self, token == generation else { return }
            switch event {
            case .ready: capture(token: token, pcm: writer)
            case .speaking:
                actions.send(.halt)
                wasMoving = moving
                scroll.apply(.pause, now: now)
                message = label("在听…", "Listening…")
            case .command(let command):
                if wasMoving && (command == .slower || command == .faster) { scroll.apply(.resume, now: now) }
                wasMoving = false
                perform(command)
            case .error:
                fail(label("原声连接已断开，请检查网络和临时凭据", "Live session ended. Check connection and temporary key."))
            }
        }
    }

    private func capture(token: UInt64, pcm: AsyncStream<Data>.Continuation? = nil) {
        let mic = VoiceMicrophone(pcm: pcm) { [weak self] started in
            Task { @MainActor in
                guard let self, token == self.generation else { return }
                guard started else {
                    self.fail(self.label("录音中断，请重新开启", "Recording stopped. Start again."))
                    return
                }
                self.phase = .listening
                self.message = self.label("在听…", "Listening…")
                self.lastActivity = self.now
                if self.recognizer != nil { self.listen() }
                self.ticker = Task { [weak self] in
                    while !Task.isCancelled {
                        try? await Task.sleep(nanoseconds: 50_000_000)
                        guard !Task.isCancelled, let self, self.generation == token else { return }
                        self.tick()
                    }
                }
            }
        }
        microphone = mic
        #if os(iOS)
        StreamAudioPlayer.shared.record(mic)
        #else
        Self.audioQueue.async { mic.start() }
        #endif
    }

    #if os(macOS)
    private static let audioQueue = DispatchQueue(label: "io.fastdesk.voice")
    #endif

    private func listen() {
        guard let recognizer, let microphone else { return }
        phraseID &+= 1
        let id = phraseID
        recognition?.cancel()
        phrases = VoicePhrases()
        turnStart = now
        let request = SFSpeechAudioBufferRecognitionRequest()
        request.requiresOnDeviceRecognition = true
        request.shouldReportPartialResults = true
        request.taskHint = .dictation
        let chinese = recognizer.locale.identifier.hasPrefix("zh")
        request.contextualStrings = VoiceCommand.phrases.values.flatMap { $0 }.filter {
            $0.utf8.contains(where: { $0 > 127 }) == chinese
        }
        microphone.redirect(to: request)
        recognition = recognizer.recognitionTask(with: request) { [weak self] result, error in
            let transcript = result?.bestTranscription.formattedString
            let final = result?.isFinal ?? false
            let failed = error != nil && !final
            Task { @MainActor in
                guard let self, self.phraseID == id else { return }
                if failed {
                    self.fail(self.label("语音识别已中断", "Speech recognition interrupted"))
                    return
                }
                if let transcript { self.receive(transcript, final: final) }
                if final && self.phraseID == id && self.phase == .listening {
                    self.listen()
                }
            }
        }
    }

    private func receive(_ text: String, final: Bool) {
        guard phase == .listening else { return }
        heard = text
        lastActivity = now
        if let command = phrases.update(text, now: now) ?? phrases.settle(now: now, final: final) {
            perform(command)
        } else if final {
            heard = ""
        }
    }

    private func tick() {
        guard phase == .listening else { return }
        if input.pending != nil, input.hasExpired(now: now) {
            _ = input.expire(now: now)
            heard = ""
            message = label("已取消", "Cancelled")
            listen()
        }
        if now - lastActivity > 90 { stop(); return }
        if recognizer != nil && (now - turnStart > 45 || (!heard.isEmpty && now - lastActivity > 2)) {
            heard = ""
            listen()
        }
        if let command = phrases.settle(now: now) { perform(command) }
        if (anchor != nil || pointing) && now >= anchorDeadline {
            clearPoint()
            message = label("请重新选择位置", "Select the point again")
        }
        if let delta = scroll.tick(now: now) {
            actions.send(.scroll(delta))
        } else if message == scrollingLabel {
            message = label("已暂停", "Paused")
        }
    }

    private var scrollingLabel: String { label("滚动中", "Scrolling") }

    private func perform(_ command: VoiceCommand) {
        guard phase == .listening else { return }
        lastActivity = now
        actions.send(.halt)
        scroll.apply(command, now: now)
        if (command == .up || command == .down) && phrases.slowly { scroll.apply(.slower, now: now) }
        heard = ""
        // Rotate the recognizer across sensitive operations. Earlier partials and
        // corrections cannot satisfy a prompt or replay committed dictation.
        defer {
            if recognizer != nil && phase == .listening && !moving { listen() }
        }
        if let effect = input.apply(command, text: phrases.payload, fullAccess: fullAccess,
                                    askBeforeReturn: askBeforeReturn, now: now) {
            clearPoint()
            switch effect {
            case .prompt: break
            case .insert(let text):
                message = label("已输入", "Inserted")
                actions.send(.insert(text))
            case .enter:
                message = label("已按回车", "Return sent")
                actions.send(.enter)
            case .cancelled: message = label("已取消", "Cancelled")
            }
            return
        }
        #if os(macOS)
        if [.zoomIn, .zoomOut, .zoomHere, .resetZoom, .keyboard, .focusOn, .focusOff,
            .focus125, .focus150, .focus175, .focus200].contains(command) {
            message = label("仅移动端支持", "Mobile only")
            return
        }
        #endif
        let point = now < anchorDeadline ? anchor : nil
        clearPoint()
        switch command {
        case .up, .down, .resume, .slower, .faster:
            message = moving ? scrollingLabel : label("先说「往上翻」或「往下翻」", "Say “Scroll up” or “Scroll down”")
        case .pause: message = label("已暂停", "Paused")
        case .left, .right, .higher, .lower:
            let dx: Int16 = command == .left ? -40 : command == .right ? 40 : 0
            let dy: Int16 = command == .higher ? -40 : command == .lower ? 40 : 0
            actions.send(.move(dx, dy))
            message = label("已移动", "Moved")
        case .click, .rightClick, .doubleClick:
            actions.send(.click(button: command == .rightClick ? 3 : 1, count: command == .doubleClick ? 2 : 1))
            message = label("已点击", "Clicked")
        case .askOn, .askOff:
            guard fullAccess else {
                message = label("请先开启完全访问", "Enable Full Access first")
                return
            }
            askBeforeReturn = command == .askOn
            message = askBeforeReturn ? label("发送前确认", "Confirm before sending")
                                      : label("发送将直接按回车", "Send presses Return directly")
        case .accessOn, .accessOff:
            fullAccess = command == .accessOn
            message = fullAccess ? label("完全访问已开启", "Full Access on")
                                 : label("完全访问已关闭", "Full Access off")
        case .focusOn, .focusOff, .focus125, .focus150, .focus175, .focus200:
            let levels: [VoiceCommand: Double] = [.focus125: 1.25, .focus150: 1.5, .focus175: 1.75, .focus200: 2]
            if let level = levels[command] { focusScale = level }
            focusEnabled = command != .focusOff
            message = focusEnabled ? label("聚焦", "Focus") + " \(focusScale)×"
                                   : label("聚焦已关闭", "Focus off")
        case .type, .send, .confirmSend, .confirmType, .cancel: break
        case .zoomHere, .zoomIn, .zoomOut:
            if command == .zoomHere && point == nil { pointNext(zoom: true); return }
            message = command == .zoomOut ? label("已缩小", "Zoomed out") : label("已放大", "Zoomed in")
            actions.send(.zoom(command == .zoomOut ? 1 / 1.6 : 1.6, point))
        case .resetZoom:
            message = label("已恢复大小", "Zoom reset")
            actions.send(.reset)
        case .keyboard: stop(); actions.send(.keyboard)
        case .finish: stop()
        }
    }

    private func clearPoint() {
        pointing = false
        anchor = nil
        zoomAfterPoint = false
    }

    func pointNext(zoom: Bool = false) {
        guard phase == .listening else { return }
        actions.send(.halt)
        phrases.discardPending()
        live?.discardPending()
        wasMoving = false
        lastActivity = now
        scroll.apply(.pause, now: now)
        clearPoint()
        zoomAfterPoint = zoom
        pointing = true
        anchorDeadline = now + 8
        message = label("轻点要放大的位置", "Tap the area to magnify")
    }

    func select(_ point: CGPoint) {
        guard pointing, now < anchorDeadline else { return }
        pointing = false
        anchor = point
        anchorDeadline = now + 8
        if zoomAfterPoint { perform(.zoomIn) }
        else { message = label("已定位 · 说「放大」", "Marked · Say “Zoom in”") }
    }

    func confirm() {
        guard let pending = input.pending else { return }
        perform(pending == .send ? .confirmSend : .confirmType)
    }

    func cancelPrompt() { perform(.cancel) }

    func insertionFailed() {
        fail(label("远端输入失败", "Text input failed"))
    }

    private func fail(_ reason: String) {
        stop()
        phase = .failed
        message = reason
    }

    func stop() {
        generation &+= 1
        phraseID &+= 1
        ticker?.cancel()
        ticker = nil
        preparation?.cancel()
        preparation = nil
        recognition?.cancel()
        recognition = nil
        recognizer = nil
        if let microphone {
            #if os(iOS)
            StreamAudioPlayer.shared.release(microphone)
            #else
            Self.audioQueue.async { microphone.stop() }
            #endif
        }
        microphone = nil
        live?.close()
        live = nil
        scroll = VoiceScroll()
        wasMoving = false
        phrases = VoicePhrases()
        if visible {
            actions.send(.halt)
            clearPoint()
            heard = ""
            askBeforeReturn = true
            input = VoiceInput()
            message = ""
            cloud = false
            phase = .off
        }
    }
}
