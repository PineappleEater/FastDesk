import AVFoundation
import CoreMedia
import CoreVideo
import SwiftUI
import UIKit

/// Hardware-accelerated HEVC 10-bit 4:4:4 / H.264 stream surface backed by `AVSampleBufferDisplayLayer`,
/// paired with raw multi-touch recognition routed through `RustCoreBridge` `TouchTranslatorWrapper`.
final class HardwareSampleVideoDecoder {
    private(set) var formatDescription: CMVideoFormatDescription?
    private var lastConfigSignature: Int = 0

    /// Parses Annex-B HEVC (VPS/SPS/PPS) or H.264 (SPS/PPS) parameter sets and builds a
    /// `CMVideoFormatDescription` compatible with VideoToolbox hardware decoding.
    func updateFormatDescription(parameterSets: [Data], isHEVC: Bool) -> Bool {
        let nonEmpty = parameterSets.filter { !$0.isEmpty }
        guard !nonEmpty.isEmpty else { return false }
        var hasher = Hasher()
        hasher.combine(isHEVC)
        for p in nonEmpty { hasher.combine(p) }
        let sig = hasher.finalize()
        if sig == lastConfigSignature, formatDescription != nil {
            return true
        }

        var desc: CMVideoFormatDescription?
        let status: OSStatus
        if isHEVC {
            status = nonEmpty.withUnsafeBytesOfElements { ptrs, sizes in
                CMVideoFormatDescriptionCreateFromHEVCParameterSets(
                    allocator: kCFAllocatorDefault,
                    parameterSetCount: nonEmpty.count,
                    parameterSetPointers: ptrs,
                    parameterSetSizes: sizes,
                    nalUnitHeaderLength: 4,
                    extensions: nil,
                    formatDescriptionOut: &desc
                )
            } ?? kCMFormatDescriptionError_InvalidParameter
        } else {
            status = nonEmpty.withUnsafeBytesOfElements { ptrs, sizes in
                CMVideoFormatDescriptionCreateFromH264ParameterSets(
                    allocator: kCFAllocatorDefault,
                    parameterSetCount: nonEmpty.count,
                    parameterSetPointers: ptrs,
                    parameterSetSizes: sizes,
                    nalUnitHeaderLength: 4,
                    formatDescriptionOut: &desc
                )
            } ?? kCMFormatDescriptionError_InvalidParameter
        }

        if status == noErr, let desc {
            self.formatDescription = desc
            self.lastConfigSignature = sig
            return true
        }
        return false
    }

    /// Wraps an AVCC/HVCC length-prefixed access unit into a zero-delay `CMSampleBuffer`
    /// and enqueues it onto `AVSampleBufferDisplayLayer`.
    func enqueueAccessUnit(_ avccPayload: Data, to displayLayer: AVSampleBufferDisplayLayer) {
        guard let fmt = formatDescription, !avccPayload.isEmpty else { return }

        var blockBuffer: CMBlockBuffer?
        let status = avccPayload.withUnsafeBytes { rawBuf -> OSStatus in
            guard let base = rawBuf.baseAddress else { return kCMBlockBufferBadLengthParameterErr }
            var bb: CMBlockBuffer?
            let st1 = CMBlockBufferCreateWithMemoryBlock(
                allocator: kCFAllocatorDefault,
                memoryBlock: nil,
                blockLength: avccPayload.count,
                blockAllocator: kCFAllocatorDefault,
                customBlockSource: nil,
                offsetToData: 0,
                dataLength: avccPayload.count,
                flags: 0,
                blockBufferOut: &bb
            )
            guard st1 == kCMBlockBufferNoErr, let bb else { return st1 }
            let st2 = CMBlockBufferReplaceDataBytes(
                with: base,
                blockBuffer: bb,
                offsetIntoDestination: 0,
                dataLength: avccPayload.count
            )
            blockBuffer = bb
            return st2
        }
        guard status == kCMBlockBufferNoErr, let blockBuffer else { return }

        var sampleBuffer: CMSampleBuffer?
        var sampleSize = avccPayload.count
        var timing = CMSampleTimingInfo(
            duration: CMTime.invalid,
            presentationTimeStamp: CMClockGetTime(CMClockGetHostTimeClock()),
            decodeTimeStamp: CMTime.invalid
        )
        let sbStatus = CMSampleBufferCreateReady(
            allocator: kCFAllocatorDefault,
            dataBuffer: blockBuffer,
            formatDescription: fmt,
            sampleCount: 1,
            sampleTimingEntryCount: 1,
            sampleTimingArray: &timing,
            sampleSizeEntryCount: 1,
            sampleSizeArray: &sampleSize,
            sampleBufferOut: &sampleBuffer
        )
        guard sbStatus == noErr, let sampleBuffer else { return }

        if let attachments = CMSampleBufferGetSampleAttachmentsArray(sampleBuffer, createIfNecessary: true) {
            let dict = unsafeBitCast(CFArrayGetValueAtIndex(attachments, 0), to: CFMutableDictionary.self)
            CFDictionarySetValue(
                dict,
                Unmanaged.passUnretained(kCMSampleAttachmentKey_DisplayImmediately).toOpaque(),
                Unmanaged.passUnretained(kCFBooleanTrue).toOpaque()
            )
        }

        DispatchQueue.main.async {
            if displayLayer.status == .failed || displayLayer.requiresFlushToResumeDecoding {
                displayLayer.flush()
                RustCoreBridge.requestIdrFrame()
            }
            if displayLayer.isReadyForMoreMediaData {
                displayLayer.enqueue(sampleBuffer)
            }
        }
    }

