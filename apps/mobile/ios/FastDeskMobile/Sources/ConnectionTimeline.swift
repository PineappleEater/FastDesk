import SwiftUI

extension ConnectionEvent {
    var label: (String, String, String) {
        let tr: (String, String) -> String = { mobileActionLabel($0, $1) }
        switch kind {
        case "probe": return ("·", tr("探测可用线路", "Probing routes"), "")
        case "route": return ("✓", tr("选用线路", "Route selected"), detail)
        case "health": return ("↑", tr("检查电脑", "Checking the computer"), "")
        case "dial": return ("↑", tr("建立画面连接", "Connecting the picture"), "")
        case "quic": return ("✓", tr("加密通道就绪", "Secure channel ready"), "")
        case "client_hello": return ("↑", tr("发送连接请求", "Request sent"), "")
        case "server_hello": return ("↓", tr("电脑接受连接", "Request accepted"), "")
        case "quality": return ("✓", tr("画质已确认", "Quality agreed"), detail)
        case "display": return ("✓", tr("画面尺寸已确认", "Picture size agreed"), detail)
        case "wait_video": return ("·", tr("等待第一帧画面", "Waiting for the picture"), "")
        case "video": return ("↓", tr("收到画面", "Picture received"), detail)
        case "fallback": return ("·", tr("改用兼容模式", "Compatibility mode"), "")
        case "pairing": return ("·", tr("校验设备配对", "Checking pairing"), "")
        case "legacy_verified": return ("✓", tr("设备已验证", "Device verified"), "")
        case "legacy_decode": return ("·", tr("启动画面", "Starting the picture"), "")
        case "failed": return ("!", tr("连接失败", "Connection failed"), "")
        default: return ("·", tr("发起连接", "Connecting"), "")
        }
    }
}

// One object follows a single desktop request through both native screens.
// Only display-safe protocol marks are retained, never transport payloads.
final class ConnectionTrace: ObservableObject {
    let name: String
    @Published var backdrop: UIImage?
    @Published private(set) var events: [ConnectionEvent] = []
    private(set) var route = ""
    private var start = ProcessInfo.processInfo.systemUptime
    private var base: UInt64?
    private var consumed = 0

    /// Settings shows the steps of the latest connection until the app closes.
    static private(set) var last: ConnectionTrace?

    init(_ name: String, backdrop: UIImage? = nil) {
        self.backdrop = backdrop
        self.name = name
        events = [.init(ms: 0, kind: "probe", detail: "")]
        Self.last = self
    }

    var elapsed: TimeInterval { max(0, ProcessInfo.processInfo.systemUptime - start) }
    private var ms: UInt64 { UInt64(elapsed * 1000) }

    func selected(_ tunnel: TunnelConnectionInfo) {
        route = mobileRouteLabel(mode: tunnel.link_mode, rttMs: tunnel.rtt_ms > 0 ? tunnel.rtt_ms : nil)
        events += [.init(ms: ms, kind: "route", detail: route), .init(ms: ms, kind: "health", detail: "")]
    }

    func beginStream() {
        if base != nil {
            backdrop = nil
            start = ProcessInfo.processInfo.systemUptime
            events = []
        }
        base = ms
        consumed = 0
    }

    func observe(_ status: StreamStatusModel) {
        guard let base, let marks = status.connection_events, marks.count > consumed else { return }
        let batch = marks.dropFirst(consumed).map {
            ConnectionEvent(ms: base + $0.ms, kind: $0.kind, detail: $0.detail)
        }
        consumed = marks.count
        events += batch
    }

    func failed() {
        backdrop = nil
        if events.last?.kind != "failed" {
            events.append(.init(ms: ms, kind: "failed", detail: ""))
        }
    }

    var title: String {
        switch events.last?.kind {
        case "probe": return mobileActionLabel("正在查找线路", "Finding a route")
        case "health": return mobileActionLabel("正在检查电脑", "Checking the computer")
        case "quic", "client_hello", "pairing": return mobileActionLabel("正在验证设备", "Verifying device")
        case "server_hello", "quality", "display", "legacy_verified": return mobileActionLabel("正在准备画面", "Preparing the picture")
        case "wait_video", "legacy_decode": return mobileActionLabel("正在等待首帧", "Waiting for the picture")
        case "video": return mobileActionLabel("正在显示画面", "Showing the picture")
        default: return mobileActionLabel("正在连接", "Connecting")
        }
    }
}

