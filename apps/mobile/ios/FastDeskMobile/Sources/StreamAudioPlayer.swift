import AVFoundation
import AudioToolbox
import Foundation
import OSLog

// The Rust stream engine and AVAudioSession are process-wide. Generation checks
// keep an earlier view's stop or mute command from affecting its successor.
final class StreamAudioPlayer: @unchecked Sendable {
    static let shared = StreamAudioPlayer()

    private static let maximumPacketBytes = 1_400
    private static let maxFramesPerPacket: AVAudioFrameCount = 5_760
    private let queue = DispatchQueue(label: "com.fastdesk.mobile.core-audio", qos: .userInitiated)
    private let log = Logger(subsystem: "com.fastdesk.mobile", category: "CoreAudio")

    // All mutable state, including playback buffers, belongs to the serial queue.
    private var generation: UInt64 = 0
    private var muted = false
    private var micEnabled = false
    private var timer: DispatchSourceTimer?
    private var playback: Playback?
    private var micCapture: MicCapture?
    private var onMicLevel: ((Float) -> Void)?
    private var retryPlaybackAfter = DispatchTime.now()
    private var packet = [UInt8](repeating: 0, count: StreamAudioPlayer.maximumPacketBytes)
    private var packetLength = 0

    private init() {}

    func start(generation: UInt64, muted: Bool) {
        queue.async {
            guard generation != 0, RustCoreBridge.coreAudioGeneration() == generation else { return }
            let keepMic = self.micEnabled
            let keepLevel = self.onMicLevel
            self.stopPolling()
            self.generation = generation
            self.muted = muted
            if !muted { self.startPolling() }
            if keepMic && self.micCapture == nil {
                self.startMicCaptureLocked(onLevel: keepLevel)
            }
        }
    }

    func setMuted(_ muted: Bool, generation: UInt64) {
        queue.async {
            guard self.generation == generation, self.muted != muted else { return }
            self.muted = muted
            if muted {
                self.stopPolling()
            } else {
                // Discard samples received while muted before resuming playback.
                for _ in 0..<16 {
                    if self.pollPacket() == 0 { break }
                }
                self.startPolling()
            }
        }
    }

    func setMicEnabled(_ enabled: Bool, generation: UInt64, onLevel: ((Float) -> Void)? = nil) {
        queue.async {
            guard generation == 0 || self.generation == generation || self.generation == 0 else { return }
            if enabled && self.generation == 0 {
                self.generation = generation
            }
            self.onMicLevel = enabled ? onLevel : nil
            if self.micEnabled == enabled && (enabled == (self.micCapture != nil)) {
                return
            }
            self.micEnabled = enabled
            // Restart playback cleanly whenever audio session category switches (.playback <-> .playAndRecord).
            if let existing = self.playback {
                existing.stop(deactivateSession: false)
                self.playback = nil
                self.packetLength = 0
                self.retryPlaybackAfter = .now()
            }
            if enabled {
                self.startMicCaptureLocked(onLevel: onLevel)
            } else {
                self.micCapture?.stop(deactivateSession: self.playback == nil && self.muted)
                self.micCapture = nil
                onLevel?(0)
                if !self.muted {
                    try? Self.configureSession(voiceMode: false)
                }
            }
        }
    }

    private func startMicCaptureLocked(onLevel: ((Float) -> Void)?) {
        micCapture?.stop(deactivateSession: false)
        micCapture = nil
        do {
            micCapture = try MicCapture(queue: queue, log: log, onLevel: { level in
                onLevel?(level)
            }, onConfigLost: { [weak self] in
                guard let self else { return }
                self.queue.async {
                    guard self.micEnabled else { return }
                    self.startMicCaptureLocked(onLevel: self.onMicLevel)
                }
            })
        } catch {
            log.error("Mic capture unavailable: \(String(describing: error), privacy: .public)")
            micEnabled = false
            onLevel?(0)
        }
    }

    func stop(generation: UInt64) {
        queue.async {
            guard self.generation == generation else { return }
            self.stopOnQueue()
        }
    }

    private func startPolling() {
        retryPlaybackAfter = .now()
        let timer = DispatchSource.makeTimerSource(queue: queue)
        timer.schedule(deadline: .now(), repeating: .milliseconds(5), leeway: .milliseconds(1))
        timer.setEventHandler { [weak self] in self?.pump() }
        self.timer = timer
        timer.resume()
    }

