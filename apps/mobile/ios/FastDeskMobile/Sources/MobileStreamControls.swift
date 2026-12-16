import AVFoundation
import Speech
import SwiftUI
import UIKit
import UIKit.UIGestureRecognizerSubclass

struct MobileActionFailure: Decodable {
    let error: String?
}

struct MobileActionCommand: Encodable {
    var action: String? = nil
    var mode: String? = nil
    var viewport_w: Int? = nil
    var viewport_h: Int? = nil
    var window_id: String? = nil
    var display_id: String? = nil
    var activate_window: Bool? = nil
    var x: CGFloat? = nil
    var y: CGFloat? = nil
    var text: String? = nil
    var quote: String? = nil
    var id: String? = nil
    var generation: String? = nil
}

struct MobileWindow: Decodable, Sendable, Identifiable, Equatable {
    let id: String
    let title: String
    let x: CGFloat
    let y: CGFloat
    let w: CGFloat
    let h: CGFloat

    var rect: CGRect { CGRect(x: x, y: y, width: w, height: h) }
}

struct MobileWindowList: Decodable, Sendable {
    let windows: [MobileWindow]
}

struct MobileDisplayProfile: Decodable, Sendable {
    let ok: Bool
    let width: UInt32?
    let height: UInt32?
    let dpi_percent: Int32?
    let target_display_id: String?
    let window: MobileWindow?
}

struct MobileTarget: Decodable, Sendable {
    let role: String
}

struct MobileSelection: Decodable, Sendable, Equatable {
    let text: String
    let x: CGFloat
    let y: CGFloat
    let w: CGFloat
    let h: CGFloat

    var rect: CGRect { CGRect(x: x, y: y, width: w, height: h) }
}

struct MobileSelectionResponse: Decodable, Sendable {
    let text: String?
    let x: CGFloat?
    let y: CGFloat?
    let w: CGFloat?
    let h: CGFloat?

    var selection: MobileSelection? {
        guard let text, !text.isEmpty, let x, let y, let w, let h, w > 0, h > 0 else { return nil }
        return MobileSelection(text: text, x: x, y: y, w: w, h: h)
    }
}

struct MobileAgentFocus: Decodable, Sendable, Equatable {
    let x: CGFloat
    let y: CGFloat
    let w: CGFloat
    let h: CGFloat
    let step_label: String
    let requires_confirm: Bool

    var rect: CGRect { CGRect(x: x, y: y, width: w, height: h) }
}

struct MobileAgentResponse: Decodable, Sendable, Equatable {
    enum State: String, Decodable, Sendable {
        case thinking, ready, running, paused, confirm, done
    }

    let id: String
    let message: String
    let state: State
    let focus: MobileAgentFocus?
    let confirmation: String?
    let seq: UInt64?
}

struct MobilePrecisionEvent: Encodable {
    let phase: String
    let fingers: Int
    let x: CGFloat
    let y: CGFloat
    let time_ms: UInt64
    let single: Bool
    let magnet: Bool
}

struct MobilePrecisionResult: Decodable {
    enum Kind: String, Decodable {
        case none, move, tap, double, pick, `switch`, scroll, cancel
    }

    let kind: Kind
    let dx: CGFloat
    let dy: CGFloat
    let finished: Bool
}

struct MobileCamera: Equatable {
    let center: CGPoint
    let zoom: CGFloat
    let crop: CGRect?

    init(center: CGPoint, zoom: CGFloat, crop: CGRect? = nil) {
        self.center = center
        self.zoom = zoom
        self.crop = crop
    }
}

struct MobileCanvasGeometry: Equatable {
    var bounds = CGRect.zero
    var image = CGRect.zero

    func project(_ desktopPoint: CGPoint) -> CGPoint {
        CGPoint(x: image.minX + desktopPoint.x * image.width, y: image.minY + desktopPoint.y * image.height)
    }

    func project(_ desktopRect: CGRect) -> CGRect {
        CGRect(origin: project(desktopRect.origin), size: CGSize(width: desktopRect.width * image.width, height: desktopRect.height * image.height))
    }

