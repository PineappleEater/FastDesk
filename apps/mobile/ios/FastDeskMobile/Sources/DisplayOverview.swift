import AVFoundation
import CoreImage
import SwiftUI
import UIKit

/// Caches downscaled last-known frames per display within a single stream generation so reopening
/// All Displays shows instant previews instead of flashing a "Connecting…" placeholder.
@MainActor
final class OverviewSnapshotCache {
    static let shared = OverviewSnapshotCache()
    private nonisolated static let context = CIContext(options: [.workingColorSpace: NSNull(), .cacheIntermediates: false])
    private nonisolated static let queue = DispatchQueue(label: "fastdesk.overview.snapshot", qos: .utility)

    private final class SendableBuffer: @unchecked Sendable {
        let value: CVPixelBuffer
        init(_ value: CVPixelBuffer) { self.value = value }
    }

    private var generation: UInt64 = 0
    private var images: [String: UIImage] = [:]

    func image(generation: UInt64, id: String) -> UIImage? {
        guard generation != 0, self.generation == generation else { return nil }
        return images[id]
    }

    func store(_ image: UIImage, generation: UInt64, id: String) {
        guard generation != 0, !id.isEmpty else { return }
        if self.generation != generation {
            self.generation = generation
            images.removeAll()
        }
        images[id] = image
    }

    nonisolated static func captureAsync(layer: AVSampleBufferDisplayLayer, generation: UInt64, id: String) {
        guard generation != 0, !id.isEmpty, let raw = TapMagnet.shownPicture(layer) else { return }
        let box = SendableBuffer(raw)
        queue.async {
            let ci = CIImage(cvPixelBuffer: box.value)
            let extent = ci.extent
            guard extent.width > 0, extent.height > 0 else { return }
            let maxEdge: CGFloat = 960
            let scale = min(1, maxEdge / max(extent.width, extent.height))
            let scaled = scale < 1 ? ci.transformed(by: CGAffineTransform(scaleX: scale, y: scale)) : ci
            guard let cg = context.createCGImage(scaled, from: scaled.extent) else { return }
            let image = UIImage(cgImage: cg)
            Task { @MainActor in
                OverviewSnapshotCache.shared.store(image, generation: generation, id: id)
            }
        }
    }
}

extension CoreDisplaysSnapshotModel {
    var visibleDisplays: [RemoteDisplayInfo] {
        (displays ?? []).filter { $0.isEnabled && !$0.id.isEmpty && $0.width > 0 && $0.height > 0 }
    }
}

/// Moves between one display and the board of all displays. The picture on screen shrinks into
/// its place on the board, and the chosen one grows back out of it.
@MainActor
final class OverviewStage: ObservableObject {
    /// The background and the title. The pictures are moved by the board itself.
    @Published fileprivate(set) var open = false
    @Published fileprivate(set) var leaving = false
    fileprivate weak var board: BoardView?

    /// `display` grows to full size, or the one on screen when nil.
    func close(on display: String? = nil) async {
        guard !leaving else { return }
        leaving = true
        withAnimation(.easeOut(duration: BoardView.duration)) { open = false }
        await board?.leave(on: display)
    }

    /// Hands the picture back and takes the board away.
    func finish() async {
        board?.release()
        await board?.fade()
    }
}

struct DisplayOverview: View {
    let snapshot: CoreDisplaysSnapshotModel
    let generation: UInt64
    let canvas: VideoCanvasUIView
    let size: CGSize
    let edges: EdgeInsets
    let landscape: Bool
    let closeHotspot: CGRect?
    @ObservedObject var stage: OverviewStage
    let dismiss: () -> Void
    let select: (RemoteDisplayInfo) -> Void
    @State private var reset = 0

