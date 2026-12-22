import AVFoundation
import Speech

/// Turns microphone audio into text on the device, with the recognition the system provides.
@MainActor
protocol VoiceEars: AnyObject {
    /// Receives captured audio on the audio thread.
    var sink: @Sendable (AVAudioPCMBuffer) -> Void { get }
    /// Reports the words heard since the last restart. They can still be revised.
    var hear: ((String) -> Void)? { get set }
    var failed: (() -> Void)? { get set }
    /// Seconds the text needs to stay the same before it counts as complete.
    var lag: Double { get }
    /// Forgets what was said so far.
    func restart(hints: [String])
    /// The user paused. Calls back when every word up to now has been reported.
    func flush(_ done: @escaping () -> Void)
    func stop()
}

@MainActor
enum VoiceEarsMaker {
    /// `loading` is called when the system has to download the language first.
    static func open(locale: Locale, loading: @escaping () -> Void) async -> VoiceEars? {
        #if compiler(>=6.2)
        if #available(iOS 26.0, macOS 26.0, *), let ears = await SystemEars.open(locale: locale, loading: loading) {
            return ears
        }
        #endif
        return await RequestEars.open(locale: locale)
    }
}

/// Hears whether somebody is speaking, so a sentence ends when the voice does and
/// not when the text happens to stand still.
final class VoiceLevel: @unchecked Sendable {
    private let lock = NSLock()
    private var noise: Float = 0.01
    private var loudAt = 0.0

    func add(_ buffer: AVAudioPCMBuffer) {
        guard let samples = buffer.floatChannelData?[0], buffer.frameLength > 0 else { return }
        var sum: Float = 0
        for i in 0..<Int(buffer.frameLength) { sum += samples[i] * samples[i] }
        add(level: (sum / Float(buffer.frameLength)).squareRoot(),
            seconds: Double(buffer.frameLength) / buffer.format.sampleRate, now: ProcessInfo.processInfo.systemUptime)
    }

    func add(level: Float, seconds: Double, now: TimeInterval) {
        lock.lock()
        defer { lock.unlock() }
        // Follow the room down at once and up slowly, so speech does not become the noise.
        noise = level < noise ? noise * 0.7 + level * 0.3 : noise * Float(1 + 0.12 * seconds)
        if level > max(noise * 3, 0.0025) { loudAt = now }
    }

    func quiet(now: TimeInterval) -> Double {
        lock.lock()
        defer { lock.unlock() }
        return now - loudAt
    }
}

#if compiler(>=6.2)
/// Listens without a break, so nothing is lost between two sentences.
@available(iOS 26.0, macOS 26.0, *)
final class SystemEars: VoiceEars {
    var hear: ((String) -> Void)?
    var failed: (() -> Void)?
    let sink: @Sendable (AVAudioPCMBuffer) -> Void
    private let analyzer: SpeechAnalyzer
    private let feed: AudioFeed
    private var reader: Task<Void, Never>?
    /// Everything up to here belongs to an earlier sentence.
    private var floor = CMTime.zero
    private var settled = ""

    static func open(locale: Locale, loading: @escaping () -> Void) async -> SystemEars? {
        guard SpeechTranscriber.isAvailable,
              let supported = await SpeechTranscriber.supportedLocale(equivalentTo: locale) else { return nil }
        let transcriber = SpeechTranscriber(locale: supported, transcriptionOptions: [],
                                            reportingOptions: [.volatileResults, .fastResults], attributeOptions: [])
        do {
            if let request = try await AssetInventory.assetInstallationRequest(supporting: [transcriber]) {
                loading()
                try await request.downloadAndInstall()
            }
            guard let format = await SpeechAnalyzer.bestAvailableAudioFormat(compatibleWith: [transcriber]) else { return nil }
            let analyzer = SpeechAnalyzer(modules: [transcriber])
            let (audio, writer) = AsyncStream<AnalyzerInput>.makeStream()
            try await analyzer.start(inputSequence: audio)
            guard !Task.isCancelled else { await analyzer.cancelAndFinishNow(); return nil }
            return SystemEars(analyzer, transcriber, AudioFeed(format: format, writer: writer))
        } catch {
            return nil
        }
    }

    private init(_ analyzer: SpeechAnalyzer, _ transcriber: SpeechTranscriber, _ feed: AudioFeed) {
        self.analyzer = analyzer
        self.feed = feed
        sink = { feed.add($0) }
        reader = Task { [weak self] in
            do {
                for try await result in transcriber.results {
                    guard let self, !Task.isCancelled else { return }
                    take(String(result.text.characters), range: result.range, final: result.isFinal)
                }
            } catch {
                guard !Task.isCancelled else { return }
                self?.failed?()
            }
        }
    }

    private func take(_ text: String, range: CMTimeRange, final: Bool) {
        // A result that began before the restart still holds the old words.
        guard range.end > floor, range.start.seconds > floor.seconds - 0.12 else { return }
        if final { settled += text }
        hear?(final ? settled : settled + text)
    }

