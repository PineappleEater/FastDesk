import SwiftUI

struct HomeMark: View {
    let size: CGFloat
    var body: some View {
        Image("FastDeskMark").resizable().scaledToFit()
            .frame(width: size, height: size)
            .clipShape(RoundedRectangle(cornerRadius: size * 0.24, style: .continuous))
            .accessibilityHidden(true)
    }
}

struct UpdateAction: View {
    var row = false
    @Environment(\.openURL) private var openURL
    @State private var busy = false
    @State private var result = ""
    @State private var showing = false
    private struct Release: Decodable { let version: String }
    private let releases = URL(string: "https://github.com/PineappleEater/FastDesk/releases/latest")!

    var body: some View {
        Button {
            busy = true
            Task {
                defer { busy = false; showing = true }
                do {
                    let url = releases.appendingPathComponent("download/latest.json")
                    let (data, response) = try await URLSession.shared.data(for:
                        URLRequest(url: url, cachePolicy: .reloadIgnoringLocalCacheData, timeoutInterval: 12))
                    guard (response as? HTTPURLResponse)?.statusCode == 200, data.count <= 65536 else {
                        throw URLError(.badServerResponse)
                    }
                    let version = try JSONDecoder().decode(Release.self, from: data).version
                    let current = Bundle.main.infoDictionary?["CFBundleShortVersionString"] as? String ?? ""
                    guard version.range(of: #"^[0-9]+\.[0-9]+\.[0-9]+$"#, options: .regularExpression) != nil else {
                        throw URLError(.cannotParseResponse)
                    }
                    result = version.compare(current, options: .numeric) == .orderedDescending
                        ? mobileActionLabel("最新版本 \(version)，当前版本 \(current)。", "FastDesk \(version) is available. You have \(current).")
                        : mobileActionLabel("FastDesk \(current) 已是最新版本。", "FastDesk \(current) is up to date.")
                } catch {
                    result = mobileActionLabel("暂时无法检查更新，可打开发布页查看。", "Unable to check for updates. Open the release page to try again.")
                }
            }
        } label: {
            if row {
                HStack {
                    Label(mobileActionLabel("检查更新", "Check for updates"), systemImage: "arrow.up.circle")
                    Spacer()
                    if busy { ProgressView() } else {
                        Text(verbatim: Bundle.main.infoDictionary?["CFBundleShortVersionString"] as? String ?? "")
                            .monospacedDigit().foregroundStyle(.secondary)
                    }
                }
            } else if busy { ProgressView() } else { Image(systemName: "arrow.up.circle") }
        }
        .accessibilityLabel(mobileActionLabel("检查更新", "Check for updates"))
        .disabled(busy)
        .alert(mobileActionLabel("检查更新", "Check for updates"), isPresented: $showing) {
            Button(mobileActionLabel("查看发布页", "View releases")) { openURL(releases) }
            Button(mobileActionLabel("好", "OK"), role: .cancel) {}
        } message: { Text(result) }
    }
}

enum HomePage: Hashable { case devices, settings, talk }

/// Devices and settings, with voice beside them. The system draws the bar: Liquid Glass from iOS 26.
struct HomeView: View {
    let config: WorkspaceConfig
    let knownPeers: [PeerDevice]
    let namespaceId: String
    @Binding var themePreference: ThemePreference
    let onEditWorkspace: () -> Void
    let onMergeKnownPeers: ([PeerDevice]) -> Void
    let onConnectPeer: (PeerDevice, TunnelConnectionInfo, ConnectionTrace) -> Void
    @State private var page = HomePage.devices
    @State private var lastPage = HomePage.devices
    @State private var peers: [PeerDevice] = []
    @State private var showTask = TalkIntent.pending

