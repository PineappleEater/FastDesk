import AVFoundation
import AudioToolbox
import Foundation
import OSLog

// The Rust stream engine and AVAudioSession are process-wide. Generation checks
// keep an earlier view's stop or mute command from affecting its successor.
final class StreamAudioPlayer: @unchecked Sendable {
    static let shared = StreamAudioPlayer()

    private static let maximumPacketBytes = 1_275
    private let queue = DispatchQueue(label: "com.fastdesk.mobile.core-audio", qos: .userInitiated)
    private let log = Logger(subsystem: "com.fastdesk.mobile", category: "CoreAudio")

    // All mutable state, including playback buffers, belongs to the serial queue.
    private var generation: UInt64 = 0
    private var muted = false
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
        playback?.stop()
        playback = nil
        packetLength = 0
    }

    private func stopOnQueue() {
        generation = 0
        stopPolling()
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
                playback.stop()
                self.playback = nil
                packetLength = 0
            }

            for _ in 0..<6 {
                if let playback, !playback.hasSpace { return }
                if packetLength == 0 { packetLength = pollPacket() }
                guard packetLength > 0 else { return }
                if playback == nil {
                    guard DispatchTime.now() >= retryPlaybackAfter else {
                        packetLength = 0
                        continue
                    }
                    do {
                        playback = try Playback(log: log)
                    } catch {
                        log.error("Stream audio playback unavailable: \(String(describing: error), privacy: .public)")
                        retryPlaybackAfter = .now() + .seconds(2)
                        packetLength = 0
                        return
                    }
                }
                guard let playback else { return }
                let length = packetLength
                let consumed = packet.withUnsafeBufferPointer {
                    playback.enqueue(UnsafeBufferPointer(start: $0.baseAddress, count: length), completionQueue: queue)
                }
                if consumed { packetLength = 0 }
            }
        }
    }

    // The player callback only returns the buffer index to the audio queue.
    private final class Playback: @unchecked Sendable {
        // FastDesk Core and the supported stereo Apollo configuration use 5 ms packets.
        private static let framesPerPacket: AVAudioFrameCount = 240
        private static let bufferCount = 12
        private static let startBufferCount = 4

        private enum SetupError: Error {
            case opusConverterUnavailable
            case pcmBufferUnavailable
        }

        private let engine = AVAudioEngine()
        private let player = AVAudioPlayerNode()
        private let converter: AVAudioConverter
        private let compressed: AVAudioCompressedBuffer
        private let buffers: [AVAudioPCMBuffer]
        private var availableIndices: [Int]
        private let log: Logger
        private var loggedDecodeError = false

        var isRunning: Bool { engine.isRunning }
        var hasSpace: Bool { !availableIndices.isEmpty }

        init(log: Logger) throws {
            var description = AudioStreamBasicDescription()
            description.mSampleRate = 48_000
            description.mFormatID = kAudioFormatOpus
            description.mFramesPerPacket = Self.framesPerPacket
            description.mChannelsPerFrame = 2
            guard let opus = AVAudioFormat(streamDescription: &description),
                  let pcm = AVAudioFormat(standardFormatWithSampleRate: 48_000, channels: 2),
                  let converter = AVAudioConverter(from: opus, to: pcm) else {
                throw SetupError.opusConverterUnavailable
            }
            let buffers = (0..<Self.bufferCount).compactMap { _ in
                AVAudioPCMBuffer(pcmFormat: pcm, frameCapacity: Self.framesPerPacket)
            }
            guard buffers.count == Self.bufferCount else { throw SetupError.pcmBufferUnavailable }
            self.converter = converter
            self.buffers = buffers
            self.log = log
            availableIndices = Array(buffers.indices)
            compressed = AVAudioCompressedBuffer(
                format: opus, packetCapacity: 1, maximumPacketSize: StreamAudioPlayer.maximumPacketBytes
            )

            let session = AVAudioSession.sharedInstance()
            try session.setCategory(.ambient, mode: .default)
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

        func stop() {
            player.stop()
            engine.stop()
            try? AVAudioSession.sharedInstance().setActive(false)
        }

        func enqueue(_ packet: UnsafeBufferPointer<UInt8>, completionQueue: DispatchQueue) -> Bool {
            guard let bytes = packet.baseAddress, let descriptions = compressed.packetDescriptions else {
                return true
            }
            guard let index = availableIndices.popLast() else { return false }
            compressed.data.copyMemory(from: bytes, byteCount: packet.count)
            compressed.packetCount = 1
            compressed.byteLength = UInt32(packet.count)
            descriptions[0] = AudioStreamPacketDescription(
                mStartOffset: 0, mVariableFramesInPacket: 0, mDataByteSize: UInt32(packet.count)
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
            if !player.isPlaying && Self.bufferCount - availableIndices.count >= Self.startBufferCount {
                player.play()
            }
            return supplied
        }
    }
}
