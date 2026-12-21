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
    private var microphone: VoiceMicrophone?
    private var timer: DispatchSourceTimer?
    private var playback: Playback?
    private var retryPlaybackAfter = DispatchTime.now()
    private var packet = [UInt8](repeating: 0, count: StreamAudioPlayer.maximumPacketBytes)
    private var packetLength = 0

    private init() {}

    func start(generation: UInt64, muted: Bool) {
        queue.async {
            guard generation != 0, RustCoreBridge.coreAudioGeneration() == generation else { return }
            self.stopOnQueue()
            self.generation = generation
            self.muted = muted
            if !muted { self.startPolling() }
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

    func stop(generation: UInt64) {
        queue.async {
            guard self.generation == generation else { return }
            self.stopOnQueue()
        }
    }

    // AVAudioSession is process-wide. Give voice exclusive use and restore
    // playback only for the stream that is still active when recording ends.
    func record(_ capture: VoiceMicrophone) {
        queue.async {
            self.stopPolling()
            self.microphone?.stop()
            self.microphone = capture
            capture.start()
        }
    }

    func release(_ capture: VoiceMicrophone) {
        queue.async {
            guard self.microphone === capture else { return }
            capture.stop()
            self.microphone = nil
            guard self.generation != 0, !self.muted,
                  RustCoreBridge.coreAudioGeneration() == self.generation else { return }
            for _ in 0..<16 {
                if self.pollPacket() == 0 { break }
            }
            self.startPolling()
        }
    }

    private func startPolling() {
        guard microphone == nil else { return }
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
        playback?.stop()
        playback = nil
        packetLength = 0
    }

    private func stopOnQueue() {
        generation = 0
        stopPolling()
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
        guard microphone == nil, !muted, generation != 0 else { return }
        guard RustCoreBridge.coreAudioGeneration() == generation else {
            stopOnQueue()
            return
        }

        autoreleasepool {
            if let playback, !playback.isRunning {
                playback.stop()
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
                        playback = try Playback(initialFramesPerPacket: framesPerPacket, log: log)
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

        init(initialFramesPerPacket: AVAudioFrameCount, log: Logger) throws {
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

            let session = AVAudioSession.sharedInstance()
            try session.setCategory(.playback, mode: .default, options: [.mixWithOthers])
            try session.setActive(true)
            engine.attach(player)
            engine.connect(player, to: engine.mainMixerNode, format: pcm)
            do {
                try engine.start()
            } catch {
                try? session.setActive(false)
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

        func stop() {
            player.stop()
            engine.stop()
            try? AVAudioSession.sharedInstance().setActive(false)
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
}