    var body: some View {
        let closeLayout = DisplayOverviewCloseLayout(
            in: size,
            trailingEdge: edges.trailing,
            landscape: landscape,
            allDisplays: closeHotspot
        )
        ZStack(alignment: .topLeading) {
            VStack(spacing: 0) {
                HStack(spacing: 12) {
                    Text(mobileActionLabel("全部显示器", "All displays")).font(.headline).lineLimit(1)
                    Spacer()
                    Button { reset &+= 1 } label: {
                        Image(systemName: "arrow.down.right.and.arrow.up.left").frame(width: 44, height: 44)
                    }
                    .accessibilityLabel(mobileActionLabel("显示完整画面", "Show the whole picture"))
                    .accessibilityIdentifier("overview.fit")
                    Image(systemName: "xmark")
                        .frame(width: 44, height: 44)
                        .allowsHitTesting(false)
                        .accessibilityHidden(true)
                }
                .padding(.leading, max(18, edges.leading))
                .padding(.trailing, max(8, edges.trailing))
                .buttonStyle(.plain)
                .opacity(stage.open ? 1 : 0)
                DisplayBoard(snapshot: snapshot, generation: generation, canvas: canvas, stage: stage, reset: reset, select: select)
                    .padding(.horizontal, max(8, edges.leading))
                    .padding(.bottom, max(8, edges.bottom))
            }
            .background(Color(uiColor: .systemBackground).ignoresSafeArea().opacity(stage.open ? 1 : 0))

            Button(action: dismiss) {
                Color.clear
                    .frame(width: closeLayout.closeHitRect.width, height: closeLayout.closeHitRect.height)
                    .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .offset(x: closeLayout.closeHitRect.minX, y: closeLayout.closeHitRect.minY)
            .accessibilityLabel(mobileActionLabel("关闭", "Close"))
            .accessibilityIdentifier("overview.close")

            if let spot = closeLayout.hotspotHitRect {
                Button(action: dismiss) {
                    Color.clear
                        .frame(width: spot.width, height: spot.height)
                        .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .offset(x: spot.minX, y: spot.minY)
                .accessibilityLabel(mobileActionLabel("关闭", "Close"))
                .accessibilityHidden(spot.intersects(closeLayout.closeHitRect))
                .accessibilityIdentifier("overview.close.hotspot")
            }
        }
        .frame(width: size.width, height: size.height, alignment: .topLeading)
        .allowsHitTesting(!stage.leaving)
        .onAppear {
            stage.leaving = false
            withAnimation(.easeOut(duration: BoardView.duration)) { stage.open = true }
        }
        .onDisappear {
            stage.open = false
            stage.leaving = false
        }
    }
}

private struct DisplayBoard: UIViewRepresentable {
    let snapshot: CoreDisplaysSnapshotModel
    let generation: UInt64
    let canvas: VideoCanvasUIView
    let stage: OverviewStage
    let reset: Int
    let select: (RemoteDisplayInfo) -> Void

    func makeUIView(context: Context) -> BoardView {
        let view = BoardView(snapshot: snapshot, generation: generation, canvas: canvas, select: select)
        stage.board = view
        return view
    }

    func updateUIView(_ view: BoardView, context: Context) {
        if view.reset != reset {
            view.reset = reset
            view.fit()
        }
    }

    static func dismantleUIView(_ view: BoardView, coordinator: ()) { view.stop() }
}

/// SwiftUI owns the frame of this view, so the animated transform is on the scroll view inside.
private final class BoardView: UIView {
    static let duration: TimeInterval = 0.28
    private static let leaveDuration: TimeInterval = 0.24
    private let scroll: BoardScrollView
    private weak var canvas: VideoCanvasUIView?
    private var entered = false
    private var still: Bool { UIAccessibility.isReduceMotionEnabled }
    var reset = 0

    init(snapshot: CoreDisplaysSnapshotModel, generation: UInt64,
         canvas: VideoCanvasUIView, select: @escaping (RemoteDisplayInfo) -> Void) {
        self.canvas = canvas
        scroll = BoardScrollView(snapshot: snapshot, generation: generation, canvas: canvas, select: select)
        super.init(frame: .zero)
        addSubview(scroll)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError() }

    override func layoutSubviews() {
        super.layoutSubviews()
        scroll.bounds.size = bounds.size
        scroll.center = CGPoint(x: bounds.midX, y: bounds.midY)
        guard !entered, window != nil, !bounds.isEmpty else { return }
        entered = true
        scroll.layoutIfNeeded()
        enter()
    }

    private func enter() {
        scroll.dim(true)
        if still { scroll.alpha = 0 } else if let canvas { scroll.transform = transform(for: nil, to: canvas.pictureFrame) }
        scroll.clipsToBounds = false
        animate { [scroll] in
            scroll.transform = .identity
            scroll.alpha = 1
            scroll.dim(false)
        } done: { [scroll] in scroll.clipsToBounds = true }
    }

    func leave(on display: String?) async {
        let target = display.flatMap(scroll.size(of:)).map { canvas?.pictureFrame(for: $0) } ?? canvas?.pictureFrame
        scroll.clipsToBounds = false
        scroll.isScrollEnabled = false
        await withCheckedContinuation { (done: CheckedContinuation<Void, Never>) in
            animate(duration: Self.leaveDuration) { [self] in
                scroll.dim(true, except: display)
                if still { scroll.alpha = display == nil ? 0 : 1 } else if let target { scroll.transform = transform(for: display, to: target) }
            } done: { done.resume() }
        }
    }

    func fade() async {
        await withCheckedContinuation { (done: CheckedContinuation<Void, Never>) in
            UIView.animate(withDuration: 0.12) { self.alpha = 0 } completion: { _ in done.resume() }
        }
    }

    private func animate(duration: TimeInterval = BoardView.duration, _ change: @escaping () -> Void, done: @escaping () -> Void) {
        UIView.animate(withDuration: still ? 0.16 : duration, delay: 0, usingSpringWithDamping: still ? 1 : 0.92,
                       initialSpringVelocity: 0, options: [.beginFromCurrentState, .allowUserInteraction],
                       animations: change) { _ in done() }
    }

    /// Puts a tile exactly over a rectangle of the canvas.
    private func transform(for display: String?, to target: CGRect) -> CGAffineTransform {
        guard let canvas, let tile = scroll.frame(of: display, in: self), tile.width > 0 else { return .identity }
        let goal = convert(target, from: canvas)
        let scale = goal.width / tile.width
        let center = scroll.center
        return CGAffineTransform(translationX: goal.midX - center.x - scale * (tile.midX - center.x),
                                 y: goal.midY - center.y - scale * (tile.midY - center.y)).scaledBy(x: scale, y: scale)
    }

    func fit() { scroll.fit() }
    func release() { scroll.release() }
    func stop() { scroll.stop() }
}

private final class BoardScrollView: UIScrollView, UIScrollViewDelegate {
    private let board = UIView()
    private weak var original: VideoCanvasUIView?
    private var feeds: [MonitorVideo] = []
    private var lastSize: CGSize = .zero
    private var active = ""
    private var tiles: [String: UIButton] = [:]
    private var inners: [String: UIView] = [:]
    private var innerCornerRadii: [String: CGFloat] = [:]
    private var displayPixelSizes: [String: CGSize] = [:]
    /// Names and outlines, which only belong to the board.
    private var labels: [String: [UIView]] = [:]

    init(snapshot: CoreDisplaysSnapshotModel, generation: UInt64,
         canvas: VideoCanvasUIView, select: @escaping (RemoteDisplayInfo) -> Void) {
        super.init(frame: .zero)
        let displays = snapshot.visibleDisplays
        let placement = DisplayBoardLayout.resolve(displays.map {
            DisplayRectInput(
                id: $0.id,
                left: CGFloat($0.left),
                top: CGFloat($0.top),
                width: CGFloat($0.width),
                height: CGFloat($0.height),
                boundsWidth: CGFloat($0.bounds_width ?? 0),
                boundsHeight: CGFloat($0.bounds_height ?? 0)
            )
        })
        let desktop = placement.desktop
        guard !desktop.isEmpty else { return }
        contentInsetAdjustmentBehavior = .never
        panGestureRecognizer.minimumNumberOfTouches = 2
        // A pinch can start on two different screens. Arbitrate taps once for
        // the whole board before an individual tile can select a monitor.
        let tap = UITapGestureRecognizer(target: self, action: #selector(selectTile(_:)))
        tap.require(toFail: panGestureRecognizer)
        if let pinch = pinchGestureRecognizer { tap.require(toFail: pinch) }
        addGestureRecognizer(tap)
        showsHorizontalScrollIndicator = false
        showsVerticalScrollIndicator = false
        delegate = self
        board.frame = CGRect(origin: .zero, size: desktop.size)
        addSubview(board)
        contentSize = desktop.size
        let visualGap = max(2, min(desktop.width, desktop.height) * 0.004)
        if let activeId = snapshot.active_display_id {
            OverviewSnapshotCache.captureAsync(layer: canvas.displayLayer, generation: generation, id: activeId)
        }
        for display in displays {
            guard let rect = placement.rects[display.id] else { continue }
            let active = display.id == snapshot.active_display_id
            let tile = UIButton(frame: rect.offsetBy(dx: -desktop.minX, dy: -desktop.minY))
            tile.isUserInteractionEnabled = false
            tile.backgroundColor = .clear
            tile.clipsToBounds = false
            let name = display.name.isEmpty ? display.id : display.name
            tile.isAccessibilityElement = true
            tile.accessibilityTraits = active ? [.button, .selected] : .button
            tile.accessibilityIdentifier = "monitor." + display.id
            tile.accessibilityLabel = name
            tile.addAction(UIAction { _ in select(display) }, for: .primaryActionTriggered)
            board.addSubview(tile)
            let insetX = visualGap
            let insetY = visualGap * (tile.bounds.height / max(1, tile.bounds.width))
            let innerRect = tile.bounds.insetBy(dx: insetX, dy: insetY)
            let inner = UIView(frame: innerRect.width > 8 && innerRect.height > 8 ? innerRect : tile.bounds)
            inner.isUserInteractionEnabled = false
            inner.backgroundColor = .secondarySystemBackground
            inner.clipsToBounds = true
            let radius = min(inner.bounds.width, inner.bounds.height) * 0.015
            inner.layer.cornerRadius = radius
            tile.addSubview(inner)
            if active {
                original = canvas
                canvas.moveVideo(to: inner)
            } else {
                let cached = OverviewSnapshotCache.shared.image(generation: generation, id: display.id)
                feeds.append(MonitorVideo(generation: generation, id: display.id, tile: inner, cachedImage: cached))
            }
            let caption = UILabel()
            caption.font = .systemFont(ofSize: min(inner.bounds.width, inner.bounds.height) / 14, weight: .medium)
            caption.textColor = .white
            caption.backgroundColor = UIColor.black.withAlphaComponent(0.65)
            caption.text = "  " + name + "  "
            caption.sizeToFit()
            caption.frame.size.width = min(caption.bounds.width, inner.bounds.width)
            caption.frame.origin.y = inner.bounds.height - caption.bounds.height
            let outline = UIView(frame: inner.bounds)
            outline.isUserInteractionEnabled = false
            outline.layer.cornerRadius = radius
            outline.layer.borderWidth = max(2, min(inner.bounds.width, inner.bounds.height) / (active ? 110 : 300))
            outline.layer.borderColor = (active ? UIColor.systemBlue : UIColor.separator).cgColor
            inner.addSubview(caption)
            inner.addSubview(outline)
            tiles[display.id] = tile
            inners[display.id] = inner
            innerCornerRadii[display.id] = radius
            displayPixelSizes[display.id] = CGSize(width: CGFloat(display.width), height: CGFloat(display.height))
            labels[display.id] = [caption, outline]
            if active { self.active = display.id }
        }
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError() }

    @objc private func selectTile(_ tap: UITapGestureRecognizer) {
        let point = tap.location(in: board)
        guard let tile = board.subviews.reversed().first(where: { $0.frame.contains(point) }) as? UIButton
        else { return }
        tile.sendActions(for: .primaryActionTriggered)
    }

    override func layoutSubviews() {
        super.layoutSubviews()
        if bounds.size != lastSize { lastSize = bounds.size; fit() }
    }

    func fit() {
        guard !bounds.isEmpty, !board.bounds.isEmpty else { return }
        let scale = min(bounds.width / board.bounds.width, bounds.height / board.bounds.height)
        maximumZoomScale = max(2, scale * 6)
        minimumZoomScale = scale
        zoomScale = scale
        scrollViewDidZoom(self)
        contentOffset = CGPoint(x: -contentInset.left, y: -contentInset.top)
    }

    /// Everything but one picture fades while the board opens and closes.
    func dim(_ away: Bool, except display: String? = nil) {
        let kept = display ?? active
        for (id, tile) in tiles where id != kept { tile.alpha = away ? 0 : 1 }
        labels.values.joined().forEach { $0.alpha = away ? 0 : 1 }
        for (id, inner) in inners {
            let flat = away && id == kept
            inner.layer.cornerRadius = flat ? 0 : (innerCornerRadii[id] ?? 0)
            inner.backgroundColor = flat ? .clear : .secondarySystemBackground
        }
        if let tile = tiles[kept] { board.bringSubviewToFront(tile) }
    }

    func size(of display: String) -> CGSize? {
        displayPixelSizes[display] ?? inners[display]?.bounds.size ?? tiles[display]?.bounds.size
    }

    /// Where a tile's actual video surface lies without the running animation.
    func frame(of display: String?, in view: UIView) -> CGRect? {
        let key = display ?? active
        guard let tile = tiles[key] else { return nil }
        let inside = if let inner = inners[key] {
            tile.convert(inner.frame, to: self)
        } else {
            board.convert(tile.frame, to: self)
        }
        return CGRect(x: inside.minX - bounds.minX + center.x - bounds.width / 2,
                      y: inside.minY - bounds.minY + center.y - bounds.height / 2,
                      width: inside.width, height: inside.height)
    }

    func viewForZooming(in scrollView: UIScrollView) -> UIView? { board }

    func scrollViewDidZoom(_ scrollView: UIScrollView) {
        let dx = max(0, (bounds.width - board.frame.width) / 2)
        let dy = max(0, (bounds.height - board.frame.height) / 2)
        contentInset = UIEdgeInsets(top: dy, left: dx, bottom: dy, right: dx)
    }

    func release() {
        original?.moveVideo(to: nil)
        original = nil
    }

    func stop() {
        feeds.forEach { $0.stop() }
        feeds.removeAll()
        release()
    }
}

// The primary renderer never stops. Each additional display owns a separate
// parser, renderer and cancellable receive queue for the life of this board.
private final class MonitorVideo {
    private let generation: UInt64
    private let id: String
    private let token: UInt64
    private let layer = AVSampleBufferDisplayLayer()
    private let decoder: HardwareSampleVideoDecoder
    private let lock = NSLock()
    private var stopped = false
    private let hadCache: Bool
    private weak var placeholderView: UIImageView?

    init(generation: UInt64, id: String, tile: UIView, cachedImage: UIImage?) {
        self.generation = generation
        self.id = id
        hadCache = cachedImage != nil
        let handle = fastdesk_mobile_monitor_open(generation, id)
        token = handle
        if let cachedImage {
            let preview = UIImageView(image: cachedImage)
            preview.frame = tile.bounds
            preview.contentMode = .scaleAspectFit
            preview.clipsToBounds = true
            preview.isUserInteractionEnabled = false
            tile.addSubview(preview)
            placeholderView = preview
        }
        layer.videoGravity = .resizeAspect
        layer.frame = tile.bounds
        layer.opacity = 0
        tile.layer.addSublayer(layer)
        decoder = HardwareSampleVideoDecoder(layer: layer) { fastdesk_mobile_monitor_refresh(handle) }
        guard handle != 0 else { return }
        DispatchQueue(label: "fastdesk.monitor", qos: .userInitiated).async { [weak self] in
            var waiting = true
            while let monitor = self, !monitor.isStopped {
                if monitor.read() && waiting {
                    waiting = false
                    DispatchQueue.main.async { [weak self] in
                        guard let self, !self.isStopped else { return }
                        let duration = self.hadCache ? 0.14 : 0.18
                        let fade = CABasicAnimation(keyPath: "opacity")
                        fade.fromValue = 0
                        fade.toValue = 1
                        fade.duration = duration
                        fade.timingFunction = CAMediaTimingFunction(name: .easeOut)
                        CATransaction.begin()
                        CATransaction.setDisableActions(true)
                        self.layer.opacity = 1
                        CATransaction.commit()
                        self.layer.add(fade, forKey: "fadeIn")
                        if self.placeholderView != nil {
                            DispatchQueue.main.asyncAfter(deadline: .now() + duration + 0.02) { [weak self] in
                                self?.placeholderView?.removeFromSuperview()
                                self?.placeholderView = nil
                            }
                        }
                    }
                    DispatchQueue.main.asyncAfter(deadline: .now() + 0.18) { [weak self] in
                        guard let self, !self.isStopped else { return }
                        OverviewSnapshotCache.captureAsync(layer: self.layer, generation: self.generation, id: self.id)
                    }
                }
            }
        }
    }

    private var isStopped: Bool {
        lock.lock()
        defer { lock.unlock() }
        return stopped
    }

    private func read() -> Bool {
        let start = CFAbsoluteTimeGetCurrent()
        let packet = fastdesk_mobile_monitor_next(token)
        defer { fastdesk_mobile_free_bytes(packet) }
        guard let data = packet.ptr, packet.len > 17 else {
            if CFAbsoluteTimeGetCurrent() - start < 0.002 {
                Thread.sleep(forTimeInterval: 0.008)
            }
            return false
        }
        decoder.handleRustFrame(dataPtr: data.advanced(by: 17), length: packet.len - 17,
                                flags: data[0], displayLayer: layer)
        return data[0] & UInt8(FD_FRAME_FLAG_CONFIG) == 0
    }

    func stop() {
        if Thread.isMainThread {
            OverviewSnapshotCache.captureAsync(layer: layer, generation: generation, id: id)
        }
        lock.lock()
        let close = !stopped && token != 0
        stopped = true
        lock.unlock()
        if close { fastdesk_mobile_monitor_close(token) }
    }

    deinit { stop() }
}