    var body: some View {
        tabs
            .onChange(of: page) { next in
                // Voice is an action. Its button never becomes a page of its own.
                if next == .talk {
                    page = peers.isEmpty ? .devices : lastPage
                    showTask = !peers.isEmpty
                } else {
                    lastPage = next
                }
            }
            .fullScreenCover(isPresented: Binding(get: { showTask && !peers.isEmpty }, set: { showTask = $0 })) {
                TaskView(config: config, peers: peers)
            }
            .onReceive(NotificationCenter.default.publisher(for: TalkIntent.asked)) { _ in showTask = true }
            .onChange(of: showTask) { shown in if shown { TalkIntent.pending = false } }
    }

    @ViewBuilder
    private var tabs: some View {
        if #available(iOS 18.0, *) {
            TabView(selection: $page) {
                Tab(value: HomePage.devices) { deviceList } label: { devicesLabel }
                Tab(value: HomePage.settings) { settings } label: { settingsLabel }
                // The role sets this one apart as a round button at the end of the bar.
                Tab(value: HomePage.talk, role: .search) { Color(uiColor: .systemBackground) } label: { talkLabel }
            }
        } else {
            TabView(selection: $page) {
                deviceList.tabItem { devicesLabel }.tag(HomePage.devices)
                settings.tabItem { settingsLabel }.tag(HomePage.settings)
                Color(uiColor: .systemBackground).tabItem { talkLabel }.tag(HomePage.talk)
            }
        }
    }

    private var devicesLabel: some View { Label(mobileActionLabel("设备", "Devices"), systemImage: "desktopcomputer") }
    private var settingsLabel: some View { Label(mobileActionLabel("设置", "Settings"), systemImage: "slider.horizontal.3") }
    private var talkLabel: some View { Label(mobileActionLabel("语音", "Voice"), systemImage: "mic") }

    private var deviceList: some View {
        DeviceListView(config: config, knownPeers: knownPeers, namespaceId: namespaceId, peers: $peers, page: $page,
                       onMergeKnownPeers: onMergeKnownPeers, onConnectPeer: onConnectPeer)
    }

    private var settings: some View {
        HomeSettings(themePreference: $themePreference, ownWorkspace: config.groupID.isEmpty, onEditWorkspace: onEditWorkspace)
    }
}

/// The mark itself beside the page name, without the round glass iOS puts behind bar items.
struct HomeTitle: ToolbarContent {
    let title: String
    var detail = ""

    var body: some ToolbarContent {
        if #available(iOS 26.0, *) {
            ToolbarItem(placement: .topBarLeading) { label }.sharedBackgroundVisibility(.hidden)
        } else {
            ToolbarItem(placement: .topBarLeading) { label }
        }
        // Keeps the page name for the back menu and out of the centre.
        ToolbarItem(placement: .principal) { Color.clear.frame(width: 1, height: 1).accessibilityHidden(true) }
    }

    private var label: some View {
        HStack(spacing: 8) {
            Image("FastDeskGlyph").resizable().scaledToFit().frame(width: 30, height: 30).accessibilityHidden(true)
            Text(title).font(.title3.weight(.semibold)).foregroundStyle(.primary)
            if !detail.isEmpty {
                Text(detail).font(.caption.monospacedDigit()).foregroundStyle(.secondary)
            }
        }
        .lineLimit(1)
        .fixedSize()
        .accessibilityElement(children: .combine)
        .accessibilityAddTraits(.isHeader)
    }
}

struct HomeSettings: View {
    @EnvironmentObject private var devices: MyDevices
    @Binding var themePreference: ThemePreference
    let ownWorkspace: Bool
    let onEditWorkspace: () -> Void
    @AppStorage("remote.touch.layout") private var touch = TouchControlMode.directTouch.rawValue
    @AppStorage("remote.fitWindow") private var fitWindow = false
    @AppStorage("remote.quality") private var quality = StreamPreset.balanced.rawValue
    @AppStorage("voice.locale") private var locale = mobileActionLabel("zh-CN", "en-US")
    @Environment(\.dynamicTypeSize) private var typeSize