    func desktopPoint(at point: CGPoint) -> CGPoint {
        guard image.width > 0, image.height > 0 else { return CGPoint(x: 0.5, y: 0.5) }
        return CGPoint(
            x: min(max((point.x - image.minX) / image.width, 0), 1),
            y: min(max((point.y - image.minY) / image.height, 0), 1)
        )
    }
}

struct MobilePrecisionSurface: UIViewRepresentable {
    var single: Bool
    var magnet: Bool
    var resetToken: Int
    var onResult: (MobilePrecisionResult) -> Void
    var onCancelled: () -> Void

    func makeUIView(context: Context) -> PadView {
        PadView(frame: .zero)
    }

    func updateUIView(_ view: PadView, context: Context) {
        view.configure(single: single, magnet: magnet, resetToken: resetToken)
        view.onResult = onResult
        view.onCancelled = onCancelled
    }

    final class PadView: UIView {
        private let handle = fastdesk_mobile_precision_create()
        private var touches = Set<UITouch>()
        private var shouldIgnoreRemainingTouches = false
        private var resetToken = 0
        private var single = false
        private var magnet = false
        var onResult: ((MobilePrecisionResult) -> Void)?
        var onCancelled: (() -> Void)?

        override init(frame: CGRect) {
            super.init(frame: frame)
            isMultipleTouchEnabled = true
            isAccessibilityElement = true
            accessibilityLabel = mobileActionLabel("精密触控板", "Precision trackpad")
        }

        @available(*, unavailable)
        required init?(coder: NSCoder) { fatalError("init(coder:) has not been implemented") }

        deinit {
            if let handle { fastdesk_mobile_precision_destroy(handle) }
        }

        func configure(single: Bool, magnet: Bool, resetToken: Int) {
            if self.resetToken != resetToken || self.single != single {
                update("cancel", publish: false)
                shouldIgnoreRemainingTouches = !touches.isEmpty
            }
            self.resetToken = resetToken
            self.single = single
            self.magnet = magnet
        }

        override func touchesBegan(_ newTouches: Set<UITouch>, with event: UIEvent?) {
            let wasEmpty = touches.isEmpty
            touches.formUnion(newTouches)
            guard !shouldIgnoreRemainingTouches else { return }
            if touches.count > 2 {
                update("cancel")
                shouldIgnoreRemainingTouches = true
                onCancelled?()
            } else {
                update(wasEmpty ? "begin" : "move")
            }
        }

        override func touchesMoved(_ movedTouches: Set<UITouch>, with event: UIEvent?) {
            guard !shouldIgnoreRemainingTouches else { return }
            update("move")
        }

        override func touchesEnded(_ endedTouches: Set<UITouch>, with event: UIEvent?) {
            if !shouldIgnoreRemainingTouches {
                update("end")
                shouldIgnoreRemainingTouches = true
            }
            touches.subtract(endedTouches)
            if touches.isEmpty { shouldIgnoreRemainingTouches = false }
        }

        override func touchesCancelled(_ cancelledTouches: Set<UITouch>, with event: UIEvent?) {
            update("cancel")
            touches.subtract(cancelledTouches)
            shouldIgnoreRemainingTouches = !touches.isEmpty
            onCancelled?()
        }

        private func update(_ phase: String, publish: Bool = true) {
            guard let handle else { return }
            let count = min(max(touches.count, 1), 2)
            let total = touches.reduce(CGPoint.zero) { total, touch in
                let point = touch.location(in: self)
                return CGPoint(x: total.x + point.x, y: total.y + point.y)
            }
            let event = MobilePrecisionEvent(
                phase: phase, fingers: count, x: total.x / CGFloat(count), y: total.y / CGFloat(count),
                time_ms: UInt64(ProcessInfo.processInfo.systemUptime * 1000),
                single: single, magnet: magnet
            )
            if let result = RustCoreBridge.precisionUpdate(handle, event: event), publish {
                onResult?(result)
            }
        }
    }
}

struct MobilePadButton: UIViewRepresentable {
    let label: String
    let resetToken: Int
    var onTap: (Bool) -> Void
    var onHold: (() -> Void)? = nil
    var onCancelled: () -> Void

