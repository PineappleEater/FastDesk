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

enum AppInstallChannel: Equatable {
    case testFlight
    case appStore
    case sideloaded

    static var current: AppInstallChannel {
        #if targetEnvironment(simulator)
        return .sideloaded
        #else
        guard let receiptURL = Bundle.main.appStoreReceiptURL,
              FileManager.default.fileExists(atPath: receiptURL.path) else {
            return .sideloaded
        }
        // App Store Review executes store builds against a sandbox receipt, so
        // treat every receipt-backed install as store-managed without exposing
        // TestFlight or external download prompts inside the binary.
        return .appStore
        #endif
    }
}

struct AppReleaseManifest: Equatable {
    let version: String
    let notesZh: String
    let notesEn: String
    let testflightURL: URL?

    var localizedNotes: String {
        let isZh = !mobileActionLabel("中", "en").hasPrefix("en")
        let preferred = isZh ? notesZh : notesEn
        if !preferred.isEmpty { return preferred }
        return isZh ? notesEn : notesZh
    }
}

@MainActor
final class AppUpdateMonitor: ObservableObject {
    static let releasesURL = URL(string: "https://github.com/PineappleEater/FastDesk/releases/latest")!
    static let testFlightAppURL = URL(string: "itms-beta://")!
    static let appStoreURL = URL(string: "https://apps.apple.com/app/id6853079641")!

    private struct RawManifest: Decodable {
        let version: String
        let notes: String?
        let notes_by_lang: [String: String]?
        let testflight_url: String?
    }

    @Published private(set) var checking = false
    @Published private(set) var latest: AppReleaseManifest?
    @Published private(set) var lastError: String?
    @Published private(set) var lastCheckedAt: Date?

    let channel: AppInstallChannel = .current
    private var lastSuccessAt: Date?
    private var lastFailureAt: Date?

    var currentVersion: String {
        Bundle.main.infoDictionary?["CFBundleShortVersionString"] as? String ?? ""
    }

    var updateAvailable: Bool {
        guard let latest else { return false }
        return Self.isNewerVersion(latest.version, than: currentVersion)
    }

    static func isNewerVersion(_ candidate: String, than current: String) -> Bool {
        func parts(_ raw: String) -> [Int]? {
            let core = raw.trimmingCharacters(in: .whitespacesAndNewlines)
                .trimmingCharacters(in: CharacterSet(charactersIn: "vV"))
                .split(separator: "-", maxSplits: 1).first.map(String.init) ?? ""
            guard core.range(of: #"^[0-9]{1,9}\.[0-9]{1,9}\.[0-9]{1,9}$"#, options: .regularExpression) != nil else {
                return nil
            }
            return core.split(separator: ".").compactMap { Int($0) }
        }
        guard let cand = parts(candidate), let cur = parts(current), cand.count == 3, cur.count == 3 else {
            return false
        }
        for i in 0..<3 where cand[i] != cur[i] { return cand[i] > cur[i] }
        return false
    }

    static func validatedTestFlightURL(_ raw: String?) -> URL? {
        guard let trimmed = raw?.trimmingCharacters(in: .whitespacesAndNewlines),
              let url = URL(string: trimmed),
              url.scheme?.lowercased() == "https",
              url.host?.lowercased() == "testflight.apple.com"
        else { return nil }
        return url
    }

    func checkIfNeeded(force: Bool = false) async {
        guard channel == .sideloaded else { return }
        if checking { return }
        let now = Date()
        if !force {
            if let ok = lastSuccessAt, now.timeIntervalSince(ok) < 4 * 3600 { return }
            if let fail = lastFailureAt, now.timeIntervalSince(fail) < 60 { return }
        }
        checking = true
        if force { lastError = nil }
        defer { checking = false }

        do {
            let url = Self.releasesURL.appendingPathComponent("download/latest.json")
            let request = URLRequest(url: url, cachePolicy: .reloadIgnoringLocalCacheData, timeoutInterval: 12)
            let (data, response) = try await URLSession.shared.data(for: request)
            guard (response as? HTTPURLResponse)?.statusCode == 200, data.count <= 65536 else {
                throw URLError(.badServerResponse)
            }
            let decoded = try JSONDecoder().decode(RawManifest.self, from: data)
            guard decoded.version.range(of: #"^[0-9]{1,9}\.[0-9]{1,9}\.[0-9]{1,9}$"#, options: .regularExpression) != nil else {
                throw URLError(.cannotParseResponse)
            }
            let notesZh = decoded.notes_by_lang?["zh"]?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
            let notesEn = decoded.notes_by_lang?["en"]?.trimmingCharacters(in: .whitespacesAndNewlines)
                ?? decoded.notes?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
            latest = AppReleaseManifest(
                version: decoded.version,
                notesZh: notesZh,
                notesEn: notesEn,
                testflightURL: Self.validatedTestFlightURL(decoded.testflight_url)
            )
            lastError = nil
            lastSuccessAt = Date()
            lastCheckedAt = lastSuccessAt
        } catch {
            lastFailureAt = Date()
            if force {
                lastError = mobileActionLabel(
                    "暂时无法检查更新，请稍后再试。",
                    "Unable to check for updates right now. Please try again later."
                )
            }
        }
    }
}