    private func stopPolling() {
        timer?.cancel()
        timer = nil
        playback?.stop(deactivateSession: micCapture == nil)
        playback = nil
        packetLength = 0
    }

    private func stopOnQueue() {
        generation = 0
        micEnabled = false
        micCapture?.stop(deactivateSession: false)
        micCapture = nil
        let cb = onMicLevel
        onMicLevel = nil
        cb?(0)
        stopPolling()
    }

    fileprivate static func configureSession(voiceMode: Bool) throws {
        let session = AVAudioSession.sharedInstance()
        if voiceMode {
            let wantOpts: AVAudioSession.CategoryOptions = [.defaultToSpeaker, .allowBluetooth, .allowBluetoothA2DP, .mixWithOthers]
            if session.category != .playAndRecord || session.mode != .voiceChat || session.categoryOptions != wantOpts {
                try session.setCategory(.playAndRecord, mode: .voiceChat, options: wantOpts)
                try? session.setPreferredSampleRate(48_000)
                try? session.setPreferredIOBufferDuration(0.020)
            }
        } else {
            let wantOpts: AVAudioSession.CategoryOptions = [.mixWithOthers]
            if session.category != .playback || session.mode != .default || session.categoryOptions != wantOpts {
                try session.setCategory(.playback, mode: .default, options: wantOpts)
            }
        }
        try session.setActive(true)
    }

    /// Parses the RFC 6716 §3.1/§3.2 Opus TOC byte (and code-3 frame count byte) into
    /// the total decoded sample count at 48 kHz, capped at 5,760 samples (120 ms).
    private static func parseOpusFramesPerPacket(_ packet: UnsafeBufferPointer<UInt8>) -> AVAudioFrameCount? {
        guard let toc = packet.first,
              packet.count <= maximumPacketBytes else {
            return nil
        }
        let config = Int(toc >> 3)
        let samplesPerFrame: Int
        switch config {
        case 0...11:
            let silkDurations = [480, 960, 1_920, 2_880]
            samplesPerFrame = silkDurations[config & 3]
        case 12...15:
            samplesPerFrame = 480 << (config & 1)
        default:
            samplesPerFrame = 120 << (config & 3)
        }
        let frameCount: Int
        switch toc & 0x03 {
        case 0:
            frameCount = 1
        case 1, 2:
            frameCount = 2
        default:
            guard packet.count >= 2 else { return nil }
            frameCount = Int(packet[1] & 0x3F)
        }
        let totalSamples = samplesPerFrame * frameCount
        guard frameCount > 0, totalSamples <= Int(maxFramesPerPacket) else {
            return nil
        }
        return AVAudioFrameCount(totalSamples)
    }

    private func pollPacket() -> Int {
        let currentGeneration = generation
        return packet.withUnsafeMutableBufferPointer {
            RustCoreBridge.pollCoreAudio(generation: currentGeneration, into: $0)
        }
    }

    private func pump() {
        guard !muted, generation != 0 else { return }
        guard RustCoreBridge.coreAudioGeneration() == generation else {
            stopOnQueue()
            return
        }

        autoreleasepool {
            if let playback, !playback.isRunning {
                playback.stop(deactivateSession: micCapture == nil)
                self.playback = nil
                packetLength = 0
            }

            for _ in 0..<6 {
                if let playback, !playback.hasSpace { return }
                if packetLength == 0 { packetLength = pollPacket() }
                guard packetLength > 0 else { return }
                let length = packetLength
                let framesPerPacket = packet.withUnsafeBufferPointer {
                    Self.parseOpusFramesPerPacket(UnsafeBufferPointer(start: $0.baseAddress, count: length))
                }
                guard let framesPerPacket else {
                    packetLength = 0
                    continue
                }
                if playback == nil {
                    guard DispatchTime.now() >= retryPlaybackAfter else {
                        packetLength = 0
                        continue
                    }
                    do {
                        playback = try Playback(initialFramesPerPacket: framesPerPacket, voiceMode: micEnabled, log: log)
                    } catch {
                        log.error("Stream audio playback unavailable: \(String(describing: error), privacy: .public)")
                        retryPlaybackAfter = .now() + .seconds(2)
                        packetLength = 0
                        return
                    }
                }
                guard let playback else { return }
                let consumed = packet.withUnsafeBufferPointer {
                    playback.enqueue(
                        UnsafeBufferPointer(start: $0.baseAddress, count: length),
                        framesPerPacket: framesPerPacket,
                        completionQueue: queue
                    )
                }
                if consumed { packetLength = 0 }
            }
        }
    }