    func makeUIView(context: Context) -> PressView {
        PressView(frame: .zero)
    }

    func updateUIView(_ view: PressView, context: Context) {
        view.accessibilityLabel = label
        view.resetToken = resetToken
        view.onTap = onTap
        view.onHold = onHold
        view.onCancelled = onCancelled
    }

    final class PressView: UIView {
        var resetToken = 0 {
            didSet {
                if oldValue != resetToken {
                    invalidate()
                    previousTap = nil
                }
            }
        }
        var onTap: ((Bool) -> Void)?
        var onHold: (() -> Void)?
        var onCancelled: (() -> Void)?
        private var timer: Timer?
        private var start: CGPoint?
        private var previousTap: (CGPoint, TimeInterval)?
        private var held = false

        override init(frame: CGRect) {
            super.init(frame: frame)
            isAccessibilityElement = true
            accessibilityTraits = .button
        }

        @available(*, unavailable)
        required init?(coder: NSCoder) { fatalError("init(coder:) has not been implemented") }

        override func accessibilityActivate() -> Bool {
            onTap?(false)
            return true
        }

        override func touchesBegan(_ touches: Set<UITouch>, with event: UIEvent?) {
            guard let point = touches.first?.location(in: self) else { return }
            start = point
            held = false
            if onHold != nil {
                timer = Timer.scheduledTimer(withTimeInterval: 0.32, repeats: false) { [weak self] _ in
                    guard let self, self.start != nil else { return }
                    self.previousTap = nil
                    self.held = true
                    self.onHold?()
                }
            }
        }

        override func touchesMoved(_ touches: Set<UITouch>, with event: UIEvent?) {
            guard let point = touches.first?.location(in: self), let start,
                  hypot(point.x - start.x, point.y - start.y) > 5 else { return }
            invalidate()
        }

        override func touchesEnded(_ touches: Set<UITouch>, with event: UIEvent?) {
            defer { invalidate() }
            guard !held, let start, let time = touches.first?.timestamp else { return }
            var double = false
            if let (point, previousTime) = previousTap {
                double = time - previousTime <= 0.42 && hypot(point.x - start.x, point.y - start.y) <= 14
            }
            previousTap = double ? nil : (start, time)
            onTap?(double)
        }

        override func touchesCancelled(_ touches: Set<UITouch>, with event: UIEvent?) {
            invalidate()
            previousTap = nil
            onCancelled?()
        }

        private func invalidate() {
            timer?.invalidate()
            timer = nil
            start = nil
        }
    }
}

struct MobileTouchMonitor: UIViewRepresentable {
    var onTouch: () -> Void

    func makeUIView(context: Context) -> MonitorView { MonitorView(frame: .zero) }

    func updateUIView(_ view: MonitorView, context: Context) {
        view.monitor.onTouch = onTouch
    }

    final class MonitorView: UIView {
        let monitor = TouchGesture(target: nil, action: nil)

        override func didMoveToWindow() {
            super.didMoveToWindow()
            monitor.view?.removeGestureRecognizer(monitor)
            monitor.cancelsTouchesInView = false
            monitor.delaysTouchesBegan = false
            monitor.delaysTouchesEnded = false
            monitor.allowedTouchTypes = [NSNumber(value: UITouch.TouchType.direct.rawValue)]
            window?.addGestureRecognizer(monitor)
        }
    }

    final class TouchGesture: UIGestureRecognizer {
        var onTouch: (() -> Void)?

        override func touchesBegan(_ touches: Set<UITouch>, with event: UIEvent) {
            onTouch?()
            state = .failed
        }
    }
}

@MainActor
final class MobileVoiceInput: ObservableObject {
    @Published private(set) var recording = false

    private let engine = AVAudioEngine()
    private var request: SFSpeechAudioBufferRecognitionRequest?
    private var recognition: SFSpeechRecognitionTask?
    private var previousAudio: (AVAudioSession.Category, AVAudioSession.Mode, AVAudioSession.CategoryOptions)?
    private var generation = 0
    private var pressed = false
    private var transcript = ""
    private var completion: ((String) -> Void)?