    /// Parses a binary parameter-set packet emitted by Rust (`[u32 BE count][u32 BE len][nal]...`)
    /// or enqueues an HVCC/AVCC access unit directly onto `AVSampleBufferDisplayLayer`.
    func handleRustFrame(
        dataPtr: UnsafePointer<UInt8>,
        length: Int,
        flags: UInt8,
        displayLayer: AVSampleBufferDisplayLayer
    ) {
        guard length > 0 else { return }
        let isConfig = (flags & UInt8(FD_FRAME_FLAG_CONFIG)) != 0
        let isHEVC = (flags & UInt8(FD_FRAME_FLAG_HEVC)) != 0
        let payload = Data(bytes: dataPtr, count: length)

        if isConfig {
            guard payload.count >= 4 else { return }
            var offset = 0
            let count = Int(Self.readUInt32BE(payload, at: offset))
            offset += 4
            var paramSets: [Data] = []
            paramSets.reserveCapacity(count)
            for _ in 0..<count {
                guard offset + 4 <= payload.count else { break }
                let psLen = Int(Self.readUInt32BE(payload, at: offset))
                offset += 4
                guard psLen > 0, offset + psLen <= payload.count else { break }
                paramSets.append(payload.subdata(in: offset..<(offset + psLen)))
                offset += psLen
            }
            if !paramSets.isEmpty {
                _ = updateFormatDescription(parameterSets: paramSets, isHEVC: isHEVC)
            }
        } else {
            enqueueAccessUnit(payload, to: displayLayer)
        }
    }

    private static func readUInt32BE(_ data: Data, at offset: Int) -> UInt32 {
        let b0 = UInt32(data[offset]) << 24
        let b1 = UInt32(data[offset + 1]) << 16
        let b2 = UInt32(data[offset + 2]) << 8
        let b3 = UInt32(data[offset + 3])
        return b0 | b1 | b2 | b3
    }
}

private let rustVideoFrameTrampoline: FdVideoFrameCallback = { userData, dataPtr, dataLen, _, flags, _, _ in
    guard let userData, let dataPtr, dataLen > 0 else { return }
    let view = Unmanaged<VideoCanvasUIView>.fromOpaque(userData).takeUnretainedValue()
    view.receiveRustVideoFrame(dataPtr: dataPtr, length: dataLen, flags: flags)
}

private extension Array where Element == Data {
    func withUnsafeBytesOfElements<R>(
        _ body: (UnsafePointer<UnsafePointer<UInt8>>, UnsafePointer<Int>) -> R
    ) -> R? {
        guard !isEmpty else { return nil }
        var ptrs: [UnsafePointer<UInt8>] = []
        var sizes: [Int] = []
        ptrs.reserveCapacity(count)
        sizes.reserveCapacity(count)

        func recurse(_ index: Int, _ body: (UnsafePointer<UnsafePointer<UInt8>>, UnsafePointer<Int>) -> R) -> R? {
            if index == count {
                return ptrs.withUnsafeBufferPointer { pBuf -> R? in
                    sizes.withUnsafeBufferPointer { sBuf -> R? in
                        guard let pBase = pBuf.baseAddress, let sBase = sBuf.baseAddress else {
                            return nil
                        }
                        return body(pBase, sBase)
                    }
                }
            }
            return self[index].withUnsafeBytes { raw -> R? in
                guard let ptr = raw.bindMemory(to: UInt8.self).baseAddress else {
                    return nil
                }
                ptrs.append(ptr)
                sizes.append(self[index].count)
                return recurse(index + 1, body)
            }
        }
        return recurse(0, body)
    }
}

