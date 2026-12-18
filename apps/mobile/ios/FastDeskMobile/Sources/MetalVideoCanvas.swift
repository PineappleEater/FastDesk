import AVFoundation
import CoreMedia
import CoreVideo
import SwiftUI
import UIKit

/// Hardware-accelerated HEVC 10-bit 4:4:4 / H.264 stream surface backed by `AVSampleBufferDisplayLayer`,
/// paired with raw multi-touch recognition routed through `RustCoreBridge` `TouchTranslatorWrapper`.
final class HardwareSampleVideoDecoder {
    private let stateLock = NSLock()
    private var _formatDescription: CMVideoFormatDescription?
    private var lastConfigSignature: Int = 0
    private var resetGeneration: UInt64 = 0
    weak var magnifierLayer: AVSampleBufferDisplayLayer?

    var formatDescription: CMVideoFormatDescription? {
        stateLock.lock()
        defer { stateLock.unlock() }
        return _formatDescription
    }

    func reset() {
        stateLock.lock()
        _formatDescription = nil
        lastConfigSignature = 0
        resetGeneration &+= 1
        stateLock.unlock()
    }

    private func isResetGenerationCurrent(_ expected: UInt64) -> Bool {
        stateLock.lock()
        defer { stateLock.unlock() }
        return resetGeneration == expected
    }

    /// Parses Annex-B HEVC (VPS/SPS/PPS) or H.264 (SPS/PPS) parameter sets and builds a
    /// `CMVideoFormatDescription` compatible with VideoToolbox hardware decoding.
    func updateFormatDescription(parameterSets: [Data], isHEVC: Bool) -> Bool {
        let nonEmpty = parameterSets.filter { !$0.isEmpty }
        guard !nonEmpty.isEmpty else { return false }
        var hasher = Hasher()
        hasher.combine(isHEVC)
        for p in nonEmpty { hasher.combine(p) }
        let sig = hasher.finalize()
        stateLock.lock()
        let unchanged = (sig == lastConfigSignature && _formatDescription != nil)
        let expectedGen = resetGeneration
        stateLock.unlock()
        if unchanged {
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
            stateLock.lock()
            let stillCurrent = (resetGeneration == expectedGen)
            if stillCurrent {
                self._formatDescription = desc
                self.lastConfigSignature = sig
            }
            stateLock.unlock()
            return stillCurrent
        }
        return false
    }

