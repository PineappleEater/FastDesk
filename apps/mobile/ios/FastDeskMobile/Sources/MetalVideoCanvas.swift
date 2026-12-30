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
    private var _keyframes = 0
    private var lastConfigSignature: Int = 0
    private var resetGeneration: UInt64 = 0
    private var recovering = false
    private var lastRecoveryRequest: CFTimeInterval = 0
    /// Pictures take the way through the filter. Changes only with a complete picture.
    private var filtering = false
    private lazy var filtered = FilteredVideo(
        show: { [weak self] in self?.show($0, generation: $1) },
        lost: { [weak self] in self?.recover(generation: $0) })
    private var observers: [NSObjectProtocol] = []

    // Obtain the renderer on the UI thread once. iOS 17+ supports submitting
    // samples directly on the ordered video callback instead of the UI queue.
    private let renderSample: ((CMSampleBuffer) -> Bool)?

    private let requestRefresh: () -> Void
    private weak var layer: AVSampleBufferDisplayLayer?

    init(layer: AVSampleBufferDisplayLayer, requestRefresh: @escaping () -> Void = { RustCoreBridge.requestIdrFrame() }) {
        self.requestRefresh = requestRefresh
        self.layer = layer
        if #available(iOS 17.0, *) {
            let renderer = layer.sampleBufferRenderer
            renderSample = { sample in
                if renderer.status == .failed || renderer.requiresFlushToResumeDecoding {
                    renderer.flush()
                    return false
                }
                guard renderer.isReadyForMoreMediaData else { return false }
                renderer.enqueue(sample)
                return true
            }
        } else {
            renderSample = nil
        }
        let center = NotificationCenter.default
        observers = [
            center.addObserver(forName: PictureFilter.changed, object: nil, queue: nil) { [weak self] _ in self?.filterChanged() },
            // The system does not draw for an app in the background.
            center.addObserver(forName: UIApplication.didBecomeActiveNotification, object: nil, queue: nil) { [weak self] _ in self?.redraw() },
        ]
    }

    deinit { observers.forEach(NotificationCenter.default.removeObserver) }

    private func filterChanged() {
        if redraw() != (PictureFilter.current.look != .original) { requestRefresh() }
    }

    /// Returns whether pictures go through the filter.
    @discardableResult
    private func redraw() -> Bool {
        stateLock.lock()
        defer { stateLock.unlock() }
        if filtering { filtered.redraw() }
        return filtering
    }

    private func show(_ sample: CMSampleBuffer, generation: UInt64) {
        guard let renderSample else {
            DispatchQueue.main.async { [weak self] in
                guard let self, let layer = self.layer, self.isResetGenerationCurrent(generation) else { return }
                if layer.status == .failed || layer.requiresFlushToResumeDecoding { layer.flush() }
                layer.enqueue(sample)
            }
            return
        }
        stateLock.lock()
        defer { stateLock.unlock() }
        // The first try may only have cleared an error.
        if resetGeneration == generation, !renderSample(sample) { _ = renderSample(sample) }
    }

    /// The video can only go on with a complete picture.
    private func recover(generation: UInt64) {
        stateLock.lock()
        let now = CACurrentMediaTime()
        let ask = resetGeneration == generation && (!recovering || now - lastRecoveryRequest >= 0.25)
        if ask { (recovering, lastRecoveryRequest) = (true, now) }
        stateLock.unlock()
        if ask { DispatchQueue.main.async { [weak self] in self?.requestRefresh() } }
    }

    /// Rises with every complete picture. A display switch starts with one.
    var keyframes: Int {
        stateLock.lock()
        defer { stateLock.unlock() }
        return _keyframes
    }

    var formatDescription: CMVideoFormatDescription? {
        stateLock.lock()
        defer { stateLock.unlock() }
        return _formatDescription
    }

    var decodedDimensions: CGSize? {
        stateLock.lock()
        let fmt = _formatDescription
        stateLock.unlock()
        guard let fmt else { return nil }
        let d = CMVideoFormatDescriptionGetDimensions(fmt)
        guard d.width > 0, d.height > 0 else { return nil }
        return CGSize(width: CGFloat(d.width), height: CGFloat(d.height))
    }

    func reset() {
        stateLock.lock()
        _formatDescription = nil
        lastConfigSignature = 0
        resetGeneration &+= 1
        recovering = false
        lastRecoveryRequest = 0
        if filtering { filtered.stop() }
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
    func enqueueAccessUnit(_ bytes: UnsafePointer<UInt8>, length: Int, keyframe: Bool, to displayLayer: AVSampleBufferDisplayLayer) {
        stateLock.lock()
        let fmt = _formatDescription
        if keyframe {
            _keyframes &+= 1
            if filtering != (PictureFilter.current.look != .original) {
                filtering.toggle()
                if !filtering { filtered.stop() }
                // Nothing that is still on its way through the filter may follow this picture.
                resetGeneration &+= 1
            }
        }
        let throughFilter = filtering
        let expectedGen = resetGeneration
        stateLock.unlock()
        guard let fmt, length > 0 else { return }

        // The callback owns the source until we return. Copy straight into
        // Core Media's retained buffer, with no intermediate Data allocation.
        var blockBuffer: CMBlockBuffer?
        let status = CMBlockBufferCreateWithMemoryBlock(
            allocator: kCFAllocatorDefault, memoryBlock: nil, blockLength: length,
            blockAllocator: kCFAllocatorDefault, customBlockSource: nil,
            offsetToData: 0, dataLength: length, flags: 0, blockBufferOut: &blockBuffer
        )
        guard status == kCMBlockBufferNoErr, let blockBuffer,
              CMBlockBufferReplaceDataBytes(with: bytes, blockBuffer: blockBuffer,
                  offsetIntoDestination: 0, dataLength: length) == kCMBlockBufferNoErr else { return }

        var sampleBuffer: CMSampleBuffer?
        var sampleSize = length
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

        sampleBuffer.showAtOnce()

        if throughFilter {
            stateLock.lock()
            if keyframe { recovering = false }
            let broken = recovering
            stateLock.unlock()
            if broken { recover(generation: expectedGen) } else { filtered.add(sampleBuffer, epoch: expectedGen) }
            return
        }

        if let renderSample {
            // Serialize submission with reset. A packet prepared by the old
            // session must never follow the flush for a new desktop.
            stateLock.lock()
            guard resetGeneration == expectedGen else {
                stateLock.unlock()
                return
            }
            // If the renderer rejected a reference, dependent pictures are
            // unusable. Resume on the next IDR instead of feeding a broken chain.
            let submitted = (!recovering || keyframe) && renderSample(sampleBuffer)
            let now = CACurrentMediaTime()
            let needsKeyframe = !submitted && (!recovering || now - lastRecoveryRequest >= 0.25)
            if needsKeyframe { lastRecoveryRequest = now }
            recovering = !submitted
            stateLock.unlock()
            // Never call the backend recursively from a frame callback.
            if needsKeyframe {
                DispatchQueue.main.async { [weak self] in
                    if self?.isResetGenerationCurrent(expectedGen) == true {
                        self?.requestRefresh()
                    }
                }
            }
            return
        }
        DispatchQueue.main.async { [weak self, weak displayLayer] in
            guard let self, let displayLayer, self.isResetGenerationCurrent(expectedGen) else {
                return
            }
            if displayLayer.status == .failed || displayLayer.requiresFlushToResumeDecoding {
                displayLayer.flush()
                self.requestRefresh()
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
        if isConfig {
            let payload = Data(bytes: dataPtr, count: length)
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
            enqueueAccessUnit(dataPtr, length: length,
                              keyframe: flags & UInt8(FD_FRAME_FLAG_IDR) != 0, to: displayLayer)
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

final class VideoCanvasUIView: UIView, UIGestureRecognizerDelegate {
    private let videoBounds = CALayer()
    let displayLayer = AVSampleBufferDisplayLayer()
    let decoder: HardwareSampleVideoDecoder

    var landscapeControls = false {
        didSet {
            if oldValue != landscapeControls {
                releaseInput()
                updateViewportIfNeeded()
            }
        }
    }
    var touchMode: TouchControlMode = .directTouch {
        didSet {
            if oldValue != touchMode {
                modeChanged = true
                releaseInput()
                updateViewportIfNeeded()
                watchPointer()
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
    var externalScrollBezelWidth: CGFloat = 0
    var onStripSource: ((Bool) -> Void)?
    private var stripFromBezel = false
    var backdrop: StreamBackdrop = .gray {
        didSet {
            if oldValue != backdrop {
                backgroundColor = backdrop.uiColor
            }
        }
    }
    var targetFps: Int = 60 {
        didSet {
            if oldValue != targetFps {
                updateRefreshPacemaker()
            }
        }
    }
    private var refreshPacemaker: CADisplayLink?
    private var lifecycleObservers: [NSObjectProtocol] = []
    var onInputEvents: (([DecodedInputEvent]) -> Void)?
    var onZoomChanged: ((CGFloat) -> Void)?
    var onThreeFingerTap: (() -> Void)?
    /// A mouse key or the scroll strip came into use, or is no longer.
    var onPadLight: ((PadLight) -> Void)?
    var onStripY: ((CGFloat?) -> Void)?
    private var padLight: PadLight = [] {
        didSet { if padLight != oldValue { onPadLight?(padLight) } }
    }
    /// Its trackpad decides what swipes with three fingers do.
    var remoteMac = false {
        didSet { translator.setRemoteMac(remoteMac) }
    }
    /// A drag or a double tap ended here and probably selected something.
    var onSelected: ((CGPoint) -> Void)?
    private var selection = SelectionGuess()
    private var lastFinger = CGPoint.zero
    var dismissOverlayMenuIfOpen: (() -> Bool)?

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
    private let touchDefaults = UILongPressGestureRecognizer()
    private let momentum = ScrollMomentum()
    private var stripVelocity = ScrollVelocityTracker()
    private var stripBrakeVelocityY: CGFloat = 0
    private var stripBrakeTime: TimeInterval = 0
    private var touchScrolled = false
    /// One finger is moving the picture or the page.
    private var pictureSlid = false
    private var blockCoast = false
    /// Two fingers are moving the picture, and when they last changed its size.
    private var picturePanned = false
    private var pinched: TimeInterval = 0
    private var stoppingTouch: ObjectIdentifier?
    /// A finger rests on the left mouse key.
    private var explicitHold: Bool { padLight.contains(.leftKey) }
    /// The last stroke of one finger was on the scroll strip.
    private var onStrip = false
    /// The events being sent come from fingers on the glass.
    private var byFingers = false
    private var currentZoom: CGFloat = 1.0
    /// Where the mouse of the computer is, as a fraction of the desktop, and whether the computer said so
    /// since it was asked. Before that it is a guess.
    private var cursor = CGPoint(x: 0.5, y: 0.5)
    private var cursorReported = false
    private var cursorWatch: CursorWatch?
    private var focusTimer: Timer?
    private var focusActive = false
    private var typingView: TypingViewport?
    private var savedForRestore: TypingViewport?
    private var typingAnchor = CGPoint(x: 0.5, y: 0.5)
    private var anchorMoved = false
    private var anchorIsCaret = false
    private var pointerIsAbsolute = false
    private var pointerMoved: TimeInterval = 0
    private var reportedCaret: CGPoint?
    private var pointerTimer: Timer?
    private var typingLayoutChanged = false
    private var applyingTypingView = false
    private var changingFocus = false
    private var modeChanged = false
    private var glide: PictureGlide?
    private var glideLink: CADisplayLink?
    private var glideTime: CFTimeInterval = 0
    /// True while a change should glide instead of following a finger.
    private var gliding = false
    /// The picture as it is on the screen right now.
    private var shownFrame = CGRect.zero
    private var heldButtons = Set<UInt8>()
    var focusScale: Double? {
        didSet {
            guard oldValue != focusScale, focusActive else { return }
            DispatchQueue.main.async { [weak self] in
                guard let self, self.focusActive else { return }
                if self.focusScale == nil { self.endFocus() } else { self.focusActivity() }
            }
        }
    }
    private var currentPan: CGPoint = .zero
    private var lastViewportViewSize: CGSize = .zero
    private var lastViewportStreamSize: CGSize = .zero

    private let clickHaptic = UIImpactFeedbackGenerator(style: .light)
    private let dragHaptic = UIImpactFeedbackGenerator(style: .medium)
    private var dragEngaged = false
    private var indirectButtonMap: [ObjectIdentifier: UInt8] = [:]
    private var indirectScrollAccumV: CGFloat = 0
    private var indirectScrollAccumH: CGFloat = 0

    override init(frame: CGRect) {
        self.decoder = HardwareSampleVideoDecoder(layer: displayLayer)
        self.translator = TouchTranslatorWrapper(
            mode: .directTouch,
            viewSize: CGSize(width: max(frame.width, 1), height: max(frame.height, 1)),
            streamSize: CGSize(width: 2560, height: 1600)
        )
        super.init(frame: frame)
        dragHaptic.prepare()
        backgroundColor = backdrop.uiColor
        isMultipleTouchEnabled = true
        clipsToBounds = true

        displayLayer.videoGravity = .resizeAspect
        displayLayer.backgroundColor = UIColor.clear.cgColor
        videoBounds.masksToBounds = true
        layer.addSublayer(videoBounds)
        videoBounds.addSublayer(displayLayer)

        setupPeripheralAndGestureRecognizers()

        let rawSelf = Unmanaged.passUnretained(self).toOpaque()
        RustCoreBridge.setVideoFrameCallback(rustVideoFrameTrampoline, userData: rawSelf)
        let center = NotificationCenter.default
        lifecycleObservers = [
            center.addObserver(forName: UIApplication.willResignActiveNotification, object: nil, queue: .main) { [weak self] _ in
                self?.stopRefreshPacemaker()
            },
            center.addObserver(forName: UIApplication.didBecomeActiveNotification, object: nil, queue: .main) { [weak self] _ in
                self?.updateRefreshPacemaker()
            }
        ]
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

        // Observe system velocity without stealing touches from the shared
        // translator, which decides between pinch, scroll and finger handoff.
        let twoFingerPan = UIPanGestureRecognizer(target: self, action: #selector(finishScroll(_:)))
        twoFingerPan.minimumNumberOfTouches = 2
        twoFingerPan.maximumNumberOfTouches = 2
        twoFingerPan.allowedTouchTypes = [NSNumber(value: UITouch.TouchType.direct.rawValue)]
        twoFingerPan.cancelsTouchesInView = false
        twoFingerPan.delaysTouchesBegan = false
        twoFingerPan.delaysTouchesEnded = false
        twoFingerPan.delegate = self
        addGestureRecognizer(twoFingerPan)
        let slide = UIPanGestureRecognizer(target: self, action: #selector(finishSlide(_:)))
        slide.maximumNumberOfTouches = 1
        slide.allowedTouchTypes = [NSNumber(value: UITouch.TouchType.direct.rawValue)]
        slide.cancelsTouchesInView = false
        slide.delaysTouchesEnded = false
        slide.delegate = self
        addGestureRecognizer(slide)
        momentum.emit = { [weak self] v, h in
            self?.onInputEvents?([.highResScroll(deltaV: v, deltaH: h)])
        }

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

    // Three fingers belong to the computer, not to undo and paste of this phone.
    override var editingInteractionConfiguration: UIEditingInteractionConfiguration { .none }

    deinit {
        lifecycleObservers.forEach(NotificationCenter.default.removeObserver)
        stopRefreshPacemaker()
        RustCoreBridge.setVideoFrameCallback(nil, userData: nil)
        stopLongPressTimer()
        pointerTimer?.invalidate()
        cursorWatch?.stop()
    }

    private func updateRefreshPacemaker() {
        let shouldRun = window != nil && targetFps > 60 && UIApplication.shared.applicationState == .active
        if shouldRun {
            guard refreshPacemaker == nil else { return }
            let link = CADisplayLink(target: self, selector: #selector(keepHighRefreshRate(_:)))
            link.preferredFrameRateRange = CAFrameRateRange(minimum: 80, maximum: 120, preferred: 120)
            link.add(to: .main, forMode: .common)
            refreshPacemaker = link
        } else {
            stopRefreshPacemaker()
        }
    }

    private func stopRefreshPacemaker() {
        refreshPacemaker?.invalidate()
        refreshPacemaker = nil
    }

    @objc private func keepHighRefreshRate(_ link: CADisplayLink) {
        // Intentional no-op: keeps ProMotion display cadence elevated at 120 Hz while
        // AVSampleBufferDisplayLayer presents incoming 120/144 fps video frames.
        _ = link.targetTimestamp
    }

    func receiveRustVideoFrame(dataPtr: UnsafePointer<UInt8>, length: Int, flags: UInt8) {
        decoder.handleRustFrame(
            dataPtr: dataPtr,
            length: length,
            flags: flags,
            displayLayer: displayLayer
        )
    }

    /// While reconnecting, the last picture stays on screen instead of a black one.
    func resetVideoDecoder(keepPicture: Bool = false) {
        decoder.reset()
        let clear = { [displayLayer] in
            keepPicture ? displayLayer.flush() : displayLayer.flushAndRemoveImage()
        }
        if Thread.isMainThread { clear() } else { DispatchQueue.main.async(execute: clear) }
    }

    override func didMoveToWindow() {
        super.didMoveToWindow()
        updateRefreshPacemaker()
        if window == nil {
            endGlide()
            momentum.stop()
            if translator.needsReleaseTick { releaseInput() }
            dismissSwallowedTouches.removeAll()
            ignoredTouches.removeAll()
            activeTouchRefs.removeAll()
            touchIds.removeAll()
            indirectButtonMap.removeAll()
            suppressThreeFingerTap = false
            swallowingIndirectScroll = false
            stopLongPressTimer()
            cursorWatch?.stop()
            cursorWatch = nil
        } else if cursorWatch == nil {
            cursorWatch = CursorWatch { [weak self] in self?.cursorChanged() }
        }
        watchPointer()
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

    /// Cancels any tracked touches that UIKit dropped without `touchesEnded`/`touchesCancelled`
    /// (for example after an edge/system gesture, alert, or app switch) so a ghost finger can
    /// never lock the Rust touch translator out of single-finger pointer movement.
    private func pruneStaleActiveTouches(event: UIEvent?) {
        guard !touchIds.isEmpty || translator.state.fingers > 0 else { return }
        let activeInEvent = event?.allTouches
        let eventHasDirect = activeInEvent?.contains { $0.type != .indirectPointer } == true
        var stalePoints: [FdTouchPoint] = []
        var staleKeys: [ObjectIdentifier] = []
        for (key, tid) in touchIds {
            guard let touch = activeTouchRefs[key]?.value else {
                staleKeys.append(key)
                stalePoints.append(FdTouchPoint(id: tid, x: 0, y: 0, phase: UInt8(FD_TOUCH_PHASE_CANCELLED)))
                continue
            }
            let gone = touch.window !== self.window
                || touch.phase == .ended
                || touch.phase == .cancelled
                || (eventHasDirect && touch.view === self && activeInEvent?.contains(touch) == false)
            if gone {
                staleKeys.append(key)
                stalePoints.append(FdTouchPoint(id: tid, x: 0, y: 0, phase: UInt8(FD_TOUCH_PHASE_CANCELLED)))
            }
        }
        for key in staleKeys {
            touchIds.removeValue(forKey: key)
            activeTouchRefs.removeValue(forKey: key)
        }
        if !stalePoints.isEmpty {
            let nowMs = UInt64((ProcessInfo.processInfo.systemUptime * 1000.0).rounded())
            let evs = translator.process(points: stalePoints, nowMs: nowMs)
            showPad()
            dispatchTouch(evs)
        }
        // Final backstop: if UIKit reports zero active touches on us while Rust still holds
        // phantom fingers, cleanly reset the translator so pointer movement resumes at once.
        if touchIds.isEmpty && translator.state.fingers > 0 {
            let releases = translator.setMode(touchMode)
            showPad()
            dispatchTouch(releases)
        }
    }

    private var padLayout: TrackpadLayout {
        TrackpadLayout(in: bounds.size, video: streamSize, zoom: currentZoom,
                       enabled: touchMode == .trackpadRelative, landscape: landscapeControls, typing: typingView != nil)
    }

    // Keep the full input view alive across the edge of the video and pad.
    private var effectiveCanvasSize: CGSize { padLayout.viewport }

    /// Where the whole picture lies in this view, also while the overview borrows the video.
    var pictureFrame: CGRect {
        let area = effectiveCanvasSize
        let fit = fittedVideoSize(in: area)
        let size = CGSize(width: fit.width * currentZoom, height: fit.height * currentZoom)
        return CGRect(x: (area.width - size.width) / 2 + currentPan.x, y: (area.height - size.height) / 2 + currentPan.y,
                      width: size.width, height: size.height)
    }

    /// The top edge of the picture while it reaches the top of this view. Nil elsewhere, in the
    /// overview, and before iOS 17.4, which cannot hand out the shown picture.
    func topEdge() async -> PictureTop? {
        guard displayLayer.superlayer === videoBounds, let shown = TapMagnet.shownPicture(displayLayer),
              let place = PictureTop.Place(picture: pictureFrame, area: effectiveCanvasSize,
                  pixels: CGSize(width: CVPixelBufferGetWidth(shown), height: CVPixelBufferGetHeight(shown)))
        else { return nil }
        return await PictureTop.read(shown, at: place)
    }

    /// Where a display of another shape will appear after switching to it.
    func pictureFrame(for display: CGSize) -> CGRect {
        let area = effectiveCanvasSize
        guard display.width > 0, display.height > 0 else { return CGRect(origin: .zero, size: area) }
        return AVMakeRect(aspectRatio: display, insideRect: CGRect(origin: .zero, size: area))
    }

    func moveVideo(to target: UIView?) {
        endGlide()
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        displayLayer.removeFromSuperlayer()
        if let target {
            target.layer.insertSublayer(displayLayer, at: 0)
            displayLayer.setAffineTransform(.identity)
            displayLayer.frame = target.bounds
        } else {
            videoBounds.insertSublayer(displayLayer, at: 0)
            layoutDisplayLayer()
        }
        CATransaction.commit()
    }

    private func layoutDisplayLayer() {
        guard displayLayer.superlayer === videoBounds else { return }
        let eff = effectiveCanvasSize
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        videoBounds.frame = CGRect(origin: .zero, size: eff)
        displayLayer.bounds = CGRect(origin: .zero, size: fittedVideoSize(in: eff))
        displayLayer.position = CGPoint(x: eff.width * 0.5, y: eff.height * 0.5)
        applyViewportTransform()
        CATransaction.commit()
    }

    // Snapshot before UIKit begins reporting intermediate keyboard heights.
    // Always derive the crop from the full window, never from a previous crop.
    func setTypingWindow(_ size: CGSize?) {
        if let size, typingView == nil {
            let original = TrackpadLayout(in: size, video: streamSize, zoom: currentZoom,
                enabled: touchMode == .trackpadRelative, landscape: landscapeControls)
            let view = TypingViewport(zoom: focusActive ? 1 : currentZoom,
                                      pan: focusActive ? .zero : currentPan,
                                      picture: fittedVideoSize(in: original.viewport))
            relinquishFocus()
            savedForRestore = nil
            typingView = view
            typingAnchor = cursor
            anchorIsCaret = false
            watchPointer()
        } else if size == nil, let view = typingView {
            typingView = nil
            watchPointer()
            savedForRestore = view
        } else { return }
        typingLayoutChanged = true
        setNeedsLayout()
    }

    /// The computer reports the text caret while someone types. One with an older version, or with the
    /// mouse in its picture, also reports the mouse that way.
    private func watchPointer() {
        let needed = window != nil && (typingView != nil || followsPointer)
        guard needed != (pointerTimer != nil) else { return }
        RustCoreBridge.watchPointer(needed)
        pointerTimer?.invalidate()
        pointerTimer = nil
        guard needed else { return }
        reportedCaret = nil
        cursorReported = false
        let timer = Timer(timeInterval: 0.05, repeats: true) { [weak self] _ in
            MainActor.assumeIsolated { self?.readCaret() }
        }
        RunLoop.main.add(timer, forMode: .common)
        pointerTimer = timer
    }

    private func readCaret() {
        if let caret = RustCoreBridge.remotePointer()?.caret, caret != reportedCaret {
            reportedCaret = caret
            if typingView != nil {
                typingAnchor = caret
                anchorIsCaret = true
                anchorMoved = true
            }
        }
        followAnchor()
    }

    /// While typing, while enlarged for the work at hand, and on a pad whenever the picture is enlarged.
    private var followsPointer: Bool {
        typingView != nil || focusActive || (touchMode != .directTouch && currentZoom > 1.01)
    }

    /// Two fingers are placing the picture themselves. A finger on the picture must not have it move
    /// away underneath, so there it waits until the finger lifts.
    private var fingersHoldPicture: Bool { touchMode == .directTouch ? !touchIds.isEmpty : translator.state.fingers > 1 }

    /// The finger, someone at the computer or an app moved the mouse.
    private func cursorChanged() {
        let before = cursor
        cursor = RustCoreBridge.remoteCursor()
        guard cursor != before else { return }
        typingAnchor = cursor
        anchorIsCaret = false
        let mine = ProcessInfo.processInfo.systemUptime - pointerMoved < 0.3
        // Learning where the mouse is must not move a picture that someone just placed.
        let learned = !cursorReported && !mine && typingView == nil
        cursorReported = true
        if mine && pointerIsAbsolute {
            anchorMoved = typingView != nil
            return
        }
        guard !learned, AutoFocus.follows, followsPointer, !fingersHoldPicture else { return }
        let area = effectiveCanvasSize, picture = pictureFrame.size
        let pan = AutoFocus.followStyle == .always
            ? TypingViewport.carried(from: before, to: cursor, picture: picture, pan: currentPan, in: area)
            : TypingViewport.following(cursor, picture: picture, pan: currentPan, in: area, mouse: true)
        guard let pan, let event = translator.follow(to: pan) else { return }
        // The mouse arrives in leaps with the picture, a round trip after the finger.
        changeFocus(event, rate: PictureGlide.quick)
    }

    /// Keeps the caret in view, or the place of the last tap.
    private func followAnchor() {
        guard anchorMoved, typingView != nil, !fingersHoldPicture, AutoFocus.follows else { return }
        // After a tap, leave time for a second one.
        guard anchorIsCaret || ProcessInfo.processInfo.systemUptime - pointerMoved > 0.35 else { return }
        anchorMoved = false
        // Only at the edge: a line of text would slide with every letter.
        guard let pan = TypingViewport.following(typingAnchor, picture: pictureFrame.size, pan: currentPan, in: effectiveCanvasSize),
              let event = translator.pinch(scale: 1, dx: pan.x - currentPan.x, dy: pan.y - currentPan.y) else { return }
        changeFocus(event, rate: anchorIsCaret ? PictureGlide.calm : PictureGlide.quick)
    }

    private func adjustTypingView(in area: CGSize) {
        guard !applyingTypingView, area.width > 1, area.height > 1 else { return }
        let target: (zoom: CGFloat, pan: CGPoint)
        if let view = typingView {
            target = view.focused(in: area, video: streamSize, anchor: typingAnchor)
        } else if let saved = savedForRestore {
            savedForRestore = nil
            target = (saved.zoom, saved.pan)
        } else { return }
        applyingTypingView = true
        defer { applyingTypingView = false }
        if let event = translator.pinch(scale: target.zoom / currentZoom,
                                       dx: target.pan.x - currentPan.x, dy: target.pan.y - currentPan.y) {
            changeFocus(event)
        }
    }

    private func updateViewportIfNeeded() {
        let eff = effectiveCanvasSize
        guard typingLayoutChanged || eff != lastViewportViewSize || streamSize != lastViewportStreamSize else { return }
        // The keyboard and the pad take room from the picture, which then moves over. A new
        // picture or a turned device starts in place.
        if streamSize != lastViewportStreamSize { endGlide() }
        else if typingLayoutChanged || modeChanged { startGlide() }
        typingLayoutChanged = false
        modeChanged = false
        lastViewportViewSize = eff
        lastViewportStreamSize = streamSize
        translator.setViewport(viewSize: eff, streamSize: streamSize)
        // The Rust translator clamps pan when the viewport changes. Use the
        // same limits for the layer and the indirect pointer's inverse transform.
        let fit = fittedVideoSize(in: eff)
        func limit(_ picture: CGFloat, _ view: CGFloat) -> CGFloat {
            guard currentZoom > 1 else { return 0 }
            return touchMode == .fullTrackpad ? max(0, picture * currentZoom - view) / 2 : picture * currentZoom / 2
        }
        let maxPanX = limit(fit.width, eff.width)
        let maxPanY = limit(fit.height, eff.height)
        currentPan.x = min(max(currentPan.x, -maxPanX), maxPanX)
        currentPan.y = min(max(currentPan.y, -maxPanY), maxPanY)
        adjustTypingView(in: eff)
        layoutDisplayLayer()
    }

    private func fittedVideoSize(in viewport: CGSize) -> CGSize {
        let w = max(streamSize.width, 1)
        let h = max(streamSize.height, 1)
        let scale = min(viewport.width / w, viewport.height / h)
        return CGSize(width: max(w * scale, 1), height: max(h * scale, 1))
    }

    private func viewToStreamCoords(_ point: CGPoint) -> (x: Int16, y: Int16, refW: Int16, refH: Int16) {
        let eff = effectiveCanvasSize
        let sw = max(streamSize.width, 1)
        let sh = max(streamSize.height, 1)
        let fit = fittedVideoSize(in: eff)
        let fitW = fit.width
        let fitH = fit.height
        let fitX = (eff.width - fitW) * 0.5
        let fitY = (eff.height - fitH) * 0.5

        let cx = eff.width * 0.5
        let cy = eff.height * 0.5
        let zoom = max(currentZoom, 0.01)
        let ux = cx + (point.x - currentPan.x - cx) / zoom
        let uy = cy + (point.y - currentPan.y - cy) / zoom
        let u = min(max((ux - fitX) / fitW, 0), 1)
        let v = min(max((uy - fitY) / fitH, 0), 1)

        let maxRefW = min(sw, CGFloat(Int16.max))
        let maxRefH = min(sh, CGFloat(Int16.max))
        let rx = Int16(min(max((u * maxRefW).rounded(), 0), maxRefW))
        let ry = Int16(min(max((v * maxRefH).rounded(), 0), maxRefH))
        return (rx, ry, Int16(maxRefW), Int16(maxRefH))
    }

    @objc private func handleHover(_ recognizer: UIHoverGestureRecognizer) {
        guard recognizer.state == .began || recognizer.state == .changed else { return }
        let loc = recognizer.location(in: self)
        let (sx, sy, refW, refH) = viewToStreamCoords(loc)
        onInputEvents?([.mouseMoveAbs(x: sx, y: sy, refW: refW, refH: refH)])
    }

    func stopScrolling() {
        momentum.stop()
        stripVelocity.reset()
        stripBrakeVelocityY = 0
        touchScrolled = false
        pictureSlid = false
        picturePanned = false
        blockCoast = true
    }

    // Both only observe the finger speed, so neither may block the other.
    func gestureRecognizer(_ one: UIGestureRecognizer, shouldRecognizeSimultaneouslyWith other: UIGestureRecognizer) -> Bool {
        one is UIPanGestureRecognizer && other is UIPanGestureRecognizer && one.view === self && other.view === self
    }

    @objc private func finishSlide(_ pan: UIPanGestureRecognizer) {
        guard pan.state == .ended, pictureSlid, !explicitHold else { return }
        if onStrip { return }
        pictureSlid = false
        momentum.start(WheelProjection(velocity: pan.velocity(in: self),
                                       rate: ScrollSpeed.coast),
                       wheel: ScrollMomentum.wheelPerPoint(touchMode)) { [weak self] delta in
            guard let self else { return }
            dispatchEvents(translator.slidePicture(by: delta))
        }
    }

    @objc private func finishScroll(_ pan: UIPanGestureRecognizer) {
        guard pan.state == .ended, !explicitHold else { return }
        if picturePanned {
            picturePanned = false
            // Fingers that just enlarged it rarely lift together. That is no throw.
            guard ProcessInfo.processInfo.systemUptime - pinched > 0.1 else { return }
            momentum.start(WheelProjection(velocity: pan.velocity(in: self), rate: ScrollSpeed.pictureCoast), wheel: 1) { [weak self] delta in
                guard let self, let event = translator.coastPicture(by: delta) else { return }
                dispatchEvents([event])
            }
            return
        }
        guard touchScrolled, !pictureSlid, !blockCoast else { return }
        touchScrolled = false
        momentum.start(WheelProjection(velocity: pan.velocity(in: self), rate: ScrollSpeed.coast),
                       wheel: ScrollMomentum.wheelPerPoint(touchMode))
    }

    @objc private func handleIndirectScroll(_ recognizer: UIPanGestureRecognizer) {
        momentum.stop()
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

        let sensitivity = ScrollMomentum.hardwareWheelPerPoint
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
        clickHaptic.impactOccurred()
        onThreeFingerTap?()
    }

    /// Glass has no button to feel, so a finger that clicks gets a light tap back, and so do the swipes
    /// that arrive as keys. A real mouse has its own click and does not pass through here.
    private func dispatchTouch(_ events: [DecodedInputEvent]) {
        var felt = false
        for event in events {
            switch event {
            case .mouseButton(pressed: true, button: 1 ... 3): felt = true
            case .keyboard(_, down: true, _):
                felt = true
                suppressThreeFingerTap = true
            default: break
            }
        }
        if felt {
            clickHaptic.impactOccurred()
            clickHaptic.prepare()
        }
        byFingers = true
        dispatchEvents(events)
        byFingers = false
    }

    /// Lights up what the fingers use, once the translator has seen them, and triggers a tactile
    /// pulse at the exact moment double-tap-and-hold engages left-button drag in trackpad modes.
    private func showPad() {
        let state = translator.state
        var light = state.light
        if state.dragging && !dragEngaged && touchMode != .directTouch {
            dragHaptic.impactOccurred()
            dragHaptic.prepare()
        }
        dragEngaged = state.dragging
        // A tap at the edge of the full-screen trackpad is a click. It scrolls only when the finger moves.
        if touchMode == .fullTrackpad, !pictureSlid { light.remove(.strip) }
        padLight = light
        if light.contains(.strip) {
            onStripY?(lastFinger.y)
        }
    }

    private func startLongPressTimerIfNeeded() {
        guard longPressTimer == nil else { return }
        longPressTimer = Timer.scheduledTimer(withTimeInterval: 0.016, repeats: true) { [weak self] _ in
            guard let self else { return }
            if self.touchIds.isEmpty && !self.translator.needsReleaseTick {
                self.stopLongPressTimer()
                return
            }
            let nowMs = UInt64(ProcessInfo.processInfo.systemUptime * 1000)
            let evs = self.translator.tickLongPress(nowMs: nowMs)
            self.showPad()
            self.dispatchTouch(evs)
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
        // A new connection has to be asked again.
        if pointerTimer != nil { RustCoreBridge.watchPointer(true) }
        stopScrolling()
        stoppingTouch = nil
        heldButtons.removeAll()
        dragEngaged = false
        endFocus()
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
        showPad()
        releases += Set(indirectButtonMap.values).map { .mouseButton(pressed: false, button: $0) }
        indirectButtonMap.removeAll()
        indirectScrollAccumV = 0
        indirectScrollAccumH = 0
        let scrollState = indirectScrollRecognizer?.state
        swallowingIndirectScroll = (scrollState == .began || scrollState == .changed)
        selection = SelectionGuess()
        dispatchEvents(releases)
        selection = SelectionGuess()
    }

    /// VoiceOver has no finger to rest on a mouse key. Some programs look at the button only once per picture.
    func click(_ button: UInt8) {
        stopScrolling()
        dispatchEvents([.mouseButton(pressed: true, button: button)])
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.05) { [weak self] in
            self?.dispatchEvents([.mouseButton(pressed: false, button: button)])
        }
    }

    // Track source coordinates so a resize or a previous pan cannot be
    // applied twice. Relative trackpads supply deltas, not host cursor positions.
    func trackActivity(_ events: [DecodedInputEvent]) {
        var active = false
        var touched: CGPoint?
        var moved = false
        var keys = false
        for event in events {
            switch event {
            case let .mouseMoveAbs(x, y, w, h):
                active = true
                touched = CGPoint(x: CGFloat(x) / CGFloat(max(1, w)), y: CGFloat(y) / CGFloat(max(1, h)))
                moved = true
            case .mouseMoveRel:
                active = true
                touched = nil
                moved = true
            case let .mouseButton(pressed, button):
                if pressed { heldButtons.insert(button) } else { heldButtons.remove(button) }
                active = true
            // A swipe that shows all windows arrives as keys, but nobody is typing.
            case .keyboard(_, true, _) where !byFingers:
                active = true
                keys = true
            case .highResScroll: active = true
            default: break
            }
        }
        if moved {
            pointerMoved = ProcessInfo.processInfo.systemUptime
            pointerIsAbsolute = touched != nil
        }
        if active { focusActivity(at: touched, typing: keys) }
    }

    /// `touched` is where a finger or a real mouse is, as a fraction of the desktop.
    func focusActivity(at touched: CGPoint? = nil, typing: Bool = false) {
        guard typingView == nil, let scale = focusScale, currentZoom == 1 || focusActive else { return }
        guard heldButtons.isEmpty, indirectButtonMap.isEmpty, translator.state.fingers < 2 else { return }
        if !focusActive {
            let area = effectiveCanvasSize, fit = fittedVideoSize(in: area)
            let picture = CGSize(width: fit.width * scale, height: fit.height * scale)
            // A finger or a real mouse keeps the place that it is on.
            let event = touched.map { at in
                translator.pinch(scale: scale / currentZoom, dx: (0.5 - at.x) * fit.width * (scale - 1) - currentPan.x,
                                 dy: (0.5 - at.y) * fit.height * (scale - 1) - currentPan.y)
            } ?? translator.pinch(scale: scale / currentZoom, dx: 0, dy: 0).flatMap { _ in
                translator.follow(to: AutoFocus.followStyle == .always
                    ? TypingViewport.home(cursor, picture: picture, in: area)
                    : TypingViewport.centered(on: cursor, picture: picture, in: area, mouse: true))
            }
            if let event {
                focusActive = true
                anchorMoved = false
                changeFocus(event)
                watchPointer()
            }
        }
        let deadline = Date(timeIntervalSinceNow: typing ? AutoFocus.typingDelay : AutoFocus.delay)
        if let focusTimer {
            focusTimer.fireDate = deadline
        } else {
            let timer = Timer(fire: deadline, interval: 0, repeats: false) { [weak self] _ in
                MainActor.assumeIsolated {
                    guard let self else { return }
                    self.focusTimer = nil
                    if !self.touchIds.isEmpty || !self.indirectButtonMap.isEmpty || !self.heldButtons.isEmpty {
                        return
                    }
                    self.endFocus()
                }
            }
            RunLoop.main.add(timer, forMode: .common)
            focusTimer = timer
        }
    }

    /// Without a rate the picture is there at once.
    private func changeFocus(_ event: DecodedInputEvent, rate: CGFloat? = PictureGlide.calm) {
        changingFocus = true
        if let rate { glideTo(event, rate: rate) } else { dispatchEvents([event]) }
        changingFocus = false
    }

    /// Every change of the view that is not under a finger goes this way.
    private func glideTo(_ event: DecodedInputEvent, rate: CGFloat = PictureGlide.calm) {
        startGlide()
        glide?.rate = rate
        gliding = true
        dispatchEvents([event])
        gliding = false
    }

    private func startGlide() {
        guard glide == nil, displayLayer.superlayer === videoBounds, shownFrame.width > 1,
              window != nil, !UIAccessibility.isReduceMotionEnabled else { return }
        glide = PictureGlide(from: shownFrame)
        glideTime = CACurrentMediaTime()
        let link = CADisplayLink(target: self, selector: #selector(stepGlide(_:)))
        link.preferredFrameRateRange = CAFrameRateRange(minimum: 60, maximum: 120, preferred: 120)
        link.add(to: .main, forMode: .common)
        glideLink = link
    }

    private func endGlide() {
        glideLink?.invalidate()
        glideLink = nil
        glide = nil
    }

    @objc private func stepGlide(_ link: CADisplayLink) {
        let seconds = link.targetTimestamp - glideTime
        glideTime = link.targetTimestamp
        if glide?.advance(to: pictureFrame, seconds: seconds) != true { endGlide() }
        applyViewportTransform()
    }

    private func relinquishFocus() {
        focusTimer?.invalidate()
        focusTimer = nil
        focusActive = false
        watchPointer()
    }

    private func endFocus() {
        guard focusActive else { return }
        if let event = translator.resetZoom() { changeFocus(event) }
        focusTimer?.invalidate()
        focusTimer = nil
        focusActive = false
        watchPointer()
    }

    func fillVideoArea() {
        stopScrolling()
        let area = padLayout.maximumViewport
        let fit = fittedVideoSize(in: area)
        let fill = max(area.width / fit.width, area.height / fit.height)
        if let event = translator.pinch(scale: fill / currentZoom, dx: -currentPan.x, dy: -currentPan.y) { glideTo(event) }
    }

    /// Keeps the middle of the picture in place.
    func setZoom(_ zoom: CGFloat) {
        stopScrolling()
        relinquishFocus()
        guard zoom > 1.01 else { return resetZoom() }
        let ratio = zoom / currentZoom
        if let event = translator.pinch(scale: ratio, dx: currentPan.x * (ratio - 1), dy: currentPan.y * (ratio - 1)) { glideTo(event) }
    }

    func resetZoom() {
        stopScrolling()
        if let ev = translator.resetZoom() { glideTo(ev) }
    }

    private func applyViewportTransform() {
        guard displayLayer.superlayer === videoBounds else { return }
        let frame = glide?.shown ?? pictureFrame
        let fit = displayLayer.bounds.size
        guard fit.width > 0, fit.height > 0 else { return }
        shownFrame = frame
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        displayLayer.setAffineTransform(CGAffineTransform(translationX: frame.midX - displayLayer.position.x,
                                                          y: frame.midY - displayLayer.position.y)
            .scaledBy(x: frame.width / fit.width, y: frame.height / fit.height))
        CATransaction.commit()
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

    private func place(of touch: UITouch, at point: CGPoint) -> PadPlace? {
        // In landscape the left bezel click zone and right scroll bezel lie beside this view.
        if let relay = touch.view as? TouchRelayView { return relay.padPlace }
        return touch.view === self ? padLayout.place(at: point, in: bounds.size) : .sideLeftKey
    }

    private func handleDirectTouches(_ touches: [UITouch], phase: UInt8, event: UIEvent?) {
        guard !touches.isEmpty else { return }
        func ms(_ t: TimeInterval) -> UInt64 { UInt64((t * 1000.0).rounded()) }
        // Use the hardware sample time. A busy main queue can deliver
        // several events together even when the finger moved steadily.
        let nowMs = ms(touches.map(\.timestamp).max() ?? ProcessInfo.processInfo.systemUptime)
        var pts: [FdTouchPoint] = []
        pts.reserveCapacity(touches.count)
        for t in touches {
            let loc = t.location(in: self)
            lastFinger = loc
            let tid = id(for: t)
            if phase == UInt8(FD_TOUCH_PHASE_BEGAN), let place = place(of: t, at: loc) {
                translator.land(tid, on: place)
                if place == .strip {
                    let fromBezel = (t.view as? TouchRelayView)?.padPlace == .strip
                    stripFromBezel = fromBezel
                    onStripSource?(fromBezel)
                }
            }
            pts.append(FdTouchPoint(id: tid, x: Float(loc.x), y: Float(loc.y), phase: phase))
            if phase == UInt8(FD_TOUCH_PHASE_ENDED) || phase == UInt8(FD_TOUCH_PHASE_CANCELLED) {
                let key = ObjectIdentifier(t)
                touchIds.removeValue(forKey: key)
                activeTouchRefs.removeValue(forKey: key)
            }
        }
        if phase == UInt8(FD_TOUCH_PHASE_BEGAN) {
            if touchIds.count == touches.count {
                // The mouse keys below the pad end its surface early.
                let pad = padLayout
                var inputSize = bounds.size
                if pad.bottom > 0 {
                    inputSize.height -= pad.keys
                }
                if touchMode == .fullTrackpad && externalScrollBezelWidth > 0 {
                    inputSize.width += externalScrollBezelWidth
                }
                blockCoast = false
                picturePanned = false
                touchScrolled = false
                pictureSlid = false
                onStrip = false
                translator.configureGesture(hold: touchDefaults.minimumPressDuration,
                    slop: touchDefaults.allowableMovement,
                    edge: max(touchDefaults.allowableMovement * 2, safeAreaInsets.left,
                              safeAreaInsets.right, safeAreaInsets.bottom),
                    wheel: ScrollMomentum.wheelPerPoint(touchMode),
                    displayScale: traitCollection.displayScale, inputSize: inputSize)
                translator.setPointerSpeed(PointerSpeed.value)
            } else if touchIds.count > 2 {
                if explicitHold || heldButtons.contains(1) { suppressThreeFingerTap = true }
                blockCoast = true
                picturePanned = false
            }
        }
        if phase == UInt8(FD_TOUCH_PHASE_ENDED), touches.count == 1, touchIds.isEmpty, TapMagnet.enabled {
            translator.aimTap(at: touches[0].location(in: self)) { TapMagnet.shownPicture(displayLayer) }
        }
        let wasOnStrip = onStrip
        let hadSlid = pictureSlid
        var events: [DecodedInputEvent]
        if phase == UInt8(FD_TOUCH_PHASE_MOVED),
           touches.count == 1,
           touchIds.count == 1,
           let coalesced = event?.coalescedTouches(for: touches[0]),
           coalesced.count > 1 {
            let tid = id(for: touches[0])
            let trackStrip = onStrip || translator.state.light.contains(.strip)
            if trackStrip { stoppingTouch = nil }
            events = []
            for sample in coalesced {
                let loc = sample.location(in: self)
                lastFinger = loc
                if trackStrip {
                    stripVelocity.add(y: loc.y, time: sample.timestamp)
                }
                events.append(contentsOf: translator.process(
                    points: [FdTouchPoint(id: tid, x: Float(loc.x), y: Float(loc.y), phase: phase)],
                    nowMs: ms(sample.timestamp)
                ))
            }
        } else {
            if phase == UInt8(FD_TOUCH_PHASE_MOVED),
               touches.count == 1,
               touchIds.count == 1,
               onStrip || translator.state.light.contains(.strip) {
                stoppingTouch = nil
                stripVelocity.add(y: touches[0].location(in: self).y, time: touches[0].timestamp)
            }
            events = translator.process(points: pts, nowMs: nowMs)
        }
        let state = translator.state
        if phase == UInt8(FD_TOUCH_PHASE_BEGAN) {
            if touchIds.count == 1 && state.light.contains(.strip) {
                onStrip = true
                stripVelocity.begin(y: touches[0].location(in: self).y, time: touches[0].timestamp)
            } else if touchIds.count > 1 {
                stripVelocity.reset()
                stripBrakeVelocityY = 0
            }
        }
        // Every other one-finger gesture sends pointer or button events.
        let oneFinger = state.fingers == 1
        for event in events {
            switch event {
            case .highResScroll where oneFinger, .viewportChanged where oneFinger:
                stoppingTouch = nil
                pictureSlid = true
                onStrip = onStrip || state.light.contains(.strip)
            case .highResScroll:
                stoppingTouch = nil
                touchScrolled = true
            case let .viewportChanged(zoom, _, _):
                stoppingTouch = nil
                blockCoast = true
                picturePanned = state.fingers == 2
                if abs(CGFloat(zoom) - currentZoom) > 0.002 { pinched = ProcessInfo.processInfo.systemUptime }
            default: break
            }
        }
        showPad()
        if touchIds.isEmpty && !translator.needsReleaseTick {
            stopLongPressTimer()
            if focusActive && focusTimer == nil { focusActivity() }
        } else {
            startLongPressTimerIfNeeded()
        }
        dispatchTouch(events)
        if phase == UInt8(FD_TOUCH_PHASE_ENDED) && wasOnStrip && touchIds.isEmpty {
            if hadSlid && !explicitHold {
                var vy = stripVelocity.velocityY(endTime: touches[0].timestamp)
                if vy != 0 {
                    if ProcessInfo.processInfo.systemUptime - stripBrakeTime < 0.22 && stripBrakeVelocityY * vy > 0 {
                        vy = min(max(vy + stripBrakeVelocityY * 0.65, -6500), 6500)
                    }
                    let stripMult: CGFloat = touchMode == .fullTrackpad ? 1 : ScrollSpeed.strip
                    momentum.start(
                        WheelProjection(velocity: CGPoint(x: 0, y: vy), rate: ScrollSpeed.coast),
                        wheel: ScrollMomentum.wheelPerPoint(touchMode) * stripMult
                    )
                }
            }
            onStrip = false
            pictureSlid = false
            stripBrakeVelocityY = 0
            stripVelocity.reset()
        } else if phase == UInt8(FD_TOUCH_PHASE_CANCELLED) {
            stripVelocity.reset()
            stripBrakeVelocityY = 0
            if touchIds.isEmpty {
                onStrip = false
                pictureSlid = false
            }
        }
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
            handleDirectTouches(directTouches, phase: phase, event: event)
        }
    }

    private func dispatchEvents(_ events: [DecodedInputEvent]) {
        guard !events.isEmpty else { return }
        var forwarded: [DecodedInputEvent] = []
        for ev in events {
            if case .viewportChanged(let zoom, let panX, let panY) = ev {
                if !changingFocus { relinquishFocus() }
                let changed = currentZoom != CGFloat(zoom)
                let before = pictureFrame
                currentZoom = CGFloat(zoom)
                currentPan = CGPoint(x: CGFloat(panX), y: CGFloat(panY))
                // Under a finger the picture moves at once, even while it still glides.
                if !gliding { glide?.shift(from: before, to: pictureFrame) }
                applyViewportTransform()
                if changed {
                    watchPointer()
                    updateViewportIfNeeded()
                    if applyingTypingView {
                        DispatchQueue.main.async { [weak self] in
                            if let self { self.onZoomChanged?(self.currentZoom) }
                        }
                    } else {
                        onZoomChanged?(currentZoom)
                    }
                }
            } else {
                forwarded.append(ev)
            }
        }
        if !forwarded.isEmpty {
            onInputEvents?(forwarded)
            if selection.ended(after: forwarded, now: ProcessInfo.processInfo.systemUptime) {
                // A pad does not show where the pointer is, so the button stays near the picture's lower edge.
                let picture = effectiveCanvasSize
                let onPicture = touchMode != .fullTrackpad && lastFinger.x < picture.width && lastFinger.y < picture.height
                onSelected?(onPicture ? lastFinger : CGPoint(x: picture.width / 2, y: picture.height))
            }
        }
    }

    override func touchesBegan(_ touches: Set<UITouch>, with event: UIEvent?) {
        stoppingTouch = nil
        dragHaptic.prepare()
        if momentum.active {
            stripBrakeVelocityY = momentum.activeVelocity.y
            stripBrakeTime = ProcessInfo.processInfo.systemUptime
            momentum.stop()
            if touches.count == 1, let touch = touches.first, touch.type == .direct {
                stoppingTouch = ObjectIdentifier(touch)
            }
        }
        if !touchIds.isEmpty { stoppingTouch = nil }
        pruneSwallowedTouches(event: event)
        pruneStaleActiveTouches(event: event)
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
        clickHaptic.prepare()
        routeTouches(touches, phase: UInt8(FD_TOUCH_PHASE_BEGAN), event: event)
    }

    override func touchesMoved(_ touches: Set<UITouch>, with event: UIEvent?) {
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
        // A touch that only brakes the coast must not click a remote control.
        let brake = active.contains { ObjectIdentifier($0) == stoppingTouch }
        if brake { stoppingTouch = nil }
        routeTouches(active, phase: UInt8(brake ? FD_TOUCH_PHASE_CANCELLED : FD_TOUCH_PHASE_ENDED), event: event)
    }

    override func touchesCancelled(_ touches: Set<UITouch>, with event: UIEvent?) {
        stoppingTouch = nil
        stopScrolling()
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

/// The computer does not report selections. Watches the left button for a drag or a double-click.
struct SelectionGuess {
    private var down = false
    private var travel: CGFloat = 0
    private var last: CGPoint?
    private var pressedAt: TimeInterval = -1
    private var second = false

    mutating func ended(after events: [DecodedInputEvent], now: TimeInterval) -> Bool {
        var result = false
        for event in events {
            switch event {
            case .mouseButton(true, 1):
                second = pressedAt >= 0 && now - pressedAt < 0.5
                pressedAt = now
                down = true
                travel = 0
            case .mouseButton(false, 1) where down:
                down = false
                if travel > 24 || second { result = true }
                if travel > 24 { pressedAt = -1 }
            case let .mouseMoveAbs(x, y, _, _):
                let point = CGPoint(x: CGFloat(x), y: CGFloat(y))
                if down, let last { travel += hypot(point.x - last.x, point.y - last.y) }
                last = point
            case let .mouseMoveRel(dx, dy) where down: travel += hypot(CGFloat(dx), CGFloat(dy))
            case .mouseButton: pressedAt = -1
            default: break
            }
        }
        return result
    }
}

struct MetalVideoCanvas: UIViewRepresentable {
    var landscape: Bool
    var typingWindow: CGSize?
    var touchMode: TouchControlMode
    var streamSize: CGSize
    var externalScrollBezelWidth: CGFloat = 0
    var backdrop: StreamBackdrop = .gray
    var targetFps: Int = 60
    var remoteMac: Bool
    var focusScale: Double?
    var onInputEvents: ([DecodedInputEvent]) -> Void
    var onZoomChanged: (CGFloat) -> Void
    var onThreeFingerTap: (() -> Void)? = nil
    var onPadLight: ((PadLight) -> Void)? = nil
    var onStripY: ((CGFloat?) -> Void)? = nil
    var onStripSource: ((Bool) -> Void)? = nil
    var dismissOverlayMenuIfOpen: (() -> Bool)? = nil
    var onSelected: ((CGPoint) -> Void)? = nil
    var onViewCreated: ((VideoCanvasUIView) -> Void)? = nil

    func makeUIView(context: Context) -> VideoCanvasUIView {
        let v = VideoCanvasUIView(frame: .zero)
        v.landscapeControls = landscape
        v.touchMode = touchMode
        v.streamSize = streamSize
        v.externalScrollBezelWidth = externalScrollBezelWidth
        v.backdrop = backdrop
        v.targetFps = targetFps
        v.focusScale = focusScale
        v.setTypingWindow(typingWindow)
        v.onInputEvents = onInputEvents
        v.onZoomChanged = onZoomChanged
        v.onThreeFingerTap = onThreeFingerTap
        v.onPadLight = onPadLight
        v.onStripY = onStripY
        v.onStripSource = onStripSource
        v.remoteMac = remoteMac
        v.dismissOverlayMenuIfOpen = dismissOverlayMenuIfOpen
        v.onSelected = onSelected
        onViewCreated?(v)
        return v
    }

    func updateUIView(_ uiView: VideoCanvasUIView, context: Context) {
        uiView.landscapeControls = landscape
        uiView.touchMode = touchMode
        uiView.streamSize = streamSize
        uiView.externalScrollBezelWidth = externalScrollBezelWidth
        uiView.backdrop = backdrop
        uiView.targetFps = targetFps
        uiView.focusScale = focusScale
        uiView.setTypingWindow(typingWindow)
        uiView.onInputEvents = onInputEvents
        uiView.onZoomChanged = onZoomChanged
        uiView.onThreeFingerTap = onThreeFingerTap
        uiView.onPadLight = onPadLight
        uiView.onStripY = onStripY
        uiView.onStripSource = onStripSource
        uiView.remoteMac = remoteMac
        uiView.dismissOverlayMenuIfOpen = dismissOverlayMenuIfOpen
        uiView.onSelected = onSelected
    }
}