    // The player callback only returns the buffer index to the audio queue.
    private final class Playback: @unchecked Sendable {
        private static let bufferCount = 12
        private static let targetPrebufferFrames: AVAudioFrameCount = 960

        private enum SetupError: Error {
            case opusConverterUnavailable
            case pcmBufferUnavailable
        }

        private let engine = AVAudioEngine()
        private let player = AVAudioPlayerNode()
        private let pcmFormat: AVAudioFormat
        private var converter: AVAudioConverter
        private var compressed: AVAudioCompressedBuffer
        private var currentFramesPerPacket: AVAudioFrameCount
        private var usesVariableFrames: Bool
        private let buffers: [AVAudioPCMBuffer]
        private var availableIndices: [Int]
        private let log: Logger
        private var loggedDecodeError = false

        var isRunning: Bool { engine.isRunning }
        var hasSpace: Bool { !availableIndices.isEmpty }

        private static func makeConverter(
            framesPerPacket: AVAudioFrameCount,
            pcmFormat: AVAudioFormat
        ) -> (converter: AVAudioConverter, compressed: AVAudioCompressedBuffer, usesVariableFrames: Bool)? {
            for candidate in [framesPerPacket, 0] {
                var description = AudioStreamBasicDescription()
                description.mSampleRate = 48_000
                description.mFormatID = kAudioFormatOpus
                description.mFramesPerPacket = candidate
                description.mChannelsPerFrame = 2
                if let opus = AVAudioFormat(streamDescription: &description),
                   let converter = AVAudioConverter(from: opus, to: pcmFormat) {
                    let compressed = AVAudioCompressedBuffer(
                        format: opus,
                        packetCapacity: 1,
                        maximumPacketSize: StreamAudioPlayer.maximumPacketBytes
                    )
                    return (converter, compressed, candidate == 0)
                }
            }
            return nil
        }

        init(initialFramesPerPacket: AVAudioFrameCount, voiceMode: Bool, log: Logger) throws {
            guard let pcm = AVAudioFormat(standardFormatWithSampleRate: 48_000, channels: 2),
                  let setup = Self.makeConverter(framesPerPacket: initialFramesPerPacket, pcmFormat: pcm) else {
                throw SetupError.opusConverterUnavailable
            }
            let buffers = (0..<Self.bufferCount).compactMap { _ in
                AVAudioPCMBuffer(pcmFormat: pcm, frameCapacity: StreamAudioPlayer.maxFramesPerPacket)
            }
            guard buffers.count == Self.bufferCount else { throw SetupError.pcmBufferUnavailable }
            self.pcmFormat = pcm
            self.converter = setup.converter
            self.compressed = setup.compressed
            self.currentFramesPerPacket = initialFramesPerPacket
            self.usesVariableFrames = setup.usesVariableFrames
            self.buffers = buffers
            self.log = log
            availableIndices = Array(buffers.indices)

            try StreamAudioPlayer.configureSession(voiceMode: voiceMode)
            engine.attach(player)
            engine.connect(player, to: engine.mainMixerNode, format: pcm)
            do {
                try engine.start()
            } catch {
                if !voiceMode { try? AVAudioSession.sharedInstance().setActive(false) }
                throw error
            }
        }

        private func reconfigureConverter(framesPerPacket: AVAudioFrameCount) -> Bool {
            guard framesPerPacket != currentFramesPerPacket else { return true }
            guard let setup = Self.makeConverter(framesPerPacket: framesPerPacket, pcmFormat: pcmFormat) else {
                if !loggedDecodeError {
                    loggedDecodeError = true
                    log.error("Stream audio converter reconfiguration failed for \(framesPerPacket, privacy: .public) frames/packet")
                }
                return false
            }
            converter = setup.converter
            compressed = setup.compressed
            currentFramesPerPacket = framesPerPacket
            usesVariableFrames = setup.usesVariableFrames
            return true
        }