    var body: some View {
        NavigationStack {
            Form {
                Section(mobileActionLabel("连接时默认使用", "When you connect")) {
                    inputMode
                    Picker(selection: $quality) {
                        ForEach(StreamPreset.allCases) { Text($0.title).tag($0.rawValue) }
                    } label: {
                        Text(mobileActionLabel("画质", "Quality"))
                        Text(verbatim: resolution).font(.footnote.monospacedDigit()).foregroundStyle(.secondary)
                    }
                    Toggle(mobileActionLabel("虚拟屏适应窗口", "Fit virtual display to window"), isOn: $fitWindow)
                    ScrollSpeedRow()
                }
                Section(mobileActionLabel("设备与语音", "Devices and voice")) {
                    Button { devices.presented = true } label: {
                        row(mobileActionLabel("我的设备与临时控制", "My devices and guest access"), "desktopcomputer.and.macbook")
                    }
                    if ownWorkspace {
                        Button(action: onEditWorkspace) { row(mobileActionLabel("工作区", "Workspace"), "key") }
                    }
                    Picker(selection: $locale) {
                        Text(verbatim: "普通话").tag("zh-CN")
                        Text(verbatim: "English").tag("en-US")
                    } label: { Label(mobileActionLabel("语音识别语言", "Voice language"), systemImage: "mic") }
                }
                Section(mobileActionLabel("通用", "General")) {
                    Picker(selection: $themePreference) {
                        Text(mobileActionLabel("跟随系统", "System")).tag(ThemePreference.system)
                        Text(mobileActionLabel("浅色", "Light")).tag(ThemePreference.light)
                        Text(mobileActionLabel("深色", "Dark")).tag(ThemePreference.dark)
                    } label: { Label(mobileActionLabel("外观", "Appearance"), systemImage: "circle.lefthalf.filled") }
                    NavigationLink {
                        GestureGuide()
                    } label: { Label(mobileActionLabel("手势指南", "Gestures"), systemImage: "hand.draw") }
                    UpdateAction(row: true)
                    Link(destination: URL(string: "https://fastdesk.pages.dev")!) {
                        row(mobileActionLabel("官网", "Website"), "globe")
                    }
                }
            }
            .pickerStyle(.menu)
            .foregroundStyle(.primary)
            .navigationTitle(mobileActionLabel("设置", "Settings"))
            .navigationBarTitleDisplayMode(.inline)
            .toolbar { HomeTitle(title: mobileActionLabel("设置", "Settings")) }
        }
    }

    @ViewBuilder
    private var inputMode: some View {
        let title = mobileActionLabel("操作方式", "Input mode")
        if typeSize >= .xxLarge {
            Picker(title, selection: $touch) {
                ForEach(TouchControlMode.allCases, id: \.rawValue) { Text($0.title).tag($0.rawValue) }
            }
        } else {
            VStack(alignment: .leading, spacing: 8) {
                Text(title)
                Picker(title, selection: $touch) {
                    ForEach(TouchControlMode.allCases, id: \.rawValue) { mode in
                        Text(mobileActionLabel(mode.title, mode.shortTitle)).accessibilityLabel(mode.title).tag(mode.rawValue)
                    }
                }
                .pickerStyle(.segmented)
                .labelsHidden()
            }
            .padding(.vertical, 4)
        }
    }

    private var resolution: String {
        let preset = StreamPreset(rawValue: quality) ?? .balanced
        return (fitWindow ? mobileActionLabel("自适应", "Adaptive") : "\(preset.resolution.width) × \(preset.resolution.height)")
            + " · \(preset.defaultFps) Hz"
    }

    private func row(_ title: String, _ symbol: String) -> some View {
        HStack {
            Label(title, systemImage: symbol)
            Spacer()
            Image(systemName: "chevron.right").font(.footnote.weight(.semibold)).foregroundStyle(.tertiary)
        }
        .contentShape(Rectangle())
    }
}
