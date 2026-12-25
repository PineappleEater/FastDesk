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

enum HomePage: Hashable { case devices, files, tools, settings }

/// The four pages. The system draws the bar: Liquid Glass from iOS 26.
struct HomeView: View {
    let config: WorkspaceConfig
    let knownPeers: [PeerDevice]
    let namespaceId: String
    @Binding var themePreference: ThemePreference
    let onEditWorkspace: () -> Void
    let onMergeKnownPeers: ([PeerDevice]) -> Void
    let onConnectPeer: (PeerDevice, TunnelConnectionInfo, ConnectionTrace) -> Void
    @State private var page = HomePage.devices
    @State private var peers: [PeerDevice] = []
    @StateObject private var computer = WorkComputer()
    @AppStorage("home.computer") private var chosen = ""
    @AppStorage(AppLanguage.key) private var language = ""
    @Environment(\.scenePhase) private var scenePhase

    /// What the connection for Files and Tools depends on.
    private struct Work: Equatable { var id: String; var online: Bool }
    private var wanted: Work? {
        guard page == .files || page == .tools, scenePhase != .background,
              let peer = ComputerPicker.current(peers, chosen) else { return nil }
        return Work(id: peer.id, online: peer.online)
    }

    var body: some View {
        TabView(selection: $page) {
            deviceList.tabItem { devicesLabel }.tag(HomePage.devices)
            FilesPage(config: config, peers: peers, computer: computer) { reach(again: true) }
                .tabItem { Label(mobileActionLabel("文件", "Files"), systemImage: "folder") }.tag(HomePage.files)
            ToolsPage(config: config, peers: peers, computer: computer, page: $page) { reach(again: true) }
                .tabItem { Label(mobileActionLabel("工具", "Tools"), systemImage: "wrench.and.screwdriver") }.tag(HomePage.tools)
            settings.tabItem { settingsLabel }.tag(HomePage.settings)
        }
        // Every label is read again when the language changes.
        .id(language)
        .onChange(of: wanted) { _ in reach() }
        .onDisappear { computer.close() }
    }

    private func reach(again: Bool = false) {
        guard wanted != nil else {
            if scenePhase == .background { computer.close() }
            return
        }
        Task { await computer.open(ComputerPicker.current(peers, chosen), config: config, again: again) }
    }

    private var devicesLabel: some View { Label(mobileActionLabel("设备", "Devices"), systemImage: "desktopcomputer") }
    private var settingsLabel: some View { Label(mobileActionLabel("设置", "Settings"), systemImage: "gearshape") }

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

enum KeyMapping {
    static let capsLockKey = "remote.keys.capsLockAsEsc", commandKey = "remote.keys.commandAsControl"
}

struct HomeSettings: View {
    @EnvironmentObject private var devices: MyDevices
    @Binding var themePreference: ThemePreference
    let ownWorkspace: Bool
    let onEditWorkspace: () -> Void
    @AppStorage("remote.touch.layout") private var touch = TouchControlMode.directTouch.rawValue
    @AppStorage("remote.fitWindow") private var fitWindow = true
    @AppStorage("remote.quality") private var quality = StreamPreset.balanced.rawValue
    @AppStorage(KeyMapping.capsLockKey) private var capsLockAsEsc = true
    @AppStorage(KeyMapping.commandKey) private var swapCmdCtrl = true
    @AppStorage(AppLanguage.key) private var language = ""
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
                    Toggle(mobileActionLabel("画面适应\(deviceWord)", "Fit the picture to the \(deviceWord)"), isOn: $fitWindow)
                    if touch != TouchControlMode.directTouch.rawValue { PointerSpeedRow() }
                    ScrollSpeedRow(mode: TouchControlMode(rawValue: touch) ?? .directTouch).id(touch)
                    FollowPointerRow()
                    TapMagnetRow()
                }
                Section(mobileActionLabel("我的设备", "My devices")) {
                    Button { devices.presented = true } label: {
                        row(mobileActionLabel("我的设备与临时控制", "My devices and guest access"), "desktopcomputer.and.macbook")
                    }
                    if ownWorkspace {
                        Button(action: onEditWorkspace) { row(mobileActionLabel("工作区", "Workspace"), "key") }
                    }
                }
                Section(mobileActionLabel("外接键盘", "Hardware keyboard")) {
                    Toggle(mobileActionLabel("Caps Lock 当作 Esc", "Caps Lock as Esc"), isOn: $capsLockAsEsc)
                    Toggle(mobileActionLabel("控制 Windows 时 ⌘ 当作 Ctrl", "⌘ as Ctrl on Windows"), isOn: $swapCmdCtrl)
                }
                Section(mobileActionLabel("通用", "General")) {
                    Picker(selection: $language) {
                        Text(mobileActionLabel("跟随系统", "System")).tag("")
                        Text(verbatim: "简体中文").tag("zh-Hans")
                        Text(verbatim: "English").tag("en")
                    } label: { Label(mobileActionLabel("语言", "Language"), systemImage: "globe") }
                    Picker(selection: $themePreference) {
                        Text(mobileActionLabel("跟随系统", "System")).tag(ThemePreference.system)
                        Text(mobileActionLabel("浅色", "Light")).tag(ThemePreference.light)
                        Text(mobileActionLabel("深色", "Dark")).tag(ThemePreference.dark)
                    } label: { Label(mobileActionLabel("外观", "Appearance"), systemImage: "circle.lefthalf.filled") }
                    NavigationLink {
                        GestureGuide()
                    } label: { Label(mobileActionLabel("手势说明", "Gestures"), systemImage: "hand.draw") }
                    if let last = ConnectionTrace.last {
                        NavigationLink {
                            ConnectionHistory(trace: last)
                        } label: { Label(mobileActionLabel("上次连接的记录", "Last connection"), systemImage: "clock") }
                    }
                    UpdateAction(row: true)
                    Link(destination: URL(string: "https://fastdesk.pages.dev")!) {
                        row(mobileActionLabel("官网", "Website"), "safari")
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
                ForEach(TouchControlMode.allCases, id: \.rawValue) { Text($0.name(landscape: false)).tag($0.rawValue) }
            }
        } else {
            VStack(alignment: .leading, spacing: 8) {
                Text(title)
                Picker(title, selection: $touch) {
                    ForEach(TouchControlMode.allCases, id: \.rawValue) { mode in
                        Text(mode.name(landscape: false)).tag(mode.rawValue)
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