    func start(onError: @escaping (String) -> Void, onText: @escaping (String) -> Void) {
        guard !pressed else { return }
        cancel()
        pressed = true
        let token = generation
        SFSpeechRecognizer.requestAuthorization { [weak self] status in
            Task { @MainActor in
                guard let self, self.generation == token, self.pressed else { return }
                guard status == .authorized else {
                    self.cancel()
                    onError(mobileActionLabel("请在设置中允许语音识别", "Allow Speech Recognition in Settings"))
                    return
                }
                AVAudioSession.sharedInstance().requestRecordPermission { [weak self] allowed in
                    Task { @MainActor in
                        guard let self, self.generation == token, self.pressed else { return }
                        guard allowed else {
                            self.cancel()
                            onError(mobileActionLabel("请在设置中允许麦克风", "Allow microphone access in Settings"))
                            return
                        }
                        do {
                            try self.begin(token: token, onError: onError, onText: onText)
                        } catch {
                            self.cancel()
                            onError(error.localizedDescription)
                        }
                    }
                }
            }
        }
    }

    func end() {
        pressed = false
        guard let request else { return }
        stopAudio()
        request.endAudio()
        let token = generation
        Task { @MainActor [weak self] in
            try? await Task.sleep(nanoseconds: 1_200_000_000)
            guard let self, self.generation == token, self.request != nil else { return }
            self.finish()
        }
    }

    func cancel() {
        generation &+= 1
        pressed = false
        stopAudio()
        recognition?.cancel()
        recognition = nil
        request = nil
        transcript = ""
        completion = nil
    }

    private func begin(token: Int, onError: @escaping (String) -> Void, onText: @escaping (String) -> Void) throws {
        let language = Locale.preferredLanguages.first ?? Locale.current.identifier
        guard let recognizer = SFSpeechRecognizer(locale: Locale(identifier: language)),
              recognizer.isAvailable, recognizer.supportsOnDeviceRecognition else {
            throw RustBridgeError.message(mobileActionLabel("设备上的语音识别不可用，请使用文字", "On-device speech recognition is unavailable. Type your request instead."))
        }

        let audio = AVAudioSession.sharedInstance()
        previousAudio = (audio.category, audio.mode, audio.categoryOptions)
        try audio.setCategory(.playAndRecord, mode: .default, options: [.defaultToSpeaker, .mixWithOthers])
        try audio.setActive(true)
        let input = engine.inputNode
        let format = input.outputFormat(forBus: 0)
        guard format.channelCount > 0, format.sampleRate > 0 else {
            throw RustBridgeError.message(mobileActionLabel("没有可用的麦克风", "No microphone is available"))
        }

        let request = SFSpeechAudioBufferRecognitionRequest()
        request.requiresOnDeviceRecognition = true
        request.shouldReportPartialResults = true
        self.request = request
        completion = onText
        input.installTap(onBus: 0, bufferSize: 1024, format: format) { buffer, _ in
            request.append(buffer)
        }
        recording = true
        engine.prepare()
        try engine.start()

        recognition = recognizer.recognitionTask(with: request) { [weak self] result, error in
            Task { @MainActor in
                guard let self, self.generation == token else { return }
                if let result { self.transcript = result.bestTranscription.formattedString }
                if result?.isFinal == true || (error != nil && !self.transcript.isEmpty) {
                    self.finish()
                } else if let error {
                    self.cancel()
                    onError(error.localizedDescription)
                }
            }
        }
    }

    private func stopAudio() {
        if recording {
            engine.stop()
            engine.inputNode.removeTap(onBus: 0)
            recording = false
        }
        if let (category, mode, options) = previousAudio {
            try? AVAudioSession.sharedInstance().setCategory(category, mode: mode, options: options)
            previousAudio = nil
        }
    }

    private func finish() {
        let text = transcript.trimmingCharacters(in: .whitespacesAndNewlines)
        let callback = completion
        cancel()
        if !text.isEmpty { callback?(text) }
    }
}