struct UpdateBadgeDot: View {
    var body: some View {
        Circle()
            .fill(Color.accentColor)
            .frame(width: 7, height: 7)
            .overlay(Circle().stroke(Color(uiColor: .systemBackground), lineWidth: 1.5))
            .accessibilityHidden(true)
    }
}

struct UpdateAction: View {
    var row = false
    @EnvironmentObject private var updates: AppUpdateMonitor
    @Environment(\.openURL) private var openURL
    @State private var showingSheet = false

    var body: some View {
        if updates.channel != .sideloaded {
            if row {
                HStack(spacing: 8) {
                    Label(mobileActionLabel("版本", "Version"), systemImage: "info.circle")
                    Spacer()
                    Text(verbatim: "v\(updates.currentVersion)")
                        .monospacedDigit()
                        .foregroundStyle(.secondary)
                }
            }
        } else {
            Button {
                showingSheet = true
                if updates.latest == nil || !updates.updateAvailable {
                    Task { await updates.checkIfNeeded(force: true) }
                }
            } label: {
                if row {
                    HStack(spacing: 8) {
                        Label(mobileActionLabel("检查更新", "Check for updates"), systemImage: "arrow.up.circle")
                        Spacer()
                        if updates.checking && updates.latest == nil {
                            ProgressView()
                        } else if updates.updateAvailable, let latest = updates.latest {
                            HStack(spacing: 6) {
                                UpdateBadgeDot()
                                Text(verbatim: "v\(latest.version)")
                                    .font(.subheadline.weight(.medium))
                                    .monospacedDigit()
                                    .foregroundStyle(Color.accentColor)
                            }
                        } else {
                            Text(verbatim: updates.currentVersion)
                                .monospacedDigit()
                                .foregroundStyle(.secondary)
                        }
                    }
                } else {
                    ZStack(alignment: .topTrailing) {
                        Image(systemName: "arrow.up.circle")
                        if updates.updateAvailable {
                            UpdateBadgeDot()
                                .offset(x: 3, y: -2)
                        }
                    }
                }
            }
            .accessibilityLabel(updates.updateAvailable && updates.latest != nil
                ? mobileActionLabel("发现新版本 \(updates.latest!.version)", "Update available: \(updates.latest!.version)")
                : mobileActionLabel("检查更新", "Check for updates"))
            .sheet(isPresented: $showingSheet) {
                UpdateDetailSheet(updates: updates, openURL: openURL)
                    .presentationDetents([.medium, .large])
                    .presentationDragIndicator(.visible)
            }
        }
    }
}