private struct ConnectionRow: View {
    let event: ConnectionEvent
    var history = false
    @Environment(\.dynamicTypeSize) private var typeSize

    var body: some View {
        let (icon, text, detail) = event.label
        Group {
            if typeSize.isAccessibilitySize {
                VStack(alignment: .leading, spacing: 2) {
                    HStack(spacing: 6) {
                        Text(icon).font(.caption).foregroundStyle(Color.accentColor).frame(minWidth: 13)
                        Text(String(format: "%.3f", Double(event.ms) / 1000))
                            .font(.system(.caption, design: .monospaced)).foregroundStyle(.secondary)
                    }
                    Text(text).font(.subheadline).lineLimit(history ? nil : 1).minimumScaleFactor(0.75)
                }
            } else {
                HStack(spacing: 8) {
                    Text(String(format: "%.3f", Double(event.ms) / 1000))
                        .font(.system(.caption, design: .monospaced)).foregroundStyle(.secondary)
                    Text(icon).foregroundStyle(Color.accentColor)
                        .frame(minWidth: 13)
                    Text(text).font(.subheadline).layoutPriority(1)
                    Spacer(minLength: 0)
                    // The exact video format is for the record, not for someone who waits.
                    Text(history || event.kind != "quality" ? detail : "").font(.system(.caption, design: .monospaced)).foregroundStyle(.secondary)
                }
                .lineLimit(history ? nil : 1)
                .minimumScaleFactor(0.8)
            }
        }
        .accessibilityElement(children: .combine)
    }
}

struct ConnectionTimeline: View {
    @ObservedObject var trace: ConnectionTrace
    var route = ""
    @Environment(\.accessibilityReduceTransparency) private var opaque
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    var body: some View {
        GeometryReader { proxy in
            let typeCap: DynamicTypeSize = proxy.size.height < 290
                ? .large
                : (proxy.size.height < 420
                    ? .accessibility1
                    : (proxy.size.height < 580 ? .accessibility3 : .accessibility5))
            ConnectionTimelineCard(
                trace: trace,
                route: route,
                size: proxy.size,
                reduceMotion: reduceMotion
            )
            .dynamicTypeSize(...typeCap)
            .frame(maxWidth: .infinity, maxHeight: .infinity)
        }
        .background {
            ZStack {
                Color(uiColor: .secondarySystemGroupedBackground)
                if !opaque, let image = trace.backdrop {
                    GeometryReader { proxy in
                        Image(uiImage: image).resizable().scaledToFill()
                            .frame(width: proxy.size.width, height: proxy.size.height)
                            .clipped().blur(radius: 12, opaque: true).opacity(0.72)
                    }
                }
            }.ignoresSafeArea()
        }
    }
}

private struct ConnectionTimelineCard: View {
    @ObservedObject var trace: ConnectionTrace
    let route: String
    let size: CGSize
    let reduceMotion: Bool
    @ScaledMetric(relativeTo: .subheadline) private var line: CGFloat = 35
    @ScaledMetric(relativeTo: .headline) private var headReserve: CGFloat = 24
    @ScaledMetric(relativeTo: .footnote) private var footReserve: CGFloat = 20
    @Environment(\.dynamicTypeSize) private var typeSize

