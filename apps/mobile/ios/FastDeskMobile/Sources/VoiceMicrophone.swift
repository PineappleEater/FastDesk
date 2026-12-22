import AVFoundation

// Engine start/stop run on StreamAudioPlayer's queue. Only the tap touches
// the converter. No capture buffer is retained or written to disk.
final class VoiceMicrophone: @unchecked Sendable {
    private let engine = AVAudioEngine()
    private let pcm: AsyncStream<Data>.Continuation?
    private let sink: (@Sendable (AVAudioPCMBuffer) -> Void)?
    private let notify: @Sendable (Bool) -> Void
    private var tapInstalled = false
    private var active = false
    private var observers: [NSObjectProtocol] = []

    init(pcm: AsyncStream<Data>.Continuation? = nil, sink: (@Sendable (AVAudioPCMBuffer) -> Void)? = nil,
         notify: @escaping @Sendable (Bool) -> Void) {
        self.pcm = pcm
        self.sink = sink
        self.notify = notify
    }

    static func permitted() async -> Bool {
        await withCheckedContinuation { continuation in
            #if os(iOS)
            AVAudioSession.sharedInstance().requestRecordPermission { continuation.resume(returning: $0) }
            #else
            AVCaptureDevice.requestAccess(for: .audio) { continuation.resume(returning: $0) }
            #endif
        }
    }

    func start() {
        do {
            #if os(iOS)
            let session = AVAudioSession.sharedInstance()
            #if compiler(>=6.2)
            let headset = AVAudioSession.CategoryOptions.allowBluetoothHFP
            #else
            let headset = AVAudioSession.CategoryOptions.allowBluetooth
            #endif
            // The default mode evens out the volume, so speech from arm's length stays clear.
            try session.setCategory(.record, mode: .default, options: headset)
            try session.setActive(true)
            active = true
            #endif
            let input = engine.inputNode
            let format = input.outputFormat(forBus: 0)
            guard format.sampleRate > 0, format.channelCount > 0 else { notify(false); return }

            let converter: AVAudioConverter?
            if pcm != nil {
                guard let target = AVAudioFormat(commonFormat: .pcmFormatInt16, sampleRate: 24_000,
                                                 channels: 1, interleaved: false),
                      let bridge = AVAudioConverter(from: format, to: target) else { notify(false); return }
                converter = bridge
            } else {
                converter = nil
            }
            input.installTap(onBus: 0, bufferSize: 1024, format: nil) { [weak self] buffer, _ in
                self?.receive(buffer, converter: converter)
            }
            tapInstalled = true
            #if os(iOS)
            let center = NotificationCenter.default
            for name in [AVAudioSession.interruptionNotification, AVAudioSession.mediaServicesWereResetNotification] {
                observers.append(center.addObserver(forName: name, object: nil, queue: nil) { [weak self] _ in
                    self?.notify(false)
                })
            }
            observers.append(center.addObserver(forName: AVAudioSession.routeChangeNotification,
                                                object: nil, queue: nil) { [weak self] note in
                guard let raw = note.userInfo?[AVAudioSessionRouteChangeReasonKey] as? UInt,
                      let reason = AVAudioSession.RouteChangeReason(rawValue: raw),
                      reason == .oldDeviceUnavailable || reason == .newDeviceAvailable else { return }
                self?.notify(false)
            })
            #else
            observers.append(NotificationCenter.default.addObserver(
                forName: .AVAudioEngineConfigurationChange, object: engine, queue: nil
            ) { [weak self] _ in self?.notify(false) })
            #endif
            engine.prepare()
            try engine.start()
            notify(true)
        } catch {
            notify(false)
        }
    }

    private func receive(_ buffer: AVAudioPCMBuffer, converter: AVAudioConverter?) {
        guard let converter, let pcm else {
            sink?(buffer)
            return
        }
        let capacity = ceil(Double(buffer.frameLength) * 24_000 / buffer.format.sampleRate) + 128
        guard capacity <= 48_000,
              let output = AVAudioPCMBuffer(pcmFormat: converter.outputFormat,
                                             frameCapacity: AVAudioFrameCount(capacity)) else { notify(false); return }
        var offered = false
        var error: NSError?
        let result = converter.convert(to: output, error: &error) { _, status in
            if offered { status.pointee = .noDataNow; return nil }
            offered = true
            status.pointee = .haveData
            return buffer
        }
        guard result != .error, let samples = output.int16ChannelData?[0] else { notify(false); return }
        if output.frameLength > 0 {
            // Abort on network backpressure instead of recognizing old commands late.
            if case .dropped = pcm.yield(Data(bytes: samples, count: Int(output.frameLength) * 2)) {
                notify(false)
            }
        }
    }

    func stop() {
        for observer in observers { NotificationCenter.default.removeObserver(observer) }
        observers.removeAll()
        if tapInstalled { engine.inputNode.removeTap(onBus: 0) }
        engine.stop()
        pcm?.finish()
        #if os(iOS)
        if active { try? AVAudioSession.sharedInstance().setActive(false, options: [.notifyOthersOnDeactivation]) }
        #endif
    }
}