private struct UpdateDetailSheet: View {
    @ObservedObject var updates: AppUpdateMonitor
    let openURL: OpenURLAction
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        NavigationStack {
            List {
                Section {
                    HStack(spacing: 12) {
                        HomeMark(size: 46)
                        VStack(alignment: .leading, spacing: 3) {
                            Text("FastDesk").font(.headline)
                            Text(mobileActionLabel("当前版本 v\(updates.currentVersion)", "Current version v\(updates.currentVersion)"))
                                .font(.footnote.monospacedDigit())
                                .foregroundStyle(.secondary)
                        }
                        Spacer()
                        if updates.updateAvailable, let latest = updates.latest {
                            HStack(spacing: 5) {
                                UpdateBadgeDot()
                                Text(verbatim: "v\(latest.version)")
                                    .font(.subheadline.weight(.semibold))
                                    .monospacedDigit()
                                    .foregroundStyle(Color.accentColor)
                            }
                        }
                    }
                    .padding(.vertical, 2)
                }

                Section {
                    if updates.checking && updates.latest == nil {
                        HStack(spacing: 10) {
                            ProgressView()
                            Text(mobileActionLabel("正在检查最新版本…", "Checking for updates…"))
                                .foregroundStyle(.secondary)
                        }
                    } else if let error = updates.lastError, updates.latest == nil {
                        Text(error).foregroundStyle(.secondary)
                    } else if updates.updateAvailable, let latest = updates.latest {
                        VStack(alignment: .leading, spacing: 8) {
                            Text(mobileActionLabel(
                                "发现新版本 v\(latest.version)",
                                "FastDesk v\(latest.version) is available"
                            ))
                            .font(.subheadline.weight(.semibold))

                            Text(channelHint)
                                .font(.footnote)
                                .foregroundStyle(.secondary)

                            if !latest.localizedNotes.isEmpty {
                                Divider()
                                Text(latest.localizedNotes)
                                    .font(.footnote)
                                    .foregroundStyle(.secondary)
                            }
                        }
                        .padding(.vertical, 2)
                    } else {
                        VStack(alignment: .leading, spacing: 6) {
                            Label(
                                mobileActionLabel("FastDesk v\(updates.currentVersion) 已是最新版本", "FastDesk v\(updates.currentVersion) is up to date"),
                                systemImage: "checkmark.circle.fill"
                            )
                            .foregroundStyle(.green)
                            if updates.channel == .testFlight {
                                Text(mobileActionLabel(
                                    "可在 TestFlight 的 FastDesk 页面开启「自动更新」，有新版本时将自动后台升级。",
                                    "Turn on Automatic Updates for FastDesk in TestFlight to install future builds automatically."
                                ))
                                .font(.footnote)
                                .foregroundStyle(.secondary)
                            }
                        }
                        .padding(.vertical, 2)
                    }
                }

                Section {
                    primaryActionButtons
                    Button {
                        Task { await updates.checkIfNeeded(force: true) }
                    } label: {
                        HStack {
                            Label(mobileActionLabel("重新检查更新", "Check again"), systemImage: "arrow.clockwise")
                            Spacer()
                            if updates.checking { ProgressView() }
                        }
                    }
                    .disabled(updates.checking)
                }
            }
            .navigationTitle(mobileActionLabel("软件更新", "Software Update"))
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .confirmationAction) {
                    Button(mobileActionLabel("完成", "Done")) { dismiss() }
                }
            }
        }
    }

    private var channelHint: String {
        switch updates.channel {
        case .testFlight:
            return mobileActionLabel(
                "TestFlight 支持后台自动更新；也可以轻点下方立即在 TestFlight 中更新。",
                "TestFlight supports automatic background updates, or tap below to update in TestFlight now."
            )
        case .appStore:
            return mobileActionLabel(
                "轻点下方前往 App Store 更新至最新版本。",
                "Tap below to update from the App Store."
            )
        case .sideloaded:
            if updates.latest?.testflightURL != nil {
                return mobileActionLabel(
                    "推荐使用 TestFlight 安装，开启自动更新后无需每次手动重装。",
                    "Install via TestFlight for automatic updates without manually reinstalling."
                )
            }
            return mobileActionLabel(
                "轻点下方查看发布页更新；后续上线 TestFlight 后将支持自动更新。",
                "Open the release page to update. Automatic updates will be available once TestFlight opens."
            )
        }
    }

    @ViewBuilder
    private var primaryActionButtons: some View {
        switch updates.channel {
        case .testFlight:
            Button {
                openURL(updates.latest?.testflightURL ?? AppUpdateMonitor.testFlightAppURL)
            } label: {
                Label(
                    mobileActionLabel("在 TestFlight 中更新", "Update in TestFlight"),
                    systemImage: "arrow.down.circle.fill"
                )
            }
        case .appStore:
            Button {
                openURL(AppUpdateMonitor.appStoreURL)
            } label: {
                Label(
                    mobileActionLabel("前往 App Store 更新", "Update in App Store"),
                    systemImage: "arrow.down.circle.fill"
                )
            }
        case .sideloaded:
            if let tfURL = updates.latest?.testflightURL {
                Button {
                    openURL(tfURL)
                } label: {
                    Label(
                        mobileActionLabel("通过 TestFlight 自动更新", "Update via TestFlight"),
                        systemImage: "arrow.down.circle.fill"
                    )
                }
            }
            Button {
                openURL(AppUpdateMonitor.releasesURL)
            } label: {
                Label(
                    mobileActionLabel("查看发布页", "View releases"),
                    systemImage: "safari"
                )
            }
        }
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
        .minimumScaleFactor(0.75)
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
    @AppStorage("remote.fps") private var defaultFps = 60
    @AppStorage("remote.bitrateKbps") private var defaultBitrateKbps = 0
    @AppStorage("remote.chroma444") private var defaultChroma444 = false
    @AppStorage(StreamBackdrop.key) private var backdrop = StreamBackdrop.gray
    @AppStorage(KeyMapping.capsLockKey) private var capsLockAsEsc = true
    @AppStorage(KeyMapping.commandKey) private var swapCmdCtrl = true
    @AppStorage(AppLanguage.key) private var language = ""
    @AppStorage(RemoteTutorial.completedKey) private var tutorialCompleted = false
    @State private var showingTutorial = false
    @Environment(\.dynamicTypeSize) private var typeSize

    var body: some View {
        NavigationStack {
            Form {
                Section(mobileActionLabel("连接时默认使用", "When you connect")) {
                    inputMode
                    Picker(selection: Binding(
                        get: { StreamPreset.fromSaved(quality).preset.rawValue },
                        set: { raw in
                            quality = raw
                            let next = StreamPreset(rawValue: raw) ?? .balanced
                            if next != .custom {
                                defaultFps = next.defaultFps
                                defaultBitrateKbps = Int(next.defaultBitrateKbps)
                                defaultChroma444 = next.defaultChroma444
                            }
                        }
                    )) {
                        ForEach(StreamPreset.allCases) { Text($0.title).tag($0.rawValue) }
                    } label: {
                        Text(mobileActionLabel("画质", "Quality"))
                        Text(verbatim: resolution).font(.footnote.monospacedDigit()).foregroundStyle(.secondary)
                    }
                    Picker(mobileActionLabel("帧率", "Frame rate"), selection: Binding(
                        get: { StreamQualityChoices.fpsOptions.contains(defaultFps) ? defaultFps : 60 },
                        set: { next in
                            defaultFps = next
                            quality = StreamPreset.custom.rawValue
                        }
                    )) {
                        ForEach(StreamQualityChoices.fpsOptions, id: \.self) { fps in
                            Text(verbatim: "\(fps) fps").tag(fps)
                        }
                    }
                    Picker(mobileActionLabel("码率", "Bitrate"), selection: Binding(
                        get: {
                            let v = defaultBitrateKbps > 0 ? UInt32(defaultBitrateKbps) : 0
                            return StreamQualityChoices.bitrateOptions.contains(v) ? v : 0
                        },
                        set: { next in
                            defaultBitrateKbps = Int(next)
                            quality = StreamPreset.custom.rawValue
                        }
                    )) {
                        ForEach(StreamQualityChoices.bitrateOptions, id: \.self) { br in
                            Text(verbatim: StreamQualityChoices.bitrateLabel(br)).tag(br)
                        }
                    }
                    Toggle(mobileActionLabel("画面适应\(deviceWord)", "Fit the picture to the \(deviceWord)"), isOn: $fitWindow)
                    Picker(mobileActionLabel("边缘背景", "Edge backdrop"), selection: $backdrop) {
                        ForEach(StreamBackdrop.allCases) { Text($0.title).tag($0) }
                    }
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
                    Toggle(isOn: Binding(get: { !tutorialCompleted }, set: { tutorialCompleted = !$0 })) {
                        Label(mobileActionLabel("下次远控时显示教程", "Show tutorial next session"), systemImage: "sparkles")
                    }
                    Button {
                        showingTutorial = true
                    } label: {
                        row(mobileActionLabel("预览使用教程", "Preview tutorial"), "play.rectangle")
                    }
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
            .fullScreenCover(isPresented: $showingTutorial) {
                RemoteTutorialOverlay(
                    liveDock: nil,
                    liveSize: .zero,
                    landscape: false,
                    onFinish: {
                        showingTutorial = false
                    }
                )
            }
            .onAppear {
                let (migrated, wasHighFps) = StreamPreset.fromSaved(quality)
                if wasHighFps {
                    quality = migrated.rawValue
                    defaultFps = 120
                    defaultBitrateKbps = 0
                    defaultChroma444 = false
                    UserDefaults.standard.set(2560, forKey: "remote.resolutionWidth")
                    UserDefaults.standard.set(1440, forKey: "remote.resolutionHeight")
                }
            }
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
        let preset = StreamPreset.fromSaved(quality).preset
        let fps = StreamQualityChoices.fpsOptions.contains(defaultFps) ? defaultFps : preset.defaultFps
        let br = defaultBitrateKbps > 0 ? StreamQualityChoices.bitrateLabel(UInt32(defaultBitrateKbps)) : StreamQualityChoices.bitrateLabel(0)
        return (fitWindow ? mobileActionLabel("自适应", "Adaptive") : "\(preset.resolution.width) × \(preset.resolution.height)")
            + " · \(fps) Hz · \(br)"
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
