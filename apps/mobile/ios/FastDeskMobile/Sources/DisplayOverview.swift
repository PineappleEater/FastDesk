import AVFoundation
import SwiftUI
import UIKit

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
    let edges: EdgeInsets
    @ObservedObject var stage: OverviewStage
    let dismiss: () -> Void
    let select: (RemoteDisplayInfo) -> Void
    @State private var reset = 0

    var body: some View {
        VStack(spacing: 0) {
            HStack(spacing: 12) {
                Text(mobileActionLabel("全部显示器", "All displays")).font(.headline)
                Spacer()
                Button { reset &+= 1 } label: {
                    Image(systemName: "arrow.down.right.and.arrow.up.left").frame(width: 44, height: 44)
                }
                .accessibilityLabel(mobileActionLabel("显示完整画面", "Show the whole picture"))
                .accessibilityIdentifier("overview.fit")
                Button(action: dismiss) { Image(systemName: "xmark").frame(width: 44, height: 44) }
                    .accessibilityLabel(mobileActionLabel("关闭", "Close"))
                    .accessibilityIdentifier("overview.close")
            }
            .padding(.leading, max(18, edges.leading))
            .padding(.trailing, max(8, edges.trailing))
            .buttonStyle(.plain)
            .opacity(stage.open ? 1 : 0)
            DisplayBoard(snapshot: snapshot, generation: generation, canvas: canvas, stage: stage, reset: reset, select: select)
                .padding(.horizontal, max(8, edges.leading))
                .padding(.bottom, max(8, edges.bottom))
        }
        .background(Color(uiColor: .systemBackground).opacity(stage.open ? 1 : 0))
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
    static let duration: TimeInterval = 0.36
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
            animate { [self] in
                scroll.dim(true, except: display)
                if still { scroll.alpha = display == nil ? 0 : 1 } else if let target { scroll.transform = transform(for: display, to: target) }
            } done: { done.resume() }
        }
    }

    func fade() async {
        await withCheckedContinuation { (done: CheckedContinuation<Void, Never>) in
            UIView.animate(withDuration: 0.16) { self.alpha = 0 } completion: { _ in done.resume() }
        }
    }

    private func animate(_ change: @escaping () -> Void, done: @escaping () -> Void) {
        UIView.animate(withDuration: still ? 0.2 : Self.duration, delay: 0, usingSpringWithDamping: still ? 1 : 0.92,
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
            let innerRect = tile.bounds.insetBy(dx: visualGap, dy: visualGap)
            let inner = UIView(frame: innerRect.width > 8 && innerRect.height > 8 ? innerRect : tile.bounds)
            inner.isUserInteractionEnabled = false
            inner.backgroundColor = .secondarySystemBackground
            inner.clipsToBounds = true
            inner.layer.cornerRadius = min(inner.bounds.width, inner.bounds.height) * 0.015
            tile.addSubview(inner)
            if active {
                original = canvas
                canvas.moveVideo(to: inner)
            } else {
                feeds.append(MonitorVideo(generation: generation, id: display.id, tile: inner))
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
            outline.layer.cornerRadius = inner.layer.cornerRadius
            outline.layer.borderWidth = max(2, min(inner.bounds.width, inner.bounds.height) / (active ? 110 : 300))
            outline.layer.borderColor = (active ? UIColor.systemBlue : UIColor.separator).cgColor
            inner.addSubview(caption)
            inner.addSubview(outline)
            tiles[display.id] = tile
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
        if let tile = tiles[kept] { board.bringSubviewToFront(tile) }
    }

    func size(of display: String) -> CGSize? { tiles[display]?.bounds.size }

    /// Where a tile lies without the running animation.
    func frame(of display: String?, in view: UIView) -> CGRect? {
        guard let tile = tiles[display ?? active] else { return nil }
        let inside = board.convert(tile.frame, to: self)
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
    private let token: UInt64
    private let layer = AVSampleBufferDisplayLayer()
    private let decoder: HardwareSampleVideoDecoder
    private let lock = NSLock()
    private var stopped = false

    init(generation: UInt64, id: String, tile: UIView) {
        let handle = fastdesk_mobile_monitor_open(generation, id)
        token = handle
        layer.videoGravity = .resizeAspect
        layer.frame = tile.bounds
        tile.layer.addSublayer(layer)
        decoder = HardwareSampleVideoDecoder(layer: layer) { fastdesk_mobile_monitor_refresh(handle) }
        let status = UILabel(frame: tile.bounds)
        status.textAlignment = .center
        status.font = .systemFont(ofSize: min(tile.bounds.width, tile.bounds.height) / 14)
        status.text = mobileActionLabel("正在连接…", "Connecting…")
        tile.addSubview(status)
        DispatchQueue.main.asyncAfter(deadline: .now() + (handle == 0 ? 0 : 8)) { [weak status] in
            status?.text = mobileActionLabel("轻点切换", "Tap to switch")
        }
        guard handle != 0 else { return }
        DispatchQueue(label: "fastdesk.monitor", qos: .userInitiated).async { [weak self, weak status] in
            var waiting = true
            while let monitor = self, !monitor.isStopped {
                if monitor.read() && waiting {
                    waiting = false
                    DispatchQueue.main.async { [weak status] in status?.removeFromSuperview() }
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
        let packet = fastdesk_mobile_monitor_next(token)
        defer { fastdesk_mobile_free_bytes(packet) }
        guard let data = packet.ptr, packet.len > 17 else {
            Thread.sleep(forTimeInterval: 0.016)
            return false
        }
        decoder.handleRustFrame(dataPtr: data.advanced(by: 17), length: packet.len - 17,
                                flags: data[0], displayLayer: layer)
        return data[0] & UInt8(FD_FRAME_FLAG_CONFIG) == 0
    }

    func stop() {
        lock.lock()
        let close = !stopped && token != 0
        stopped = true
        lock.unlock()
        if close { fastdesk_mobile_monitor_close(token) }
    }

    deinit { stop() }
}
