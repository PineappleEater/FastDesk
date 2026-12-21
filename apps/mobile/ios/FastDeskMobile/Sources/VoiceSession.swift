import AVFoundation
import Combine
import Speech
import UIKit

struct VoiceStart {
    var locale: String
    var dictation = false
    var secret: String?
}

@MainActor
final class VoiceSession: ObservableObject {
    enum Action {
        case halt, scroll(Int16), page(up: Bool), find, keyboard, files(VoiceFileQuery?), reset
        case zoom(CGFloat, CGPoint?)
        case insert(String)
    }

    enum Phase: Equatable { case off, permission, connecting, listening, dictating, review, failed }
    @Published private(set) var phase: Phase = .off
    @Published private(set) var message = ""
    @Published private(set) var pointing = false
    @Published private(set) var anchor: CGPoint?
    @Published private(set) var draft = ""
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
        let token = generation
        phase = .permission
        cloud = mode.secret != nil
        message = mobileActionLabel("准备麦克风…", "Preparing microphone…")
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
            // System permission sheets temporarily inactivate the scene.
            for _ in 0..<20 where UIApplication.shared.applicationState == .inactive {
                try? await Task.sleep(nanoseconds: 100_000_000)
                guard !Task.isCancelled else { return }
            }
            guard let self, generation == token else { return }
            guard UIApplication.shared.applicationState == .active else { stop(); return }
            phase = .connecting
            if let key = mode.secret {
                startLive(key, token: token)
            } else {
                guard let speech = SFSpeechRecognizer(locale: Locale(identifier: mode.locale)),
                      speech.isAvailable, speech.supportsOnDeviceRecognition else {
                    fail(mobileActionLabel("此语言的本机识别不可用", "On-device speech unavailable for this language"))
                    return
                }
                recognizer = speech
                capture(token: token, dictation: mode.dictation)
            }
        }
    }

    private static func microphonePermission() async -> Bool {
        await withCheckedContinuation { continuation in
            AVAudioSession.sharedInstance().requestRecordPermission { continuation.resume(returning: $0) }
        }
    }

    private static func speechPermission() async -> SFSpeechRecognizerAuthorizationStatus {
        await withCheckedContinuation { continuation in
            SFSpeechRecognizer.requestAuthorization { continuation.resume(returning: $0) }
        }
    }

    private func startLive(_ key: String, token: UInt64) {
        message = mobileActionLabel("连接原声模式…", "Connecting live audio…")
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
                message = mobileActionLabel("在听…", "Listening…")
            case .command(let command):
                if wasMoving && (command == .slower || command == .faster) { scroll.apply(.resume, now: now) }
                wasMoving = false
                perform(command)
            case .error:
                fail(mobileActionLabel("原声连接已断开，请检查网络和临时凭据", "Live session ended. Check connection and temporary key."))
            }
        }
    }

    private func capture(token: UInt64, dictation: Bool = false, pcm: AsyncStream<Data>.Continuation? = nil) {
        let mic = VoiceMicrophone(pcm: pcm) { [weak self] started in
            Task { @MainActor in
                guard let self, token == self.generation else { return }
                guard started else {
                    self.fail(mobileActionLabel("录音中断，请重新开启", "Recording stopped. Start again."))
                    return
                }
                self.phase = dictation ? .dictating : .listening
                self.message = dictation ? mobileActionLabel("说出要输入的文字", "Dictate text") : mobileActionLabel("在听 · 试试「往下翻」", "Listening · Try “Scroll down”")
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
        StreamAudioPlayer.shared.record(mic)
    }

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
        if phase == .listening {
            request.taskHint = .confirmation
            let chinese = recognizer.locale.identifier.hasPrefix("zh")
            request.contextualStrings = VoiceCommand.phrases.values.flatMap { $0 }.filter {
                $0.utf8.contains(where: { $0 > 127 }) == chinese
            }
        } else { request.taskHint = .dictation }
        microphone.redirect(to: request)
        recognition = recognizer.recognitionTask(with: request) { [weak self] result, error in
            let transcript = result?.bestTranscription.formattedString
            let final = result?.isFinal ?? false
            let failed = error != nil && !final
            Task { @MainActor in
                guard let self, self.phraseID == id else { return }
                if failed {
                    self.fail(mobileActionLabel("语音识别已中断", "Speech recognition interrupted"))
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
        if phase == .dictating {
            draft = text
            if final { review() }
            return
        }
        guard phase == .listening else { return }
        if let command = phrases.update(text, now: now) ?? phrases.settle(now: now, final: final) {
            perform(command)
        }
    }

    private func tick() {
        if phase == .dictating {
            if now - turnStart > 40 { review() }
            return
        }
        guard phase == .listening else { return }
        if now - lastActivity > 90 { stop(); return }
        if recognizer != nil && now - turnStart > 45 { listen() }
        if let command = phrases.settle(now: now) { perform(command) }
        if (anchor != nil || pointing) && now >= anchorDeadline {
            clearPoint()
            message = mobileActionLabel("请重新选择位置", "Select the point again")
        }
        if let delta = scroll.tick(now: now) {
            actions.send(.scroll(delta))
        } else if message == scrollingLabel {
            message = mobileActionLabel("已暂停 · 可说「继续」", "Paused · Say “Continue”")
        }
    }

    private var scrollingLabel: String { mobileActionLabel("滚动中 · 说「停」暂停", "Scrolling · Say “Stop”") }

    private func perform(_ command: VoiceCommand) {
        guard phase == .listening else { return }
        lastActivity = now
        actions.send(.halt)
        scroll.apply(command, now: now)
        if (command == .up || command == .down) && phrases.slowly { scroll.apply(.slower, now: now) }
        let point = now < anchorDeadline ? anchor : nil
        clearPoint()
        switch command {
        case .up, .down, .resume, .slower, .faster:
            message = moving ? scrollingLabel : mobileActionLabel("先说「往上翻」或「往下翻」", "Say “Scroll up” or “Scroll down”")
        case .pause: message = mobileActionLabel("已暂停 · 可说「继续」", "Paused · Say “Continue”")
        case .pageUp, .pageDown:
            message = command == .pageUp ? mobileActionLabel("上一页", "Page up") : mobileActionLabel("下一页", "Page down")
            actions.send(.page(up: command == .pageUp))
        case .zoomHere, .zoomIn, .zoomOut:
            if command == .zoomHere && point == nil { pointNext(zoom: true); return }
            message = command == .zoomOut ? mobileActionLabel("已缩小", "Zoomed out") : mobileActionLabel("已放大", "Zoomed in")
            actions.send(.zoom(command == .zoomOut ? 1 / 1.6 : 1.6, point))
        case .resetZoom:
            message = mobileActionLabel("已恢复大小", "Zoom reset")
            actions.send(.reset)
        case .find: stop(); actions.send(.find)
        case .keyboard: stop(); actions.send(.keyboard)
        case .files:
            let search = phrases.search
            stop()
            actions.send(.files(search))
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
        message = mobileActionLabel("轻点要放大的位置", "Tap the area to magnify")
    }

    func select(_ point: CGPoint) {
        guard pointing, now < anchorDeadline else { return }
        pointing = false
        anchor = point
        anchorDeadline = now + 8
        if zoomAfterPoint { perform(.zoomIn) }
        else { message = mobileActionLabel("已定位 · 说「放大」", "Marked · Say “Zoom in”") }
    }

    func review() {
        guard phase == .dictating else { return }
        guard let text = VoiceDraft.prepare(draft) else {
            fail(mobileActionLabel("请听写一段较短的单行文字", "Dictate a shorter single line"))
            return
        }
        stop()
        draft = text
        phase = .review
    }

    func confirm() {
        guard phase == .review else { return }
        let text = draft
        stop()
        actions.send(.insert(text))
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
        if let microphone { StreamAudioPlayer.shared.release(microphone) }
        microphone = nil
        live?.close()
        live = nil
        scroll = VoiceScroll()
        wasMoving = false
        phrases = VoicePhrases()
        if visible {
            actions.send(.halt)
            clearPoint()
            draft = ""
            message = ""
            cloud = false
            phase = .off
        }
    }
}