    var body: some View {
        let compact = size.height < 420
        let height = max(compact ? 34 : 46, typeSize.isAccessibilitySize ? line * 1.25 : line)
        let limit = size.width >= 640 && !compact ? 5 : 4
        let reserve: CGFloat = (compact ? 46 : 66) + headReserve * (typeSize.isAccessibilitySize ? 2.2 : 1.2) + footReserve * (typeSize.isAccessibilitySize ? 2.2 : 1.2) + (size.height < 340 ? 64 : 16)
        let count = min(limit, max(1, Int((size.height - reserve) / height)))
        let capHeight = max(120, size.height - 16)
        let cardBody = VStack(alignment: .leading, spacing: compact ? 6 : 10) {
            Group {
                if typeSize.isAccessibilitySize {
                    VStack(alignment: .leading, spacing: 2) {
                        HStack(spacing: 8) {
                            if reduceMotion {
                                Image(systemName: "desktopcomputer").foregroundStyle(Color.accentColor)
                            } else {
                                ProgressView().controlSize(.small).tint(.accentColor)
                            }
                            Text(trace.title).font(.headline)
                                .lineLimit(1).minimumScaleFactor(0.75)
                                .accessibilityAddTraits(.updatesFrequently)
                        }
                        TimelineView(.periodic(from: .now, by: 0.1)) { _ in
                            Text(String(format: "%.2f s", trace.elapsed))
                                .font(.system(.caption, design: .monospaced)).foregroundStyle(.secondary)
                        }
                    }
                } else {
                    HStack(spacing: 10) {
                        if reduceMotion {
                            Image(systemName: "desktopcomputer").foregroundStyle(Color.accentColor)
                        } else {
                            ProgressView().controlSize(.small).tint(.accentColor)
                        }
                        Text(trace.title).font(.headline)
                            .lineLimit(1).minimumScaleFactor(0.78)
                            .accessibilityAddTraits(.updatesFrequently)
                        Spacer(minLength: 0)
                        TimelineView(.periodic(from: .now, by: 0.1)) { _ in
                            Text(String(format: "%.2f s", trace.elapsed))
                                .font(.system(.caption, design: .monospaced)).foregroundStyle(.secondary)
                        }.layoutPriority(1)
                    }
                }
            }
            let events = trace.events
            let end = events.count
            ZStack(alignment: .bottom) {
                ForEach(max(0, end - count - 1)..<end, id: \.self) { index in
                    let age = end - index - 1
                    ConnectionRow(event: events[index])
                        .frame(height: height)
                        .offset(y: -CGFloat(age) * height)
                        .opacity([1, 0.78, 0.56, 0.36, 0.22, 0][age])
                        .accessibilityHidden(age > 0)
                        .transition(reduceMotion ? .identity : .opacity.combined(with: .offset(y: 10)))
                }
            }
            .frame(maxWidth: .infinity, minHeight: height * CGFloat(count), alignment: .bottom)
            .clipped()
            .animation(reduceMotion ? nil : .easeOut(duration: 0.17), value: end)
            Divider()
            let link = route.isEmpty ? trace.route : route
            Group {
                if typeSize.isAccessibilitySize {
                    VStack(alignment: .leading, spacing: 2) {
                        HStack(spacing: 7) {
                            Circle().fill(link.isEmpty ? Color.secondary : .green).frame(width: 6, height: 6)
                            Text(link.isEmpty ? mobileActionLabel("自动选择", "Automatic") : link)
                                .monospacedDigit()
                        }
                        Text(trace.name).truncationMode(.middle).lineLimit(1)
                    }
                } else {
                    HStack(spacing: 7) {
                        Circle().fill(link.isEmpty ? Color.secondary : .green).frame(width: 6, height: 6)
                        Text(link.isEmpty ? mobileActionLabel("自动选择", "Automatic") : link)
                            .monospacedDigit().layoutPriority(1)
                        Spacer(minLength: 0)
                        Text(trace.name).truncationMode(.middle)
                    }
                }
            }
            .font(.footnote).foregroundStyle(.secondary).lineLimit(1)
        }
        .padding(.horizontal, size.width < 360 ? 12 : 18)
        .padding(.vertical, compact ? 12 : 16)
        ViewThatFits(in: .vertical) {
            cardBody
            ScrollView(.vertical, showsIndicators: true) { cardBody }
        }
        .frame(maxHeight: capHeight)
        .clipShape(RoundedRectangle(cornerRadius: Corner.medium, style: .continuous))
        .frame(maxWidth: limit == 5 ? 460 : 420)
        .remoteSurface(RoundedRectangle(cornerRadius: Corner.medium, style: .continuous))
        .padding(.horizontal, 14)
    }
}

struct ConnectionHistory: View {
    @ObservedObject var trace: ConnectionTrace
    var body: some View {
        List {
            ForEach(trace.events.indices, id: \.self) { ConnectionRow(event: trace.events[$0], history: true) }
        }
        .navigationTitle(trace.name)
        .navigationBarTitleDisplayMode(.inline)
    }
}