struct MobilePrecisionPad: View {
    let height: CGFloat
    let resizable: Bool
    let single: Bool
    let magnet: Bool
    let resetToken: Int
    let locked: Bool
    let onResize: (CGFloat, Bool) -> Void
    let onResult: (MobilePrecisionResult) -> Void
    let onButton: (UInt8, Bool) -> Void
    let onLock: () -> Void
    let onScroll: (CGFloat, CGFloat) -> Void
    let onCancelled: () -> Void

    var body: some View {
        VStack(spacing: 1) {
            if resizable {
                Capsule()
                    .fill(.white.opacity(0.38))
                    .frame(width: 38, height: 4)
                    .frame(maxWidth: .infinity)
                    .frame(height: 25)
                    .contentShape(Rectangle())
                    .gesture(
                        DragGesture(minimumDistance: 2, coordinateSpace: .global)
                            .onChanged { onResize($0.translation.height, false) }
                            .onEnded { onResize($0.translation.height, true) }
                    )
                    .accessibilityLabel(mobileActionLabel("调整触控板高度", "Adjust trackpad height"))
                    .accessibilityAdjustableAction { direction in
                        onResize(direction == .increment ? -24 : 24, true)
                    }
            }
            HStack(spacing: 1) {
                VStack(spacing: 1) {
                    MobilePrecisionSurface(single: single, magnet: magnet, resetToken: resetToken,
                                           onResult: onResult, onCancelled: onCancelled)
                        .background(.white.opacity(0.05))
                        .overlay(alignment: .center) {
                            Image(systemName: "cursorarrow.rays")
                                .font(.title3)
                                .foregroundStyle(.white.opacity(0.20))
                                .allowsHitTesting(false)
                        }
                    GeometryReader { geometry in
                        let width = max(0, geometry.size.width - 1)
                        HStack(spacing: 1) {
                            mouseButton(mobileActionLabel("左键", "Left click"), button: 1)
                                .frame(width: width * 0.618)
                            mouseButton(mobileActionLabel("右键", "Right click"), button: 3)
                                .frame(width: width * 0.382)
                        }
                    }
                    .frame(height: 44)
                }
                Image(systemName: "arrow.up.and.down")
                    .frame(width: 32)
                    .frame(maxHeight: .infinity)
                    .background(.white.opacity(0.08))
                    .overlay {
                        MobileScrollRail(vertical: true, resetToken: resetToken, onDelta: onScroll, onCancelled: onCancelled)
                    }
            }
            HStack(spacing: 1) {
                Image(systemName: "arrow.left.and.right")
                    .frame(maxWidth: .infinity)
                    .frame(height: 34)
                    .background(.white.opacity(0.08))
                    .overlay {
                        MobileScrollRail(vertical: false, resetToken: resetToken, onDelta: onScroll, onCancelled: onCancelled)
                    }
                Button(action: onLock) {
                    Image(systemName: locked ? "lock.fill" : "lock.open")
                        .frame(width: 42, height: 34)
                        .background(locked ? .blue.opacity(0.65) : .white.opacity(0.08))
                }
                .buttonStyle(.plain)
                .accessibilityLabel(mobileActionLabel("拖拽锁", "Drag lock"))
            }
        }
        .frame(height: max(106, height))
        .background(Color(red: 0.11, green: 0.14, blue: 0.20))
        .clipShape(RoundedRectangle(cornerRadius: 14))
        .font(.subheadline.weight(.semibold))
        .foregroundStyle(.white.opacity(0.84))
    }

    private func mouseButton(_ title: String, button: UInt8) -> some View {
        Text(title)
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .background(button == 1 && locked ? .blue.opacity(0.55) : .white.opacity(0.09))
            .overlay {
                MobilePadButton(label: title, resetToken: resetToken, onTap: { onButton(button, $0) },
                                onHold: button == 1 ? onLock : nil, onCancelled: onCancelled)
            }
    }
}

private struct MobileScrollRail: UIViewRepresentable {
    let vertical: Bool
    let resetToken: Int
    let onDelta: (CGFloat, CGFloat) -> Void
    let onCancelled: () -> Void

    func makeUIView(context: Context) -> RailView { RailView(frame: .zero) }