    func restart(hints: [String]) {
        floor = feed.time
        settled = ""
        let (analyzer, end) = (analyzer, floor)
        Task { try? await analyzer.finalize(through: end) }
    }

    let lag = 0.12

    func flush(_ done: @escaping () -> Void) {
        let (analyzer, end) = (analyzer, feed.time)
        Task {
            try? await analyzer.finalize(through: end)
            // Results travel on their own path. Let the last one arrive first.
            try? await Task.sleep(nanoseconds: 60_000_000)
            done()
        }
    }

    func stop() {
        reader?.cancel()
        feed.finish()
        let analyzer = analyzer
        Task { await analyzer.cancelAndFinishNow() }
    }
}

/// Converts captured audio to what the recognizer wants and counts how much it got.
@available(iOS 26.0, macOS 26.0, *)
private final class AudioFeed: @unchecked Sendable {
    private let lock = NSLock()
    private let format: AVAudioFormat
    private let writer: AsyncStream<AnalyzerInput>.Continuation
    private var converter: AVAudioConverter?
    private var frames: Int64 = 0

    init(format: AVAudioFormat, writer: AsyncStream<AnalyzerInput>.Continuation) {
        self.format = format
        self.writer = writer
    }

    var time: CMTime {
        lock.lock()
        defer { lock.unlock() }
        return CMTime(value: frames, timescale: CMTimeScale(format.sampleRate))
    }

    func add(_ buffer: AVAudioPCMBuffer) {
        lock.lock()
        defer { lock.unlock() }
        if converter?.inputFormat != buffer.format {
            converter = AVAudioConverter(from: buffer.format, to: format)
            converter?.primeMethod = .none
        }
        let room = AVAudioFrameCount(Double(buffer.frameLength) * format.sampleRate / buffer.format.sampleRate) + 64
        guard let converter, let output = AVAudioPCMBuffer(pcmFormat: format, frameCapacity: room) else { return }
        var offered = false
        var error: NSError?
        converter.convert(to: output, error: &error) { _, status in
            status.pointee = offered ? .noDataNow : .haveData
            defer { offered = true }
            return offered ? nil : buffer
        }
        guard error == nil, output.frameLength > 0 else { return }
        frames += Int64(output.frameLength)
        writer.yield(AnalyzerInput(buffer: output))
    }

    func finish() { writer.finish() }
}
#endif

/// For systems before iOS 26. One request covers one sentence.
final class RequestEars: VoiceEars {
    var hear: ((String) -> Void)?
    var failed: (() -> Void)?
    let sink: @Sendable (AVAudioPCMBuffer) -> Void
    private let recognizer: SFSpeechRecognizer
    private let slot: Slot
    private var task: SFSpeechRecognitionTask?
    private var hints: [String] = []
    private var turn: UInt64 = 0

    private final class Slot: @unchecked Sendable {
        private let lock = NSLock()
        private var request: SFSpeechAudioBufferRecognitionRequest?
        func replace(with next: SFSpeechAudioBufferRecognitionRequest?) {
            lock.lock()
            let old = request
            request = next
            lock.unlock()
            old?.endAudio()
        }
        func add(_ buffer: AVAudioPCMBuffer) {
            lock.lock()
            request?.append(buffer)
            lock.unlock()
        }
    }

    static func open(locale: Locale) async -> RequestEars? {
        let status = await withCheckedContinuation { done in
            SFSpeechRecognizer.requestAuthorization { done.resume(returning: $0) }
        }
        guard status == .authorized, let recognizer = SFSpeechRecognizer(locale: locale),
              recognizer.isAvailable, recognizer.supportsOnDeviceRecognition else { return nil }
        return RequestEars(recognizer)
    }

    private init(_ recognizer: SFSpeechRecognizer) {
        self.recognizer = recognizer
        let slot = Slot()
        self.slot = slot
        sink = { slot.add($0) }
    }

    func restart(hints: [String]) {
        self.hints = hints
        turn &+= 1
        let id = turn
        task?.cancel()
        let request = SFSpeechAudioBufferRecognitionRequest()
        request.requiresOnDeviceRecognition = true
        request.shouldReportPartialResults = true
        request.taskHint = .dictation
        request.contextualStrings = hints
        slot.replace(with: request)
        task = recognizer.recognitionTask(with: request) { [weak self] result, error in
            let text = result?.bestTranscription.formattedString
            let ended = result?.isFinal == true
            let broken = error != nil && !ended
            Task { @MainActor in
                guard let self, self.turn == id else { return }
                if let text { self.hear?(text) }
                // The listener may have started the next sentence just now.
                guard self.turn == id else { return }
                if broken { self.failed?() } else if ended { self.restart(hints: self.hints) }
            }
        }
    }

    let lag = 0.7

    func flush(_ done: @escaping () -> Void) { done() }

    func stop() {
        turn &+= 1
        task?.cancel()
        task = nil
        slot.replace(with: nil)
    }
}