final class VideoCanvasUIView: UIView {
    let displayLayer = AVSampleBufferDisplayLayer()
    let decoder = HardwareSampleVideoDecoder()

    var touchMode: TouchControlMode = .directTouch {
        didSet {
            if oldValue != touchMode {
                let releaseEvs = translator.setMode(touchMode)
                if !releaseEvs.isEmpty {
                    dispatchEvents(releaseEvs)
                }
            }
        }
    }
    var streamSize: CGSize = CGSize(width: 2560, height: 1600) {
        didSet {
            if oldValue != streamSize {
                updateViewportIfNeeded()
            }
        }
    }
    var onInputEvents: (([DecodedInputEvent]) -> Void)?
    var onZoomChanged: ((CGFloat) -> Void)?

    private var translator: TouchTranslatorWrapper
    private var touchIds: [ObjectIdentifier: UInt32] = [:]
    private var nextTouchId: UInt32 = 1
    private var longPressTimer: Timer?
    private var currentZoom: CGFloat = 1.0
    private var currentPan: CGPoint = .zero
    private var lastViewportViewSize: CGSize = .zero
    private var lastViewportStreamSize: CGSize = .zero

    override init(frame: CGRect) {
        self.translator = TouchTranslatorWrapper(
            mode: .directTouch,
            viewSize: CGSize(width: max(frame.width, 1), height: max(frame.height, 1)),
            streamSize: CGSize(width: 2560, height: 1600)
        )
        super.init(frame: frame)
        backgroundColor = .black
        isMultipleTouchEnabled = true
        clipsToBounds = true

        displayLayer.videoGravity = .resizeAspect
        displayLayer.backgroundColor = UIColor.black.cgColor
        layer.addSublayer(displayLayer)

        let rawSelf = Unmanaged.passUnretained(self).toOpaque()
        RustCoreBridge.setVideoFrameCallback(rustVideoFrameTrampoline, userData: rawSelf)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) {
        fatalError("init(coder:) has not been implemented")
    }

    deinit {
        RustCoreBridge.setVideoFrameCallback(nil, userData: nil)
        stopLongPressTimer()
    }

    func receiveRustVideoFrame(dataPtr: UnsafePointer<UInt8>, length: Int, flags: UInt8) {
        decoder.handleRustFrame(
            dataPtr: dataPtr,
            length: length,
            flags: flags,
            displayLayer: displayLayer
        )
    }

    private func updateViewportIfNeeded() {
        guard bounds.size != lastViewportViewSize || streamSize != lastViewportStreamSize else { return }
        lastViewportViewSize = bounds.size
        lastViewportStreamSize = streamSize
        translator.setViewport(viewSize: bounds.size, streamSize: streamSize)
    }

    private func startLongPressTimerIfNeeded() {
        guard longPressTimer == nil else { return }
        longPressTimer = Timer.scheduledTimer(withTimeInterval: 0.08, repeats: true) { [weak self] _ in
            guard let self else { return }
            if self.touchIds.isEmpty {
                self.stopLongPressTimer()
                return
            }
            let nowMs = UInt64(Date().timeIntervalSince1970 * 1000)
            let evs = self.translator.tickLongPress(nowMs: nowMs)
            if !evs.isEmpty {
                self.dispatchEvents(evs)
            }
        }
    }

    private func stopLongPressTimer() {
        longPressTimer?.invalidate()
        longPressTimer = nil
    }

    override func layoutSubviews() {
        super.layoutSubviews()
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        displayLayer.bounds = bounds
        displayLayer.position = CGPoint(x: bounds.midX, y: bounds.midY)
        applyViewportTransform()
        CATransaction.commit()
        updateViewportIfNeeded()
    }

    func setDragLock(_ enabled: Bool) {
        let evs = translator.setDragLock(enabled)
        dispatchEvents(evs)
    }

    func resetZoom() {
        if let ev = translator.resetZoom() {
            dispatchEvents([ev])
        }
    }