    func updateUIView(_ view: RailView, context: Context) {
        view.vertical = vertical
        view.resetToken = resetToken
        view.onDelta = onDelta
        view.onCancelled = onCancelled
        view.accessibilityLabel = vertical
            ? mobileActionLabel("上下滚动", "Vertical scroll")
            : mobileActionLabel("左右滚动", "Horizontal scroll")
    }

    final class RailView: UIView {
        var vertical = false
        var resetToken = 0 {
            didSet {
                if oldValue != resetToken {
                    position = nil
                    ticks = 0
                }
            }
        }
        var onDelta: ((CGFloat, CGFloat) -> Void)?
        var onCancelled: (() -> Void)?
        private var position: CGPoint?
        private var ticks: CGFloat = 0
        private let haptic = UISelectionFeedbackGenerator()

        override init(frame: CGRect) {
            super.init(frame: frame)
            isAccessibilityElement = true
            accessibilityTraits = .adjustable
        }

        @available(*, unavailable)
        required init?(coder: NSCoder) { fatalError("init(coder:) has not been implemented") }

        override func touchesBegan(_ touches: Set<UITouch>, with event: UIEvent?) {
            position = touches.first?.location(in: self)
            ticks = 0
            haptic.prepare()
        }

        override func touchesMoved(_ touches: Set<UITouch>, with event: UIEvent?) {
            guard let point = touches.first?.location(in: self), let position else { return }
            let delta = vertical ? point.y - position.y : point.x - position.x
            self.position = point
            scroll(delta)
        }

        override func touchesEnded(_ touches: Set<UITouch>, with event: UIEvent?) {
            position = nil
        }

        override func touchesCancelled(_ touches: Set<UITouch>, with event: UIEvent?) {
            position = nil
            onCancelled?()
        }

        override func accessibilityIncrement() { scroll(25) }
        override func accessibilityDecrement() { scroll(-25) }

        private func scroll(_ delta: CGFloat) {
            onDelta?(vertical ? 0 : delta, vertical ? delta : 0)
            ticks += abs(delta)
            if ticks >= 14 {
                ticks.formTruncatingRemainder(dividingBy: 14)
                haptic.selectionChanged()
                haptic.prepare()
            }
        }
    }
}



struct MobileSelectionHandleSurface: UIViewRepresentable {
    let label: String
    let onUpdate: (CGSize, Bool) -> Void
    let onCancelled: () -> Void

    func makeUIView(context: Context) -> HandleView { HandleView(frame: .zero) }

    func updateUIView(_ view: HandleView, context: Context) {
        view.accessibilityLabel = label
        view.onUpdate = onUpdate
        view.onCancelled = onCancelled
    }

    final class HandleView: UIView {
        var onUpdate: ((CGSize, Bool) -> Void)?
        var onCancelled: (() -> Void)?
        private var start: CGPoint?

        override init(frame: CGRect) {
            super.init(frame: frame)
            isAccessibilityElement = true
            accessibilityTraits = .adjustable
        }

        @available(*, unavailable)
        required init?(coder: NSCoder) { fatalError("init(coder:) has not been implemented") }

        override func touchesBegan(_ touches: Set<UITouch>, with event: UIEvent?) {
            start = touches.first?.location(in: window)
            if start != nil { onUpdate?(.zero, false) }
        }

        override func touchesMoved(_ touches: Set<UITouch>, with event: UIEvent?) {
            sendUpdate(touches, finished: false)
        }

        override func touchesEnded(_ touches: Set<UITouch>, with event: UIEvent?) {
            sendUpdate(touches, finished: true)
            start = nil
        }

        override func touchesCancelled(_ touches: Set<UITouch>, with event: UIEvent?) {
            start = nil
            onCancelled?()
        }

        override func accessibilityIncrement() { onUpdate?(CGSize(width: 8, height: 0), true) }
        override func accessibilityDecrement() { onUpdate?(CGSize(width: -8, height: 0), true) }

        private func sendUpdate(_ touches: Set<UITouch>, finished: Bool) {
            guard let point = touches.first?.location(in: window), let start else { return }
            onUpdate?(CGSize(width: point.x - start.x, height: point.y - start.y), finished)
        }
    }
}