    /// Wraps an AVCC/HVCC length-prefixed access unit into a zero-delay `CMSampleBuffer`
    /// and enqueues it onto `AVSampleBufferDisplayLayer`.
    func enqueueAccessUnit(_ avccPayload: Data, to displayLayer: AVSampleBufferDisplayLayer) {
        stateLock.lock()
        let fmt = _formatDescription
        let expectedGen = resetGeneration
        stateLock.unlock()
        guard let fmt, !avccPayload.isEmpty else { return }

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

        DispatchQueue.main.async { [weak self, weak displayLayer] in
            guard let self, let displayLayer, self.isResetGenerationCurrent(expectedGen) else {
                return
            }
            if displayLayer.status == .failed || displayLayer.requiresFlushToResumeDecoding {
                displayLayer.flush()
                RustCoreBridge.requestIdrFrame()
            }
            if displayLayer.isReadyForMoreMediaData {
                displayLayer.enqueue(sampleBuffer)
            }
            if let magnifierLayer = self.magnifierLayer {
                if magnifierLayer.status == .failed || magnifierLayer.requiresFlushToResumeDecoding {
                    magnifierLayer.flush()
                }
                if magnifierLayer.isReadyForMoreMediaData {
                    magnifierLayer.enqueue(sampleBuffer)
                }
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
                releaseInput()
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
    var onThreeFingerTap: (() -> Void)?
    var dismissOverlayMenuIfOpen: (() -> Bool)?
    var claimDirectTouch: (() -> Bool)?
    var onDesktopTap: ((CGPoint, Bool, Bool) -> Void)?
    var onGeometryChanged: ((MobileCanvasGeometry) -> Void)?
    var onInputCancelled: (() -> Void)?

    private var camera: MobileCamera?
    private var useSpring = false
    private var geometry = MobileCanvasGeometry()
    private var magnifier: UIView?
    private var magnifierLayer: AVSampleBufferDisplayLayer?
    private var magnifierPoint: CGPoint?
    private var tapStart: (touch: UITouch, point: CGPoint, claimed: Bool, moved: Bool)?
    private var lastDirectTap: (CGPoint, TimeInterval)?
    private var claimedTouches = Set<UITouch>()

    private struct WeakTouch {
        weak var value: UITouch?
    }

    private var translator: TouchTranslatorWrapper
    private var touchIds: [ObjectIdentifier: UInt32] = [:]
    private var activeTouchRefs: [ObjectIdentifier: WeakTouch] = [:]
    private var dismissSwallowedTouches: [ObjectIdentifier: WeakTouch] = [:]
    private var ignoredTouches: [ObjectIdentifier: WeakTouch] = [:]
    private var suppressThreeFingerTap = false
    private var swallowingIndirectScroll = false
    private weak var indirectScrollRecognizer: UIPanGestureRecognizer?
    private var nextTouchId: UInt32 = 1
    private var longPressTimer: Timer?
    private var currentZoom: CGFloat = 1.0
    private var currentPan: CGPoint = .zero
    private var lastViewportViewSize: CGSize = .zero
    private var lastViewportStreamSize: CGSize = .zero

    private let rightClickHaptic = UIImpactFeedbackGenerator(style: .light)
    private var indirectButtonMap: [ObjectIdentifier: UInt8] = [:]
    private var indirectScrollAccumV: CGFloat = 0
    private var indirectScrollAccumH: CGFloat = 0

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

        setupPeripheralAndGestureRecognizers()

        let rawSelf = Unmanaged.passUnretained(self).toOpaque()
        RustCoreBridge.setVideoFrameCallback(rustVideoFrameTrampoline, userData: rawSelf)
    }

    private func setupPeripheralAndGestureRecognizers() {
        // iPadOS Magic Keyboard trackpad & Bluetooth mouse hover tracking
        let hover = UIHoverGestureRecognizer(target: self, action: #selector(handleHover(_:)))
        addGestureRecognizer(hover)

        // iPadOS 2-finger trackpad scroll & Bluetooth mouse wheel -> HighResScroll
        let scrollPan = UIPanGestureRecognizer(target: self, action: #selector(handleIndirectScroll(_:)))
        scrollPan.allowedScrollTypesMask = .all
        scrollPan.allowedTouchTypes = []
        scrollPan.cancelsTouchesInView = false
        indirectScrollRecognizer = scrollPan
        addGestureRecognizer(scrollPan)

        // 3-finger quick tap anywhere on canvas toggles the native system keyboard
        let threeFingerTap = UITapGestureRecognizer(target: self, action: #selector(handleThreeFingerTap(_:)))
        threeFingerTap.numberOfTouchesRequired = 3
        threeFingerTap.numberOfTapsRequired = 1
        threeFingerTap.cancelsTouchesInView = false
        threeFingerTap.delaysTouchesBegan = false
        threeFingerTap.delaysTouchesEnded = false
        threeFingerTap.allowedTouchTypes = [NSNumber(value: UITouch.TouchType.direct.rawValue)]
        addGestureRecognizer(threeFingerTap)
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

    func resetVideoDecoder() {
        decoder.reset()
        if Thread.isMainThread {
            displayLayer.flushAndRemoveImage()
        } else {
            DispatchQueue.main.async { [weak self] in
                self?.displayLayer.flushAndRemoveImage()
            }
        }
    }

    override func didMoveToWindow() {
        super.didMoveToWindow()
        if window == nil {
            dismissSwallowedTouches.removeAll()
            ignoredTouches.removeAll()
            claimedTouches.removeAll()
            tapStart = nil
            activeTouchRefs.removeAll()
            touchIds.removeAll()
            indirectButtonMap.removeAll()
            suppressThreeFingerTap = false
            swallowingIndirectScroll = false
            stopLongPressTimer()
        }
    }

    private func pruneTouchDictionary(_ dict: inout [ObjectIdentifier: WeakTouch], event: UIEvent? = nil) {
        guard !dict.isEmpty else { return }
        let activeInEvent = event?.allTouches
        dict = dict.filter { _, ref in
            guard let touch = ref.value else { return false }
            guard let touchWindow = touch.window, touchWindow === self.window else { return false }
            guard touch.phase != .ended && touch.phase != .cancelled else { return false }
            if let activeInEvent, !activeInEvent.contains(touch) {
                let sameTypeInEvent = activeInEvent.contains {
                    ($0.type == .indirectPointer) == (touch.type == .indirectPointer)
                }
                if sameTypeInEvent {
                    return false
                }
            }
            return true
        }
    }

    private func pruneSwallowedTouches(event: UIEvent? = nil) {
        pruneTouchDictionary(&dismissSwallowedTouches, event: event)
        pruneTouchDictionary(&ignoredTouches, event: event)
    }

    private var effectiveCanvasSize: CGSize {
        CGSize(width: max(bounds.width, 1), height: max(bounds.height, 1))
    }

    private func layoutDisplayLayer() {
        let eff = effectiveCanvasSize
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        displayLayer.bounds = CGRect(origin: .zero, size: eff)
        displayLayer.position = CGPoint(x: eff.width * 0.5, y: eff.height * 0.5)
        applyViewportTransform()
        CATransaction.commit()
    }

    private func updateViewportIfNeeded() {
        let eff = effectiveCanvasSize
        guard eff != lastViewportViewSize || streamSize != lastViewportStreamSize else { return }
        lastViewportViewSize = eff
        lastViewportStreamSize = streamSize
        translator.setViewport(viewSize: eff, streamSize: streamSize)
        // The Rust translator clamps pan when the viewport changes. Use the
        // same limits for the layer and the indirect pointer's inverse transform.
        let fit = fittedVideoSize(in: eff)
        let maxPanX = max(0, (fit.width * currentZoom - eff.width) * 0.5)
        let maxPanY = max(0, (fit.height * currentZoom - eff.height) * 0.5)
        currentPan.x = min(max(currentPan.x, -maxPanX), maxPanX)
        currentPan.y = min(max(currentPan.y, -maxPanY), maxPanY)
        layoutDisplayLayer()
    }

    private func fittedVideoSize(in viewport: CGSize) -> CGSize {
        let w = max(streamSize.width, 1)
        let h = max(streamSize.height, 1)
        let scale = min(viewport.width / w, viewport.height / h)
        return CGSize(width: max(w * scale, 1), height: max(h * scale, 1))
    }

    func setCamera(_ next: MobileCamera?, spring: Bool) {
        guard next != camera else { return }
        camera = next
        useSpring = spring
        layoutDisplayLayer()
    }

    func setMagnifier(_ point: CGPoint?) {
        guard point != magnifierPoint else { return }
        magnifierPoint = point
        guard point != nil else {
            magnifier?.removeFromSuperview()
            magnifier = nil
            magnifierLayer = nil
            decoder.magnifierLayer = nil
            return
        }
        if magnifier == nil {
            let lens = UIView()
            lens.backgroundColor = .black
            lens.isUserInteractionEnabled = false
            lens.layer.cornerRadius = 18
            lens.layer.borderWidth = 2
            lens.layer.borderColor = UIColor.systemCyan.cgColor
            lens.clipsToBounds = true

            let image = AVSampleBufferDisplayLayer()
            image.videoGravity = .resizeAspect
            lens.layer.addSublayer(image)
            addSubview(lens)
            magnifier = lens
            magnifierLayer = image
            decoder.magnifierLayer = image
            RustCoreBridge.requestIdrFrame()
        }
        layoutMagnifier()
    }

    private func layoutMagnifier() {
        guard let lens = magnifier, let image = magnifierLayer, let point = magnifierPoint else { return }
        let center = geometry.project(point)
        let width = min(bounds.width, 108)
        let height = min(bounds.height, 65)
        let x = min(max(center.x - width / 2, 0), bounds.width - width)
        let above = center.y - height - 36
        let y = above >= 0 ? above : min(center.y + 36, bounds.height - height)
        lens.frame = CGRect(x: x, y: max(y, 0), width: width, height: height)
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        let zoom: CGFloat = 2.6
        image.frame = CGRect(
            x: width / 2 - point.x * geometry.image.width * zoom,
            y: height / 2 - point.y * geometry.image.height * zoom,
            width: geometry.image.width * zoom,
            height: geometry.image.height * zoom
        )
        CATransaction.commit()
    }

    private func streamCoords(_ point: CGPoint) -> (x: Int16, y: Int16, refW: Int16, refH: Int16) {
        let width = min(max(streamSize.width, 1), CGFloat(Int16.max))
        let height = min(max(streamSize.height, 1), CGFloat(Int16.max))
        return (Int16((point.x * width).rounded()), Int16((point.y * height).rounded()), Int16(width), Int16(height))
    }

    private func viewToStreamCoords(_ point: CGPoint) -> (x: Int16, y: Int16, refW: Int16, refH: Int16) {
        streamCoords(geometry.desktopPoint(at: point))
    }

    @objc private func handleHover(_ recognizer: UIHoverGestureRecognizer) {
        guard recognizer.state == .began || recognizer.state == .changed else { return }
        let loc = recognizer.location(in: self)
        let (sx, sy, refW, refH) = viewToStreamCoords(loc)
        onInputEvents?([.mouseMoveAbs(x: sx, y: sy, refW: refW, refH: refH)])
    }

    @objc private func handleIndirectScroll(_ recognizer: UIPanGestureRecognizer) {
        pruneSwallowedTouches()
        // The menu closes on the first callback, but the same pan can keep producing deltas.
        if recognizer.state == .began {
            swallowingIndirectScroll = false
        }
        if swallowingIndirectScroll || !dismissSwallowedTouches.isEmpty || (dismissOverlayMenuIfOpen?() == true) {
            swallowingIndirectScroll = true
            recognizer.setTranslation(.zero, in: self)
            indirectScrollAccumV = 0
            indirectScrollAccumH = 0
            if recognizer.state == .ended || recognizer.state == .cancelled || recognizer.state == .failed {
                swallowingIndirectScroll = false
            }
            return
        }
        switch recognizer.state {
        case .began:
            indirectScrollAccumV = 0
            indirectScrollAccumH = 0
            emitIndirectScrollDelta(from: recognizer)
        case .changed:
            emitIndirectScrollDelta(from: recognizer)
        case .ended, .cancelled, .failed:
            emitIndirectScrollDelta(from: recognizer)
            indirectScrollAccumV = 0
            indirectScrollAccumH = 0
        default:
            break
        }
    }

    private func emitIndirectScrollDelta(from recognizer: UIPanGestureRecognizer) {
        let delta = recognizer.translation(in: self)
        recognizer.setTranslation(.zero, in: self)
        guard abs(delta.x) > 0.01 || abs(delta.y) > 0.01 else { return }

        let sensitivity: CGFloat = 2.6
        indirectScrollAccumV += delta.y * sensitivity
        indirectScrollAccumH += delta.x * sensitivity
        let sv = Int(indirectScrollAccumV.rounded(.towardZero))
        let sh = Int(indirectScrollAccumH.rounded(.towardZero))
        guard sv != 0 || sh != 0 else { return }

        indirectScrollAccumV -= CGFloat(sv)
        indirectScrollAccumH -= CGFloat(sh)
        let clampedV = Int16(min(max(sv, Int(Int16.min)), Int(Int16.max)))
        let clampedH = Int16(min(max(sh, Int(Int16.min)), Int(Int16.max)))
        onInputEvents?([.highResScroll(deltaV: clampedV, deltaH: clampedH)])
    }

    @objc private func handleThreeFingerTap(_ recognizer: UITapGestureRecognizer) {
        guard recognizer.state == .ended else { return }
        pruneSwallowedTouches()
        if suppressThreeFingerTap || !dismissSwallowedTouches.isEmpty || (dismissOverlayMenuIfOpen?() == true) {
            return
        }
        rightClickHaptic.impactOccurred()
        onThreeFingerTap?()
    }

    private func containsRightClickPress(_ events: [DecodedInputEvent]) -> Bool {
        events.contains { ev in
            if case .mouseButton(pressed: true, button: 3) = ev {
                return true
            }
            return false
        }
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
                if self.containsRightClickPress(evs) {
                    self.rightClickHaptic.impactOccurred()
                }
                let point = self.activeTouchRefs.values.compactMap { $0.value }.first?.location(in: self)
                self.dispatchEvents(evs, directPoint: point)
            }
        }
    }

    private func stopLongPressTimer() {
        longPressTimer?.invalidate()
        longPressTimer = nil
    }

    override func layoutSubviews() {
        super.layoutSubviews()
        updateViewportIfNeeded()
    }

    func releaseInput() {
        tapStart = nil
        lastDirectTap = nil
        pruneSwallowedTouches()
        if !touchIds.isEmpty { suppressThreeFingerTap = true }
        // Only ignore future Moved/Ended/Cancelled callbacks for touches that were live
        // when input was released; never let them block subsequent new touchesBegan sequences.
        for key in touchIds.keys {
            if let ref = activeTouchRefs[key], let touch = ref.value,
               touch.phase != .ended && touch.phase != .cancelled {
                ignoredTouches[key] = ref
            }
        }
        for key in indirectButtonMap.keys {
            if let ref = activeTouchRefs[key], let touch = ref.value,
               touch.phase != .ended && touch.phase != .cancelled {
                ignoredTouches[key] = ref
            }
        }
        for (key, ref) in dismissSwallowedTouches {
            if let touch = ref.value, touch.phase != .ended && touch.phase != .cancelled {
                ignoredTouches[key] = ref
            }
        }
        dismissSwallowedTouches.removeAll()
        activeTouchRefs.removeAll()
        touchIds.removeAll()
        stopLongPressTimer()
        var releases = translator.setMode(touchMode)
        releases += translator.setDragLock(false)
        releases += Set(indirectButtonMap.values).map { .mouseButton(pressed: false, button: $0) }
        indirectButtonMap.removeAll()
        indirectScrollAccumV = 0
        indirectScrollAccumH = 0
        let scrollState = indirectScrollRecognizer?.state
        swallowingIndirectScroll = (scrollState == .began || scrollState == .changed)
        dispatchEvents(releases)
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
        let size = effectiveCanvasSize
        let fit = fittedVideoSize(in: size)
        var zoom = currentZoom
        var pan = currentPan
        if let camera {
            if let crop = camera.crop, crop.width > 0.001, crop.height > 0.001 {
                zoom = min(12, max(size.width / (crop.width * fit.width), size.height / (crop.height * fit.height)))
            } else {
                zoom = max(1, camera.zoom)
            }
            let maxX = max(0, (fit.width * zoom - size.width) / 2)
            let maxY = max(0, (fit.height * zoom - size.height) / 2)
            pan = CGPoint(
                x: min(max((0.5 - camera.center.x) * fit.width * zoom, -maxX), maxX),
                y: min(max((0.5 - camera.center.y) * fit.height * zoom, -maxY), maxY)
            )
        }
        let t = CGAffineTransform(translationX: pan.x, y: pan.y).scaledBy(x: zoom, y: zoom)
        if useSpring {
            let animation = CASpringAnimation(keyPath: "transform")
            animation.fromValue = displayLayer.presentation()?.transform ?? displayLayer.transform
            animation.toValue = CATransform3DMakeAffineTransform(t)
            animation.stiffness = 200
            animation.damping = 27
            animation.duration = animation.settlingDuration
            displayLayer.add(animation, forKey: "mobileCamera")
        } else {
            displayLayer.removeAnimation(forKey: "mobileCamera")
        }
        useSpring = false
        displayLayer.setAffineTransform(t)
        let next = MobileCanvasGeometry(
            bounds: CGRect(origin: .zero, size: size),
            image: CGRect(
                x: (size.width - fit.width * zoom) / 2 + pan.x,
                y: (size.height - fit.height * zoom) / 2 + pan.y,
                width: fit.width * zoom,
                height: fit.height * zoom
            )
        )
        if next != geometry {
            geometry = next
            DispatchQueue.main.async { [weak self] in
                guard let self, self.geometry == next else { return }
                self.onGeometryChanged?(next)
            }
        }
        layoutMagnifier()
    }

    private func id(for touch: UITouch) -> UInt32 {
        let key = ObjectIdentifier(touch)
        activeTouchRefs[key] = WeakTouch(value: touch)
        if let existing = touchIds[key] {
            return existing
        }
        let assigned = nextTouchId
        nextTouchId &+= 1
        if nextTouchId == 0 { nextTouchId = 1 }
        touchIds[key] = assigned
        return assigned
    }

    private func handleIndirectPointerTouches(_ touches: [UITouch], phase: UInt8, event: UIEvent?) {
        var events: [DecodedInputEvent] = []
        events.reserveCapacity(touches.count * 2)
        for touch in touches {
            let key = ObjectIdentifier(touch)
            let (sx, sy, refW, refH) = viewToStreamCoords(touch.location(in: self))
            switch phase {
            case UInt8(FD_TOUCH_PHASE_BEGAN):
                let button: UInt8
                if let mask = event?.buttonMask {
                    if mask.contains(.secondary) {
                        button = 3 // Right button
                    } else if (mask.rawValue & (1 << 2)) != 0 {
                        button = 2 // Middle button
                    } else {
                        button = 1 // Primary / Left button
                    }
                } else {
                    button = 1
                }
                indirectButtonMap[key] = button
                activeTouchRefs[key] = WeakTouch(value: touch)
                events.append(.mouseMoveAbs(x: sx, y: sy, refW: refW, refH: refH))
                events.append(.mouseButton(pressed: true, button: button))
            case UInt8(FD_TOUCH_PHASE_MOVED):
                events.append(.mouseMoveAbs(x: sx, y: sy, refW: refW, refH: refH))
            default:
                let button = indirectButtonMap.removeValue(forKey: key) ?? 1
                activeTouchRefs.removeValue(forKey: key)
                events.append(.mouseMoveAbs(x: sx, y: sy, refW: refW, refH: refH))
                events.append(.mouseButton(pressed: false, button: button))
            }
        }
        if !events.isEmpty {
            onInputEvents?(events)
        }
    }

    private func handleDirectTouches(_ touches: [UITouch], phase: UInt8) {
        guard !touches.isEmpty else { return }
        let nowMs = UInt64(Date().timeIntervalSince1970 * 1000)
        var pts: [FdTouchPoint] = []
        pts.reserveCapacity(touches.count)
        for t in touches {
            let loc = t.location(in: self)
            let tid = id(for: t)
            pts.append(FdTouchPoint(id: tid, x: Float(loc.x), y: Float(loc.y), phase: phase))
            if phase == UInt8(FD_TOUCH_PHASE_ENDED) || phase == UInt8(FD_TOUCH_PHASE_CANCELLED) {
                let key = ObjectIdentifier(t)
                touchIds.removeValue(forKey: key)
                activeTouchRefs.removeValue(forKey: key)
            }
        }
        let events = translator.process(points: pts, nowMs: nowMs)
        if touchIds.isEmpty {
            stopLongPressTimer()
        } else {
            startLongPressTimerIfNeeded()
        }
        if containsRightClickPress(events) {
            rightClickHaptic.impactOccurred()
        }
        dispatchEvents(events, directPoint: touches.first?.location(in: self))
    }

    private func routeTouches(_ touches: Set<UITouch>, phase: UInt8, event: UIEvent?) {
        var indirectTouches: [UITouch] = []
        var directTouches: [UITouch] = []
        for t in touches {
            if t.type == .indirectPointer {
                indirectTouches.append(t)
            } else {
                directTouches.append(t)
            }
        }
        if !indirectTouches.isEmpty {
            handleIndirectPointerTouches(indirectTouches, phase: phase, event: event)
        }
        if !directTouches.isEmpty {
            handleDirectTouches(directTouches, phase: phase)
        }
    }

    private func dispatchEvents(_ events: [DecodedInputEvent], directPoint: CGPoint? = nil) {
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
            } else if camera != nil, let directPoint, case .mouseMoveAbs = ev {
                let mapped = viewToStreamCoords(directPoint)
                forwarded.append(.mouseMoveAbs(x: mapped.x, y: mapped.y, refW: mapped.refW, refH: mapped.refH))
            } else {
                forwarded.append(ev)
            }
        }
        if !forwarded.isEmpty {
            onInputEvents?(forwarded)
        }
    }

    override func touchesBegan(_ touches: Set<UITouch>, with event: UIEvent?) {
        if !claimedTouches.isEmpty {
            claimedTouches.formUnion(touches)
            tapStart = nil
            return
        }
        if touches.count == 1, let touch = touches.first, touch.type == .direct, tapStart == nil, touchIds.isEmpty {
            let claimed = claimDirectTouch?() == true
            tapStart = (touch, touch.location(in: self), claimed, false)
            if claimed {
                claimedTouches.insert(touch)
                return
            }
        } else {
            tapStart = nil
        }
        pruneSwallowedTouches(event: event)
        for t in touches {
            ignoredTouches.removeValue(forKey: ObjectIdentifier(t))
        }
        // The recognizer can finish after touchesEnded has removed the last swallowed ID.
        // Keep the decision until a fresh direct-touch sequence starts.
        if touchIds.isEmpty && dismissSwallowedTouches.isEmpty && touches.contains(where: { $0.type == .direct }) {
            suppressThreeFingerTap = false
        }
        // If the floating quick bar is open (or a dismiss gesture is still held down),
        // collapse the menu and swallow the entire touch sequence so zero clicks/strokes leak remotely.
        if !dismissSwallowedTouches.isEmpty || (dismissOverlayMenuIfOpen?() == true) {
            suppressThreeFingerTap = true
            for t in touches {
                dismissSwallowedTouches[ObjectIdentifier(t)] = WeakTouch(value: t)
            }
            return
        }
        rightClickHaptic.prepare()
        routeTouches(touches, phase: UInt8(FD_TOUCH_PHASE_BEGAN), event: event)
    }

    override func touchesMoved(_ touches: Set<UITouch>, with event: UIEvent?) {
        if var tap = tapStart, touches.contains(tap.touch) {
            let point = tap.touch.location(in: self)
            if !tap.moved && hypot(point.x - tap.point.x, point.y - tap.point.y) < 5 {
                return
            }
            tap.moved = true
            tapStart = tap
        }
        if !claimedTouches.isEmpty { return }
        let active: Set<UITouch>
        if !dismissSwallowedTouches.isEmpty || !ignoredTouches.isEmpty {
            active = touches.filter { touch in
                let key = ObjectIdentifier(touch)
                return dismissSwallowedTouches[key] == nil && ignoredTouches[key] == nil
            }
            pruneSwallowedTouches(event: event)
        } else {
            active = touches
        }
        guard !active.isEmpty else { return }
        routeTouches(active, phase: UInt8(FD_TOUCH_PHASE_MOVED), event: event)
    }

    override func touchesEnded(_ touches: Set<UITouch>, with event: UIEvent?) {
        let tap = tapStart.flatMap { touches.contains($0.touch) ? $0 : nil }
        if tap != nil { tapStart = nil }
        defer {
            if let tap, !tap.moved, tap.claimed || !suppressThreeFingerTap {
                let time = tap.touch.timestamp
                var double = false
                if !tap.claimed, let (previous, lastTime) = lastDirectTap {
                    double = time - lastTime <= 0.42 && hypot(previous.x - tap.point.x, previous.y - tap.point.y) <= 14
                }
                lastDirectTap = double || tap.claimed ? nil : (tap.point, time)
                onDesktopTap?(geometry.desktopPoint(at: tap.point), double, tap.claimed)
            }
        }
        if !claimedTouches.isEmpty {
            claimedTouches.subtract(touches)
            return
        }
        let active: Set<UITouch>
        if !dismissSwallowedTouches.isEmpty || !ignoredTouches.isEmpty {
            active = touches.filter { touch in
                let key = ObjectIdentifier(touch)
                let wasDismissSwallowed = dismissSwallowedTouches.removeValue(forKey: key) != nil
                let wasIgnored = ignoredTouches.removeValue(forKey: key) != nil
                return !wasDismissSwallowed && !wasIgnored
            }
            pruneSwallowedTouches(event: event)
        } else {
            active = touches
        }
        guard !active.isEmpty else { return }
        routeTouches(active, phase: UInt8(FD_TOUCH_PHASE_ENDED), event: event)
    }

    override func touchesCancelled(_ touches: Set<UITouch>, with event: UIEvent?) {
        tapStart = nil
        lastDirectTap = nil
        claimedTouches.subtract(touches)
        defer { onInputCancelled?() }
        let active: Set<UITouch>
        if !dismissSwallowedTouches.isEmpty || !ignoredTouches.isEmpty {
            active = touches.filter { touch in
                let key = ObjectIdentifier(touch)
                let wasDismissSwallowed = dismissSwallowedTouches.removeValue(forKey: key) != nil
                let wasIgnored = ignoredTouches.removeValue(forKey: key) != nil
                return !wasDismissSwallowed && !wasIgnored
            }
            pruneSwallowedTouches(event: event)
        } else {
            active = touches
        }
        guard !active.isEmpty else { return }
        routeTouches(active, phase: UInt8(FD_TOUCH_PHASE_CANCELLED), event: event)
    }
}

struct MetalVideoCanvas: UIViewRepresentable {
    var touchMode: TouchControlMode
    var streamSize: CGSize
    var dragLock: Bool
    var resetZoomToken: Int
    var camera: MobileCamera? = nil
    var spring = false
    var magnifierPoint: CGPoint? = nil
    var claimDirectTouch: (() -> Bool)? = nil
    var onDesktopTap: ((CGPoint, Bool, Bool) -> Void)? = nil
    var onGeometryChanged: ((MobileCanvasGeometry) -> Void)? = nil
    var onInputCancelled: (() -> Void)? = nil
    var onInputEvents: ([DecodedInputEvent]) -> Void
    var onZoomChanged: (CGFloat) -> Void
    var onThreeFingerTap: (() -> Void)? = nil
    var dismissOverlayMenuIfOpen: (() -> Bool)? = nil
    var onViewCreated: ((VideoCanvasUIView) -> Void)? = nil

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
        v.onGeometryChanged = onGeometryChanged
        v.onDesktopTap = onDesktopTap
        v.claimDirectTouch = claimDirectTouch
        v.onInputCancelled = onInputCancelled
        v.setCamera(camera, spring: spring)
        v.onInputEvents = onInputEvents
        v.onZoomChanged = onZoomChanged
        v.onThreeFingerTap = onThreeFingerTap
        v.dismissOverlayMenuIfOpen = dismissOverlayMenuIfOpen
        onViewCreated?(v)
        return v
    }

    func updateUIView(_ uiView: VideoCanvasUIView, context: Context) {
        uiView.touchMode = touchMode
        uiView.streamSize = streamSize
        uiView.onGeometryChanged = onGeometryChanged
        uiView.onDesktopTap = onDesktopTap
        uiView.claimDirectTouch = claimDirectTouch
        uiView.onInputCancelled = onInputCancelled
        uiView.setCamera(camera, spring: spring)
        uiView.setMagnifier(magnifierPoint)
        uiView.onInputEvents = onInputEvents
        uiView.onZoomChanged = onZoomChanged
        uiView.onThreeFingerTap = onThreeFingerTap
        uiView.dismissOverlayMenuIfOpen = dismissOverlayMenuIfOpen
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