        func stop(deactivateSession: Bool = true) {
            player.stop()
            engine.stop()
            if deactivateSession {
                try? AVAudioSession.sharedInstance().setActive(false)
            }
        }

        func enqueue(
            _ packet: UnsafeBufferPointer<UInt8>,
            framesPerPacket: AVAudioFrameCount,
            completionQueue: DispatchQueue
        ) -> Bool {
            guard let bytes = packet.baseAddress,
                  packet.count > 0,
                  packet.count <= StreamAudioPlayer.maximumPacketBytes else {
                return true
            }
            if framesPerPacket != currentFramesPerPacket {
                guard reconfigureConverter(framesPerPacket: framesPerPacket) else {
                    return true
                }
            }
            guard let descriptions = compressed.packetDescriptions else {
                return true
            }
            guard let index = availableIndices.popLast() else { return false }
            compressed.data.copyMemory(from: bytes, byteCount: packet.count)
            compressed.packetCount = 1
            compressed.byteLength = UInt32(packet.count)
            descriptions[0] = AudioStreamPacketDescription(
                mStartOffset: 0,
                mVariableFramesInPacket: usesVariableFrames ? framesPerPacket : 0,
                mDataByteSize: UInt32(packet.count)
            )
            let output = buffers[index]
            output.frameLength = 0
            var supplied = false
            var decodeError: NSError?
            let status = converter.convert(to: output, error: &decodeError) { _, inputStatus in
                if supplied {
                    inputStatus.pointee = .noDataNow
                    return nil
                }
                supplied = true
                inputStatus.pointee = .haveData
                return self.compressed
            }
            if status == .error || (output.frameLength == 0 && !supplied) {
                if !loggedDecodeError {
                    loggedDecodeError = true
                    let reason = decodeError?.localizedDescription ?? "Opus decoder produced no samples"
                    log.error("Stream audio conversion failed: \(reason, privacy: .public)")
                }
                converter.reset()
                availableIndices.append(index)
                return true
            }
            guard output.frameLength > 0 else {
                availableIndices.append(index)
                return supplied
            }
            player.scheduleBuffer(output, at: nil, options: [], completionCallbackType: .dataConsumed) { [weak self] _ in
                completionQueue.async { [weak self] in self?.availableIndices.append(index) }
            }
            let startBuffers = max(
                1,
                min(Self.bufferCount, Int((Self.targetPrebufferFrames + currentFramesPerPacket - 1) / currentFramesPerPacket))
            )
            if !player.isPlaying && Self.bufferCount - availableIndices.count >= startBuffers {
                player.play()
            }
            return supplied
        }
    }

    // Captures phone microphone with hardware voice-processing AEC, resamples to 24 kHz mono
    // Int16 PCM, and streams 20 ms (480-sample) packets over QUIC to the host virtual microphone.
    private final class MicCapture: @unchecked Sendable {
        private static let targetSampleRate: Double = 24_000
        private static let chunkSamples = 480 // 20 ms at 24 kHz

        private let engine = AVAudioEngine()
        private let targetFormat: AVAudioFormat
        private let converter: AVAudioConverter
        private let log: Logger
        private let onLevel: (Float) -> Void
        private let stateLock = NSLock()
        private var observers: [NSObjectProtocol] = []
        private var pending: [Int16] = []
        private var lastLevelAt = DispatchTime.now()
        private var stopped = false

