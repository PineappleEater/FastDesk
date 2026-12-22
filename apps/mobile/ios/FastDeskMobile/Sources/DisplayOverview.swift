import AVFoundation
import SwiftUI
import UIKit

extension CoreDisplaysSnapshotModel {
    var visibleDisplays: [RemoteDisplayInfo] {
        (displays ?? []).filter { $0.isEnabled && !$0.id.isEmpty && $0.width > 0 && $0.height > 0 }
    }
}

struct DisplayPicker: View {
    let snapshot: CoreDisplaysSnapshotModel?
    let allowOverview: Bool
    let overview: () -> Void
    let settings: () -> Void
    let select: (RemoteDisplayInfo) -> Void

    var body: some View {
        let screens = snapshot?.active == true ? snapshot?.displays ?? [] : []
        let multiple = allowOverview && (snapshot?.visibleDisplays.count ?? 0) > 1
        return ScrollView {
            VStack(alignment: .leading, spacing: 0) {
                if multiple {
                    Button(action: overview) {
                        Label(mobileActionLabel("全部显示器", "All displays"), systemImage: "rectangle.split.2x1")
                            .frame(maxWidth: .infinity, minHeight: 46, alignment: .leading)
                            .contentShape(Rectangle())
                    }
                    Divider()
                }
                ForEach(screens) { screen in
                    let active = snapshot?.active_display_id == screen.id
                    Button { select(screen) } label: {
                        HStack(spacing: 12) {
                            Image(systemName: active ? "checkmark" : "display")
                                .foregroundStyle(active ? Color.accentColor : Color.secondary)
                                .frame(width: 22)
                            VStack(alignment: .leading, spacing: 2) {
                                Text(screen.name.isEmpty ? screen.id : screen.name).lineLimit(1)
                                Text(screen.resolutionLabel).font(.caption).foregroundStyle(.secondary)
                            }
                        }
                        .frame(maxWidth: .infinity, minHeight: 54, alignment: .leading)
                        .contentShape(Rectangle())
                    }
                    .disabled(!screen.isEnabled || screen.id.isEmpty)
                    .accessibilityIdentifier("display." + screen.id)
                    .accessibilityAddTraits(active ? .isSelected : [])
                }
                if !screens.isEmpty { Divider() }
                Button(action: settings) {
                    Label(mobileActionLabel("显示设置", "Display settings"), systemImage: "slider.horizontal.3")
                        .frame(maxWidth: .infinity, minHeight: 46, alignment: .leading)
                        .contentShape(Rectangle())
                }
            }
            .buttonStyle(.plain)
            .font(.subheadline)
            .padding(.horizontal, 18)
            .padding(.vertical, 6)
        }
        .frame(width: 266)
        .frame(maxHeight: min(322, CGFloat(screens.count) * 54 + (multiple ? 108 : 60)))
    }
}

struct DisplayOverview: View {
    let snapshot: CoreDisplaysSnapshotModel
    let generation: UInt64
    let canvas: VideoCanvasUIView
    let edges: EdgeInsets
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
                .accessibilityLabel(mobileActionLabel("显示完整桌面", "Fit desktop"))
                .accessibilityIdentifier("overview.fit")
                Button(action: dismiss) { Image(systemName: "xmark").frame(width: 44, height: 44) }
                    .accessibilityLabel(mobileActionLabel("关闭", "Close"))
                    .accessibilityIdentifier("overview.close")
            }
            .padding(.leading, max(18, edges.leading))
            .padding(.trailing, max(8, edges.trailing))
            .buttonStyle(.plain)
            DisplayBoard(snapshot: snapshot, generation: generation, canvas: canvas, reset: reset, select: select)
                .padding(.horizontal, max(8, edges.leading))
                .padding(.bottom, max(8, edges.bottom))
        }
        .background(Color(uiColor: .systemBackground))
    }
}

private struct DisplayBoard: UIViewRepresentable {
    let snapshot: CoreDisplaysSnapshotModel
    let generation: UInt64
    let canvas: VideoCanvasUIView
    let reset: Int
    let select: (RemoteDisplayInfo) -> Void

    func makeUIView(context: Context) -> BoardScrollView {
        BoardScrollView(snapshot: snapshot, generation: generation, canvas: canvas, select: select)
    }

    func updateUIView(_ view: BoardScrollView, context: Context) {
        if view.reset != reset {
            view.reset = reset
            view.fit()
        }
    }

    static func dismantleUIView(_ view: BoardScrollView, coordinator: ()) { view.stop() }
}

private final class BoardScrollView: UIScrollView, UIScrollViewDelegate {
    private let board = UIView()
    private weak var original: VideoCanvasUIView?
    private var feeds: [MonitorVideo] = []
    private var lastSize: CGSize = .zero
    var reset = 0

    init(snapshot: CoreDisplaysSnapshotModel, generation: UInt64,
         canvas: VideoCanvasUIView, select: @escaping (RemoteDisplayInfo) -> Void) {
        super.init(frame: .zero)
        let displays = snapshot.visibleDisplays
        let rects = displays.map { CGRect(x: CGFloat($0.left), y: CGFloat($0.top),
                                         width: CGFloat($0.width), height: CGFloat($0.height)) }
        let desktop = rects.reduce(CGRect.null) { $0.union($1) }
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
        for (display, rect) in zip(displays, rects) {
            let active = display.id == snapshot.active_display_id
            let tile = UIButton(frame: rect.offsetBy(dx: -desktop.minX, dy: -desktop.minY))
            tile.isUserInteractionEnabled = false
            tile.backgroundColor = .secondarySystemBackground
            tile.clipsToBounds = true
            tile.layer.borderWidth = max(2, rect.width / (active ? 180 : 600))
            tile.layer.borderColor = (active ? UIColor.systemBlue : UIColor.separator).cgColor
            let name = display.name.isEmpty ? display.id : display.name
            tile.isAccessibilityElement = true
            tile.accessibilityTraits = active ? [.button, .selected] : .button
            tile.accessibilityIdentifier = "monitor." + display.id
            tile.accessibilityLabel = name
            tile.addAction(UIAction { _ in select(display) }, for: .primaryActionTriggered)
            board.addSubview(tile)
            if active {
                original = canvas
                canvas.moveVideo(to: tile)
            } else {
                feeds.append(MonitorVideo(generation: generation, id: display.id, tile: tile))
            }
            let caption = UILabel()
            caption.font = .systemFont(ofSize: min(rect.width, rect.height) / 13, weight: .medium)
            caption.textColor = .white
            caption.backgroundColor = UIColor.black.withAlphaComponent(0.65)
            caption.text = "  " + name + "  "
            caption.sizeToFit()
            caption.frame.size.width = min(caption.bounds.width, rect.width)
            caption.frame.origin.y = rect.height - caption.bounds.height
            tile.addSubview(caption)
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

    func viewForZooming(in scrollView: UIScrollView) -> UIView? { board }

    func scrollViewDidZoom(_ scrollView: UIScrollView) {
        let dx = max(0, (bounds.width - board.frame.width) / 2)
        let dy = max(0, (bounds.height - board.frame.height) / 2)
        contentInset = UIEdgeInsets(top: dy, left: dx, bottom: dy, right: dx)
    }

    func stop() {
        feeds.forEach { $0.stop() }
        feeds.removeAll()
        original?.moveVideo(to: nil)
        original = nil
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
