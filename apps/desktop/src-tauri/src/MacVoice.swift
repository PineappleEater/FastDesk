import AppKit
import Combine

typealias FrameProvider = @convention(c) (UInt64) -> UnsafeMutableRawPointer?
typealias VoiceSink = @convention(c) (UInt64, UnsafePointer<CChar>) -> Void

/// The webview can show state and answer prompts, but it cannot supply transcripts
/// or key events. Only the native recognizer feeds the active Core connection.
@MainActor
private final class MacVoice {
    static var current: MacVoice?
    let token: UInt64
    let session = VoiceSession()
    let sink: VoiceSink
    private var subscriptions: Set<AnyCancellable> = []
    private var scheduled = false

    init(token: UInt64, sink: @escaping VoiceSink) {
        self.token = token
        self.sink = sink
        session.objectWillChange.sink { [weak self] in self?.scheduleStatus() }.store(in: &subscriptions)
        session.actions.sink { [weak self] action in
            switch action {
            case .controls: self?.emit(["op": "controls"])
            case .scroll(let delta): self?.emit(["op": "scroll", "delta": delta])
            case .insert(let text): self?.emit(["op": "insert", "text": text])
            case .enter: self?.emit(["op": "enter"])
            case .target(let x, let y, let count):
                self?.emit(["op": "target", "x": x, "y": y, "count": count])
            case .move(let x, let y): self?.emit(["op": "move", "dx": x, "dy": y])
            case .click(let button, let count): self?.emit(["op": "click", "button": button, "count": count])
            default: break
            }
        }.store(in: &subscriptions)
        NotificationCenter.default.publisher(for: NSApplication.didResignActiveNotification)
            .sink { [weak self] _ in
                guard let self, session.phase != .permission else { return }
                session.stop()
            }.store(in: &subscriptions)
    }

    private func scheduleStatus() {
        guard !scheduled else { return }
        scheduled = true
        DispatchQueue.main.async { [weak self] in
            guard let self else { return }
            scheduled = false
            let prompt = session.input.pending.map { $0 == .send ? "send" : "type" } ?? ""
            emit(["op": "status", "visible": session.visible, "failed": session.phase == .failed,
                  "message": session.status, "prompt": prompt, "full": session.fullAccess,
                  "direct": session.fullAccess && !session.askBeforeReturn])
        }
    }

    private func emit(_ event: [String: Any]) {
        guard let data = try? JSONSerialization.data(withJSONObject: event),
              let json = String(data: data, encoding: .utf8) else { return }
        json.withCString { sink(token, $0) }
    }
}

@_cdecl("fastdesk_voice_control")
func controlVoice(_ token: UInt64, _ operation: Int32, _ sink: @escaping VoiceSink, _ frame: @escaping FrameProvider) {
    DispatchQueue.main.async {
        if operation == 1 || operation == 2 {
            MacVoice.current?.session.stop()
            let voice = MacVoice(token: token, sink: sink)
            MacVoice.current = voice
            voice.session.frameProvider = {
                guard let raw = frame(token) else { return nil }
                return Unmanaged<CVPixelBuffer>.fromOpaque(raw).takeRetainedValue()
            }
            voice.session.begin(VoiceStart(locale: operation == 1 ? "zh-CN" : "en-US"))
            return
        }
        guard let voice = MacVoice.current, voice.token == token else { return }
        switch operation {
        case 3: voice.session.confirm()
        case 4: voice.session.cancelPrompt()
        case 5: voice.session.fullAccess.toggle()
        case 6: if voice.session.fullAccess { voice.session.askBeforeReturn.toggle() }
        default:
            voice.session.stop()
            MacVoice.current = nil
        }
    }
}
