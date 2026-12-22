import SwiftUI

struct ConnectionEvent: Codable, Equatable {
    let ms: UInt64
    let kind: String
    let detail: String

    var label: (String, String, String) {
        let tr: (String, String) -> String = { mobileActionLabel($0, $1) }
        switch kind {
        case "probe": return ("·", tr("探测可用线路", "Probing routes"), "")
        case "route": return ("✓", tr("选用线路", "Route selected"), detail)
        case "health": return ("↑", tr("检查远端服务", "Checking host"), "")
        case "dial": return ("↑", tr("建立视频连接", "Connecting video"), "Core")
        case "quic": return ("✓", tr("加密通道就绪", "Secure channel ready"), "QUIC")
        case "client_hello": return ("↑", tr("发送连接请求", "Request sent"), "ClientHello")
        case "server_hello": return ("↓", tr("远端接受连接", "Request accepted"), "ServerHello")
        case "quality": return ("✓", tr("画质已确认", "Video negotiated"), detail)
        case "display": return ("✓", tr("画面尺寸已确认", "Display negotiated"), detail)
        case "wait_video": return ("·", tr("等待视频关键帧", "Waiting for keyframe"), "IDR")
        case "video": return ("↓", tr("收到视频帧", "Video received"), detail)
        case "fallback": return ("·", tr("改用兼容模式", "Compatibility mode"), "")
        case "pairing": return ("·", tr("校验设备配对", "Checking pairing"), "")
        case "legacy_verified": return ("✓", tr("设备已验证", "Device verified"), "")
        case "legacy_decode": return ("·", tr("启动视频流", "Starting video"), "RTSP")
        case "failed": return ("!", tr("连接失败", "Connection failed"), "")
        default: return ("·", tr("发起连接", "Connecting"), "")
        }
    }
}

// One object follows a single desktop request through both native screens.
// Only display-safe protocol marks are retained, never transport payloads.
final class ConnectionTrace: ObservableObject {
    let name: String
    @Published private(set) var events: [ConnectionEvent] = []
    private(set) var route = ""
    private var start = ProcessInfo.processInfo.systemUptime
    private var base: UInt64?
    private var consumed = 0

    init(_ name: String) {
        self.name = name
        events = [.init(ms: 0, kind: "probe", detail: "")]
    }

    var elapsed: TimeInterval { max(0, ProcessInfo.processInfo.systemUptime - start) }
    private var ms: UInt64 { UInt64(elapsed * 1000) }

    func selected(_ tunnel: TunnelConnectionInfo) {
        route = mobileRouteLabel(mode: tunnel.link_mode, rttMs: tunnel.rtt_ms > 0 ? tunnel.rtt_ms : nil)
        events += [.init(ms: ms, kind: "route", detail: route), .init(ms: ms, kind: "health", detail: "")]
    }

    func beginStream() {
        if base != nil {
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
        if events.last?.kind != "failed" {
            events.append(.init(ms: ms, kind: "failed", detail: ""))
        }
    }

    var title: String {
        switch events.last?.kind {
        case "probe": return mobileActionLabel("正在查找线路", "Finding a route")
        case "health": return mobileActionLabel("正在检查远端", "Checking host")
        case "quic", "client_hello", "pairing": return mobileActionLabel("正在验证设备", "Verifying device")
        case "server_hello", "quality", "display", "legacy_verified": return mobileActionLabel("正在协商画面", "Negotiating video")
        case "wait_video", "legacy_decode": return mobileActionLabel("正在等待首帧", "Waiting for video")
        case "video": return mobileActionLabel("正在解码", "Decoding")
        default: return mobileActionLabel("正在连接", "Connecting")
        }
    }
}

private struct ConnectionRow: View {
    let event: ConnectionEvent
    var history = false

    var body: some View {
        let (icon, text, detail) = event.label
        HStack(spacing: 8) {
            Text(String(format: "%.3f", Double(event.ms) / 1000))
                .font(.system(.caption, design: .monospaced)).foregroundStyle(.secondary)
            Text(icon).foregroundStyle(history ? Color.accentColor : Color(red: 0.52, green: 0.77, blue: 1))
                .frame(width: 13)
            Text(text).font(.subheadline).layoutPriority(1)
            Spacer(minLength: 0)
            Text(detail).font(.system(.caption, design: .monospaced)).foregroundStyle(.secondary)
        }
        .lineLimit(history ? nil : 1)
        .minimumScaleFactor(0.8)
        .accessibilityElement(children: .combine)
    }
}

struct ConnectionTimeline: View {
    @ObservedObject var trace: ConnectionTrace
    var route = ""
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @ScaledMetric(relativeTo: .subheadline) private var line: CGFloat = 35

    var body: some View {
        GeometryReader { proxy in
            let compact = proxy.size.height < 420
            let height = min(line, compact ? 34 : 46)
            let count = min(proxy.size.width < 560 ? 4 : 5, max(1, Int((proxy.size.height - (compact ? 152 : 220)) / height)))
            VStack(alignment: .leading, spacing: compact ? 5 : 10) {
                HStack(spacing: 10) {
                    Image(systemName: "desktopcomputer")
                    Text(trace.name).lineLimit(1).truncationMode(.middle)
                    Spacer()
                    TimelineView(.periodic(from: .now, by: 0.1)) { _ in
                        Text(String(format: "%.2f s", trace.elapsed)).monospacedDigit()
                    }.layoutPriority(1)
                }
                .font(.subheadline).foregroundStyle(.secondary)
                .padding(.bottom, compact ? 0 : 14)
                Text(trace.title).font(compact ? .headline : .title2.weight(.semibold))
                    .lineLimit(1).minimumScaleFactor(0.78)
                    .accessibilityAddTraits(.updatesFrequently)
                let link = route.isEmpty ? trace.route : route
                HStack(spacing: 8) {
                    Circle().fill(link.isEmpty ? Color.blue : .green).frame(width: 6, height: 6)
                    Text(link.isEmpty ? mobileActionLabel("自动选择", "Automatic") : link)
                        .font(.footnote).monospacedDigit().lineLimit(1)
                }.foregroundStyle(.secondary)
                Divider()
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
            }
            .frame(maxWidth: 560).padding(.horizontal, 22)
            .frame(maxWidth: .infinity, maxHeight: .infinity)
        }
        .foregroundStyle(.white)
        .environment(\.colorScheme, .dark)
        .background(LinearGradient(colors: [Color(red: 0.04, green: 0.08, blue: 0.14),
                                           Color(red: 0.08, green: 0.14, blue: 0.22)],
                                   startPoint: .topLeading, endPoint: .bottomTrailing).ignoresSafeArea())
    }
}

struct ConnectionHistory: View {
    @ObservedObject var trace: ConnectionTrace
    var body: some View {
        DisclosureGroup(mobileActionLabel("连接记录", "Connection log")) {
            let events = trace.events
            ForEach(events.indices, id: \.self) { index in
                ConnectionRow(event: events[index], history: true)
            }
        }
    }
}