        init(queue: DispatchQueue, log: Logger, onLevel: @escaping (Float) -> Void, onConfigLost: @escaping () -> Void) throws {
            self.log = log
            self.onLevel = onLevel
            try StreamAudioPlayer.configureSession(voiceMode: true)
            let input = engine.inputNode
            try? input.setVoiceProcessingEnabled(true)
            let hwFormat = input.outputFormat(forBus: 0)
            guard hwFormat.sampleRate > 0, hwFormat.channelCount > 0,
                  let target = AVAudioFormat(
                    commonFormat: .pcmFormatInt16,
                    sampleRate: Self.targetSampleRate,
                    channels: 1,
                    interleaved: true
                  ),
                  let conv = AVAudioConverter(from: hwFormat, to: target) else {
                throw NSError(domain: "FastDeskMic", code: -1, userInfo: [NSLocalizedDescriptionKey: "Unsupported microphone format"])
            }
            self.targetFormat = target
            self.converter = conv
            pending.reserveCapacity(Self.chunkSamples * 2)

            input.installTap(onBus: 0, bufferSize: 1024, format: hwFormat) { [weak self] buffer, _ in
                self?.handle(buffer)
            }
            engine.prepare()
            do {
                try engine.start()
            } catch {
                input.removeTap(onBus: 0)
                throw error
            }

            let center = NotificationCenter.default
            observers.append(center.addObserver(
                forName: .AVAudioEngineConfigurationChange,
                object: engine,
                queue: nil
            ) { [weak self] _ in
                guard let self, !self.isStopped else { return }
                queue.asyncAfter(deadline: .now() + .milliseconds(120)) { [weak self] in
                    guard let self, !self.isStopped else { return }
                    onConfigLost()
                }
            })
            observers.append(center.addObserver(
                forName: AVAudioSession.interruptionNotification,
                object: AVAudioSession.sharedInstance(),
                queue: nil
            ) { [weak self] note in
                guard let self, !self.isStopped,
                      let raw = note.userInfo?[AVAudioSessionInterruptionTypeKey] as? UInt,
                      let kind = AVAudioSession.InterruptionType(rawValue: raw),
                      kind == .ended else { return }
                queue.asyncAfter(deadline: .now() + .milliseconds(150)) { [weak self] in
                    guard let self, !self.isStopped else { return }
                    onConfigLost()
                }
            })
        }

        private var isStopped: Bool {
            stateLock.lock()
            defer { stateLock.unlock() }
            return stopped
        }

        private func handle(_ buffer: AVAudioPCMBuffer) {
            guard !isStopped, buffer.frameLength > 0 else { return }
            let ratio = Self.targetSampleRate / max(1.0, buffer.format.sampleRate)
            let cap = max(64, AVAudioFrameCount(ceil(Double(buffer.frameLength) * ratio)) + 16)
            guard let outBuf = AVAudioPCMBuffer(pcmFormat: targetFormat, frameCapacity: cap) else { return }
            var supplied = false
            var convErr: NSError?
            let status = converter.convert(to: outBuf, error: &convErr) { _, outStatus in
                if supplied {
                    outStatus.pointee = .noDataNow
                    return nil
                }
                supplied = true
                outStatus.pointee = .haveData
                return buffer
            }
            guard status != .error, outBuf.frameLength > 0, let data = outBuf.int16ChannelData?[0] else { return }
            let count = Int(outBuf.frameLength)
            var sumSq: Double = 0
            var chunksToSend: [[Int16]] = []
            var levelToEmit: Float?
            stateLock.lock()
            if !stopped {
                for i in 0..<count {
                    let s = data[i]
                    pending.append(s)
                    let f = Double(s) / 32768.0
                    sumSq += f * f
                }
                while pending.count >= Self.chunkSamples {
                    chunksToSend.append(Array(pending.prefix(Self.chunkSamples)))
                    pending.removeFirst(Self.chunkSamples)
                }
                let now = DispatchTime.now()
                if now >= lastLevelAt + .milliseconds(80) {
                    lastLevelAt = now
                    let rms = sqrt(sumSq / Double(max(1, count)))
                    levelToEmit = Float(min(1.0, max(0.0, rms * 5.0)))
                }
            }
            stateLock.unlock()
            for chunk in chunksToSend {
                chunk.withUnsafeBufferPointer { ptr in
                    if let base = ptr.baseAddress {
                        RustCoreBridge.coreSendMicPcm(base, count: chunk.count, sampleRate: UInt32(Self.targetSampleRate))
                    }
                }
            }
            if let levelToEmit {
                onLevel(levelToEmit)
            }
        }

        func stop(deactivateSession: Bool) {
            stateLock.lock()
            if stopped {
                stateLock.unlock()
                return
            }
            stopped = true
            let obsList = observers
            observers.removeAll()
            stateLock.unlock()
            let center = NotificationCenter.default
            for obs in obsList { center.removeObserver(obs) }
            engine.inputNode.removeTap(onBus: 0)
            engine.stop()
            stateLock.lock()
            pending.removeAll(keepingCapacity: false)
            stateLock.unlock()
            if deactivateSession {
                try? AVAudioSession.sharedInstance().setActive(false)
            }
        }
    }
}