    private func applyViewportTransform() {
        let t = CGAffineTransform(translationX: currentPan.x, y: currentPan.y)
            .scaledBy(x: currentZoom, y: currentZoom)
        displayLayer.setAffineTransform(t)
    }

    private func id(for touch: UITouch) -> UInt32 {
        let key = ObjectIdentifier(touch)
        if let existing = touchIds[key] {
            return existing
        }
        let assigned = nextTouchId
        nextTouchId &+= 1
        if nextTouchId == 0 { nextTouchId = 1 }
        touchIds[key] = assigned
        return assigned
    }

    private func handleTouches(_ touches: Set<UITouch>, phase: UInt8) {
        let nowMs = UInt64(Date().timeIntervalSince1970 * 1000)
        var pts: [FdTouchPoint] = []
        pts.reserveCapacity(touches.count)
        for t in touches {
            let loc = t.location(in: self)
            let tid = id(for: t)
            pts.append(FdTouchPoint(id: tid, x: Float(loc.x), y: Float(loc.y), phase: phase))
            if phase == UInt8(FD_TOUCH_PHASE_ENDED) || phase == UInt8(FD_TOUCH_PHASE_CANCELLED) {
                touchIds.removeValue(forKey: ObjectIdentifier(t))
            }
        }
        let events = translator.process(points: pts, nowMs: nowMs)
        if touchIds.isEmpty {
            stopLongPressTimer()
        } else {
            startLongPressTimerIfNeeded()
        }
        dispatchEvents(events)
    }

    private func dispatchEvents(_ events: [DecodedInputEvent]) {
        guard !events.isEmpty else { return }
        var forwarded: [DecodedInputEvent] = []
        for ev in events {
            if case .viewportChanged(let zoom, let panX, let panY) = ev {
                currentZoom = CGFloat(zoom)
                currentPan = CGPoint(x: CGFloat(panX), y: CGFloat(panY))
                CATransaction.begin()
                CATransaction.setDisableActions(true)
                applyViewportTransform()
                CATransaction.commit()
                onZoomChanged?(currentZoom)
            } else {
                forwarded.append(ev)
            }
        }
        if !forwarded.isEmpty {
            onInputEvents?(forwarded)
        }
    }

    override func touchesBegan(_ touches: Set<UITouch>, with event: UIEvent?) {
        handleTouches(touches, phase: UInt8(FD_TOUCH_PHASE_BEGAN))
    }

    override func touchesMoved(_ touches: Set<UITouch>, with event: UIEvent?) {
        handleTouches(touches, phase: UInt8(FD_TOUCH_PHASE_MOVED))
    }

    override func touchesEnded(_ touches: Set<UITouch>, with event: UIEvent?) {
        handleTouches(touches, phase: UInt8(FD_TOUCH_PHASE_ENDED))
    }

    override func touchesCancelled(_ touches: Set<UITouch>, with event: UIEvent?) {
        handleTouches(touches, phase: UInt8(FD_TOUCH_PHASE_CANCELLED))
    }
}

struct MetalVideoCanvas: UIViewRepresentable {
    var touchMode: TouchControlMode
    var streamSize: CGSize
    var dragLock: Bool
    var resetZoomToken: Int
    var onInputEvents: ([DecodedInputEvent]) -> Void
    var onZoomChanged: (CGFloat) -> Void

    final class Coordinator {
        var lastResetToken: Int = 0
        var lastDragLock: Bool = false
    }

    func makeCoordinator() -> Coordinator {
        Coordinator()
    }

    func makeUIView(context: Context) -> VideoCanvasUIView {
        let v = VideoCanvasUIView(frame: .zero)
        v.touchMode = touchMode
        v.streamSize = streamSize
        v.onInputEvents = onInputEvents
        v.onZoomChanged = onZoomChanged
        return v
    }

    func updateUIView(_ uiView: VideoCanvasUIView, context: Context) {
        uiView.touchMode = touchMode
        uiView.streamSize = streamSize
        uiView.onInputEvents = onInputEvents
        uiView.onZoomChanged = onZoomChanged
        if context.coordinator.lastDragLock != dragLock {
            context.coordinator.lastDragLock = dragLock
            uiView.setDragLock(dragLock)
        }
        if context.coordinator.lastResetToken != resetZoomToken {
            context.coordinator.lastResetToken = resetZoomToken
            uiView.resetZoom()
        }
    }
}
