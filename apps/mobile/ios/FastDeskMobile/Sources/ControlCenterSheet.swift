import SwiftUI
import UIKit

struct ControlCenterSheet: View {
    let trace: ConnectionTrace
    let hostName: String
    let hostOS: String
    let peerEndpointId: String
    let linkBadge: String
    let isCoreEngine: Bool
    let openDisplays: Bool
    let windowSize: CGSize
    @Binding var fitWindow: Bool
    let switchDisplay: (RemoteDisplayInfo) async -> Bool
    @State private var switching = false
    let sidecarBaseURL: String
    let trustToken: String
    @Binding var options: StreamSessionOptions
    let onDisconnect: () -> Void
    let onSendShortcut: (String) -> Void
    let onRequestStreamRestart: () -> Void

    let dismiss: () -> Void
    @Binding var position: CGPoint
    @GestureState(resetTransaction: Transaction(animation: .spring(response: 0.34, dampingFraction: 0.82)))
    private var translation: CGSize = .zero
    @State private var expanded = false
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @State private var dpiAvailable: [UInt32] = [100, 125, 150, 175, 200]
    @State private var coreSnapshot: CoreDisplaysSnapshotModel?
    @State private var statusNotice: String?

    @State private var showUnlockPrompt: Bool = false
    @State private var unlockPasswordInput: String = ""
    @State private var unlockSaveToKeychain: Bool = true
    @State private var isUnlocking: Bool = false

    @State private var pendingPowerAction: PowerAction?

    private enum PowerAction: String, Identifiable {
        case sleep
        case reboot

        var id: String { rawValue }
        var title: String {
            switch self {
            case .sleep: return "确认让远端主机进入睡眠？"
            case .reboot: return "确认重启远端主机？"
            }
        }
        var buttonTitle: String {
            switch self {
            case .sleep: return "进入睡眠"
            case .reboot: return "立即重启"
            }
        }
        var message: String {
            switch self {
            case .sleep: return "远端电脑睡眠后当前串流将断开，后续可在设备列表中尝试 WOL 唤醒。"
            case .reboot: return "远端电脑将立即重新启动，未保存的文档可能丢失。"
            }
        }
    }

    private var isWindowsHost: Bool {
        isWindowsDesktop(hostOS)
    }

    private let resolutions: [(label: String, w: Int, h: Int)] = [
        ("2560×1600", 2560, 1600),
        ("1920×1200", 1920, 1200),
        ("1920×1080", 1920, 1080),
        ("1280×720", 1280, 720),
        ("3024×1890", 3024, 1890),
    ]

    @State private var section = 0
    @Environment(\.verticalSizeClass) private var verticalSize
    @Environment(\.dynamicTypeSize) private var typeSize

    var body: some View {
        GeometryReader { proxy in
            let placement = ControlPanelPlacement(in: proxy.size, expanded: expanded || typeSize.isAccessibilitySize)
            let origin = placement.origin(position, moving: translation)
            VStack(spacing: 8) {
                header(placement, canExpand: placement.size != ControlPanelPlacement(in: proxy.size, expanded: !expanded).size)
                Picker(mobileActionLabel("控制中心", "Controls"), selection: $section) {
                    Text(mobileActionLabel("画质", "Quality")).tag(0)
                    Text(mobileActionLabel("显示", "Display")).tag(1)
                    Text(mobileActionLabel("输入", "Input")).tag(2)
                    Text(mobileActionLabel("会话", "Session")).tag(3)
                }.pickerStyle(.segmented).padding(.horizontal)
                if let statusNotice {
                    Text(statusNotice)
                        .font(.callout).foregroundStyle(.secondary)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .padding(.horizontal)
                        .accessibilityAddTraits(.isStaticText)
                }
                ZStack {
                    settingsList
                        .id(section)
                        .transition(.opacity)
                }
                .animation(.easeInOut(duration: 0.16), value: section)
            }
            .frame(width: placement.size.width, height: placement.size.height)
            .background(Color(uiColor: .systemGroupedBackground))
            .clipShape(RoundedRectangle(cornerRadius: 20, style: .continuous))
            .shadow(color: .black.opacity(0.22), radius: 16, y: 6)
            .position(x: origin.x + placement.size.width / 2, y: origin.y + placement.size.height / 2)
            .accessibilityAddTraits(.isModal)
            .accessibilityAction(.escape, dismiss)
        }
        .onChange(of: section) { _ in statusNotice = nil }
        .onChange(of: statusNotice) { text in
            if let text, UIAccessibility.isVoiceOverRunning {
                UIAccessibility.post(notification: .announcement, argument: text)
            }
        }
        .task {
            if openDisplays { section = 1 }
            refreshCoreDisplays()
            if isWindowsHost,
               let scale = try? await RustCoreBridge.getDisplayScale(
                   baseURL: sidecarBaseURL,
                   trustToken: trustToken
               )
            {
                guard !Task.isCancelled else { return }
                if let pct = scale.percent, options.dpiPercent != pct { options.dpiPercent = pct }
                if let avail = scale.available, !avail.isEmpty {
                    dpiAvailable = avail.filter { $0 >= 100 && $0 <= 250 }
                }
            }
        }
        .alert(
            pendingPowerAction?.title ?? "",
            isPresented: Binding(
                get: { pendingPowerAction != nil },
                set: { if !$0 { pendingPowerAction = nil } }
            ),
            presenting: pendingPowerAction
        ) { action in
            Button("取消", role: .cancel) {}
            Button(action.buttonTitle, role: .destructive) {
                Task { await executePowerAction(action) }
            }
        } message: { action in
            Text(action.message)
        }
        .sheet(isPresented: $showUnlockPrompt) {
            unlockPromptSheet
        }
    }

    private func header(_ placement: ControlPanelPlacement, canExpand: Bool) -> some View {
        HStack(spacing: 8) {
            VStack(spacing: 3) {
                Capsule().fill(.secondary.opacity(0.4)).frame(width: 32, height: 4)
                Text(hostName).font(.headline).lineLimit(1)
                if verticalSize != .compact && !typeSize.isAccessibilitySize {
                    Text([hostOS, linkBadge].filter { !$0.isEmpty }.joined(separator: " · "))
                        .font(.caption).foregroundStyle(.secondary).lineLimit(1)
                }
            }
            .frame(maxWidth: .infinity, minHeight: 44)
            .contentShape(Rectangle())
            .gesture(DragGesture(coordinateSpace: .global)
                .updating($translation) { value, drag, transaction in
                    transaction.animation = nil
                    drag = value.translation
                }
                .onEnded { value in
                    let target = placement.snapped(placement.moved(position, by: value.predictedEndTranslation))
                    withAnimation(reduceMotion ? nil : .spring(response: 0.34, dampingFraction: 0.82)) { position = target }
                })
            .accessibilityElement(children: .combine)
            .accessibilityHint(mobileActionLabel("拖动标题移动控制中心", "Drag the title to move the controls"))
            if canExpand && !typeSize.isAccessibilitySize {
                Button {
                    withAnimation(reduceMotion ? nil : .easeInOut(duration: 0.2)) { expanded.toggle() }
                } label: {
                    Image(systemName: expanded ? "arrow.down.right.and.arrow.up.left" : "arrow.up.left.and.arrow.down.right")
                        .frame(width: 44, height: 44).contentShape(Rectangle())
                }
                .accessibilityLabel(expanded ? mobileActionLabel("缩小面板", "Compact panel") : mobileActionLabel("展开面板", "Expand panel"))
            }
            Button(action: dismiss) {
                Image(systemName: "checkmark").font(.body.weight(.semibold))
                    .frame(width: 44, height: 44)
                    .remoteSurface(Circle(), interactive: true)
            }
            .buttonStyle(.plain)
            .accessibilityLabel(mobileActionLabel("完成", "Done"))
        }
        .padding(.horizontal, 12)
        .padding(.top, 8)
    }

    private var settingsList: some View {
        List {
            switch section {
            case 0: qualitySection
            case 1:
                if isCoreEngine {
                    coreDisplayModeSection
                    coreMultiMonitorSection
                }
                displaySecuritySection
            case 2:
                Section {
                    Picker(mobileActionLabel("操作方式", "Input mode"), selection: $options.touchMode) {
                        ForEach(TouchControlMode.allCases, id: \.rawValue) { mode in
                            Text(mode.title).tag(mode)
                        }
                    }
                    ScrollSpeedRow()
                }
                peripheralsAndInteractionSection
            default:
                audioSection
                systemPowerSection
                Section { ConnectionHistory(trace: trace) }
                disconnectSection
            }
        }
        .listStyle(.insetGrouped)
        .pickerStyle(.menu)
    }

    // MARK: - Sections

    private var disconnectSection: some View {
        Section {
            Button(role: .destructive) {
                onDisconnect()
                dismiss()
            } label: {
                Label(mobileActionLabel("断开连接", "Disconnect"), systemImage: "power")
                    .frame(maxWidth: .infinity, minHeight: 44)
                    .contentShape(Rectangle())
            }
        }
    }

    private var coreDisplayModeSection: some View {
        Section("显示模式") {
            Picker("模式", selection: Binding(
                get: { options.displayMode },
                set: { next in
                    applyDisplayMode(next)
                }
            )) {
                ForEach(DisplayModeOption.allCases) { mode in
                    Label(mode.title, systemImage: mode.iconName).tag(mode)
                }
            }

            Text(options.displayMode.subtitle)
                .font(.caption2)
                .foregroundColor(.secondary)
        }
    }

    @ViewBuilder
    private var coreMultiMonitorSection: some View {
        if let displays = coreSnapshot?.displays, !displays.isEmpty {
            Section {
                ForEach(displays) { disp in
                    displayRow(for: disp, totalCount: displays.count)
                }
            } header: {
                HStack {
                    Text("屏幕选择")
                    Spacer()
                    Button {
                        refreshCoreDisplays()
                    } label: {
                        Image(systemName: "arrow.clockwise")
                            .font(.body).frame(width: 44, height: 44)
                    }
                    .accessibilityLabel(mobileActionLabel("刷新显示器", "Refresh displays"))
                }
            }
        }
    }

    private func displayRow(for disp: RemoteDisplayInfo, totalCount: Int) -> some View {
        let isActive = (coreSnapshot?.active_display_id ?? options.targetDisplayId) == disp.id
        return HStack(spacing: 10) {
            Button {
                switchToDisplay(disp)
            } label: {
                HStack(spacing: 10) {
                    Image(systemName: disp.is_virtual ? "sparkles.tv" : "display")
                        .foregroundColor(isActive ? .accentColor : .secondary)
                        .frame(width: 22)
                    VStack(alignment: .leading, spacing: 2) {
                        HStack(spacing: 5) {
                            Text(disp.name.isEmpty ? disp.id : disp.name)
                                .font(.subheadline.weight(isActive ? .semibold : .regular))
                                .foregroundColor(.primary)
                            if disp.is_primary {
                                Text("主屏")
                                    .font(.system(size: 10, weight: .semibold))
                                    .foregroundColor(.blue)
                                    .padding(.horizontal, 5)
                                    .padding(.vertical, 1)
                                    .background(Color.blue.opacity(0.12), in: Capsule())
                            }
                            if disp.is_virtual {
                                Text("虚拟")
                                    .font(.system(size: 10, weight: .semibold))
                                    .foregroundColor(.purple)
                                    .padding(.horizontal, 5)
                                    .padding(.vertical, 1)
                                    .background(Color.purple.opacity(0.12), in: Capsule())
                            }
                        }
                        Text(disp.resolutionLabel)
                            .font(.caption2)
                            .foregroundColor(.secondary)
                    }
                    Spacer()
                    if isActive {
                        Image(systemName: "checkmark.circle.fill")
                            .foregroundColor(.accentColor)
                    }
                }
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .disabled(switching || !disp.isEnabled || isActive)

            if totalCount > 1 && !disp.is_primary {
                Toggle("", isOn: Binding(
                    get: { disp.isEnabled },
                    set: { enabled in
                        toggleDisplayEnabled(disp, enabled: enabled)
                    }
                ))
                .labelsHidden()
            }
        }
    }

    private var requestedSize: DesktopSize {
        if fitWindow && options.displayMode.usesVirtualDisplay,
           let fit = DesktopSize.matching(window: windowSize, separate: options.touchMode == .trackpadRelative,
                                          limit: max(options.resolutionWidth, options.resolutionHeight)) {
            return fit
        }
        return DesktopSize(width: options.resolutionWidth, height: options.resolutionHeight)
    }

    private var qualitySection: some View {
        Section("画质预设") {
            Picker("预设", selection: $options.preset) {
                ForEach(StreamPreset.allCases) { p in
                    Text(p.title).tag(p)
                }
            }
            .onChange(of: options.preset) { next in
                options.fps = next.defaultFps
                options.resolutionWidth = next.resolution.width
                options.resolutionHeight = next.resolution.height
                let chromaChanged = (options.chroma444 != next.defaultChroma444)
                options.chroma444 = next.defaultChroma444
                if isCoreEngine {
                    Task {
                        try? await RustCoreBridge.coreSetBitrate(bitrateKbps: next.bitrateKbps)
                        try? await RustCoreBridge.coreSetDisplay(
                            displayMode: options.displayMode.rawValue,
                            targetDisplayId: fitWindow && options.displayMode.usesVirtualDisplay ? nil : options.targetDisplayId,
                            width: UInt32(requestedSize.width),
                            height: UInt32(requestedSize.height),
                            fps: UInt32(options.fps),
                            dpiPercent: isWindowsHost ? Int32(options.dpiPercent) : 0
                        )
                    }
                    if chromaChanged {
                        onRequestStreamRestart()
                    } else {
                        statusNotice = "已应用「\(next.title)」预设"
                    }
                } else {
                    onRequestStreamRestart()
                }
            }

            if isCoreEngine && options.displayMode.usesVirtualDisplay {
                Toggle(mobileActionLabel("虚拟屏适应窗口", "Fit virtual display to window"), isOn: $fitWindow)
            }
            if fitWindow && isCoreEngine && options.displayMode.usesVirtualDisplay {
                LabeledContent(mobileActionLabel("目标分辨率", "Target resolution"),
                               value: "\(requestedSize.width) × \(requestedSize.height)")
            } else {
                Picker("目标分辨率", selection: Binding(
                    get: { "\(options.resolutionWidth)x\(options.resolutionHeight)" },
                    set: { raw in
                        let parts = raw.split(separator: "x").compactMap { Int($0) }
                        if parts.count == 2 {
                            options.resolutionWidth = parts[0]
                            options.resolutionHeight = parts[1]
                            applyResolutionOrFpsChange()
                        }
                    }
                )) {
                    ForEach(resolutions, id: \.label) { item in
                        Text(item.label).tag("\(item.w)x\(item.h)")
                    }
                }
            }

            Picker("帧率上限", selection: Binding(
                get: { options.fps },
                set: { next in
                    options.fps = next
                    applyResolutionOrFpsChange()
                }
            )) {
                Text("60 Hz").tag(60)
                Text("120 Hz").tag(120)
            }
            .pickerStyle(.segmented)

            Toggle("HEVC 10-bit 4:4:4 无损文字", isOn: Binding(
                get: { options.chroma444 },
                set: { next in
                    options.chroma444 = next
                    onRequestStreamRestart()
                }
            ))

            Button {
                Task {
                    if isCoreEngine {
                        do {
                            try await RustCoreBridge.coreForceIdr()
                            statusNotice = "已请求刷新画面"
                        } catch {
                            statusNotice = "刷新关键帧失败: \(error.localizedDescription)"
                        }
                    } else {
                        RustCoreBridge.requestIdrFrame()
                        statusNotice = "已请求刷新画面"
                    }
                }
            } label: {
                Label("刷新画面", systemImage: "arrow.clockwise")
            }
        }
    }

    private var displaySecuritySection: some View {
        Section("显示与安全") {
            Toggle("防窥", isOn: Binding(
                get: { options.privacyScreen },
                set: { val in
                    let prev = options.privacyScreen
                    options.privacyScreen = val
                    Task {
                        do {
                            if isCoreEngine {
                                try await RustCoreBridge.coreSetPrivacy(enabled: val)
                            } else {
                                try await RustCoreBridge.setPrivacy(
                                    baseURL: sidecarBaseURL,
                                    trustToken: trustToken,
                                    enabled: val
                                )
                            }
                            statusNotice = val ? "防窥已开启" : "防窥已关闭"
                        } catch {
                            options.privacyScreen = prev
                            statusNotice = "防窥切换失败: \(error.localizedDescription)"
                        }
                    }
                }
            ))

            if isWindowsHost {
                Picker("Windows DPI 缩放", selection: Binding(
                    get: { options.dpiPercent },
                    set: { val in
                        let prev = options.dpiPercent
                        options.dpiPercent = val
                        Task {
                            do {
                                if isCoreEngine {
                                    try await RustCoreBridge.coreSetDisplay(
                                        displayMode: options.displayMode.rawValue,
                                        targetDisplayId: fitWindow && options.displayMode.usesVirtualDisplay ? nil : options.targetDisplayId,
                                        width: UInt32(requestedSize.width),
                                        height: UInt32(requestedSize.height),
                                        fps: UInt32(options.fps),
                                        dpiPercent: Int32(val)
                                    )
                                    statusNotice = "远端 DPI 已切换至 \(val)%"
                                } else {
                                    let updated = try await RustCoreBridge.setDisplayScale(
                                        baseURL: sidecarBaseURL,
                                        trustToken: trustToken,
                                        percent: val
                                    )
                                    options.dpiPercent = updated.percent ?? val
                                    statusNotice = "远端 DPI 已切换至 \(options.dpiPercent)%"
                                }
                            } catch {
                                options.dpiPercent = prev
                                statusNotice = "设置远端 DPI 失败: \(error.localizedDescription)"
                            }
                        }
                    }
                )) {
                    ForEach(dpiAvailable, id: \.self) { pct in
                        Text("\(pct)%").tag(pct)
                    }
                }
            }
        }
    }

    private var peripheralsAndInteractionSection: some View {
        Section("键盘和鼠标") {
            Toggle("Caps Lock 映射为 Esc", isOn: $options.capsLockAsEsc)

            if isWindowsHost {
                Toggle("Windows 主机 Cmd→Ctrl", isOn: $options.swapCmdCtrlOnWindows)
            }

            Toggle("显示顶部状态栏", isOn: $options.showTopHUD)
        }
    }

    private var audioSection: some View {
        Section(mobileActionLabel("声音", "Audio")) {
            Toggle(mobileActionLabel("本机静音", "Mute on this device"), isOn: $options.localAudioMuted)

            Toggle(mobileActionLabel("远端静音", "Mute host speakers"), isOn: Binding(
                get: { options.hostAudioMuted },
                set: { val in
                    let prev = options.hostAudioMuted
                    options.hostAudioMuted = val
                    Task {
                        do {
                            try await RustCoreBridge.sendSystemAction(
                                baseURL: sidecarBaseURL,
                                trustToken: trustToken,
                                action: "mute_host",
                                enabled: val
                            )
                            statusNotice = val ? "已静音被控主机扬声器" : "已恢复被控主机扬声器"
                        } catch {
                            options.hostAudioMuted = prev
                            statusNotice = "主机静音切换失败: \(error.localizedDescription)"
                        }
                    }
                }
            ))
        }
    }

    private var actionLayout: AnyLayout {
        typeSize.isAccessibilitySize ? AnyLayout(VStackLayout(spacing: 8)) : AnyLayout(HStackLayout(spacing: 8))
    }

    private var systemPowerSection: some View {
        Section("系统操作") {
            if isWindowsHost {
                Button {
                    triggerUnlock()
                } label: {
                    HStack {
                        Label("解锁 Windows", systemImage: "lock.open.fill")
                            .foregroundColor(.orange)
                        Spacer()
                        if isUnlocking {
                            ProgressView().controlSize(.small)
                        } else if KeychainPasswordStore.hasSavedPassword(for: peerEndpointId) {
                            Text("已存密码")
                                .font(.caption2)
                                .foregroundColor(.secondary)
                        }
                    }
                }
                .disabled(isUnlocking)
                .contextMenu {
                    Button {
                        unlockPasswordInput = KeychainPasswordStore.load(for: peerEndpointId) ?? ""
                        unlockSaveToKeychain = true
                        showUnlockPrompt = true
                    } label: {
                        Label("重新输入解锁密码", systemImage: "key")
                    }
                    if KeychainPasswordStore.hasSavedPassword(for: peerEndpointId) {
                        Button(role: .destructive) {
                            KeychainPasswordStore.delete(for: peerEndpointId)
                            statusNotice = "已清除钥匙串中保存的解锁密码"
                        } label: {
                            Label("清除已保存密码", systemImage: "trash")
                        }
                    }
                }
            }

            if isWindowsHost {
                actionLayout {
                    Button {
                        onSendShortcut("ctrl_alt_del")
                        dismiss()
                    } label: {
                        Label("Ctrl+Alt+Del", systemImage: "keyboard")
                            .font(.caption.weight(.medium))
                            .frame(maxWidth: .infinity, minHeight: 44)
                    }
                    .mobileButton()

                    Button {
                        Task {
                            do {
                                try await RustCoreBridge.sendSystemAction(
                                    baseURL: sidecarBaseURL,
                                    trustToken: trustToken,
                                    action: "taskmgr",
                                    enabled: nil
                                )
                                statusNotice = "已唤起远端任务管理器"
                            } catch {
                                statusNotice = "任务管理器指令失败: \(error.localizedDescription)"
                            }
                        }
                    } label: {
                        Label("任务管理器", systemImage: "cpu")
                            .font(.caption.weight(.medium))
                            .frame(maxWidth: .infinity, minHeight: 44)
                    }
                    .mobileButton()
                }
                .padding(.vertical, 2)
            }

            actionLayout {
                Button {
                    Task {
                        do {
                            try await RustCoreBridge.sendSystemAction(
                                baseURL: sidecarBaseURL,
                                trustToken: trustToken,
                                action: "lock",
                                enabled: nil
                            )
                            statusNotice = "已锁屏"
                        } catch {
                            statusNotice = "锁屏指令失败: \(error.localizedDescription)"
                        }
                    }
                } label: {
                    Label("锁屏", systemImage: "lock.fill")
                        .font(.caption.weight(.medium))
                        .frame(maxWidth: .infinity, minHeight: 44)
                }
                .mobileButton()

                Button {
                    pendingPowerAction = .sleep
                } label: {
                    Label("睡眠", systemImage: "moon.zzz.fill")
                        .font(.caption.weight(.medium))
                        .frame(maxWidth: .infinity, minHeight: 44)
                }
                .mobileButton()
                .tint(.indigo)

                Button(role: .destructive) {
                    pendingPowerAction = .reboot
                } label: {
                    Label("重启", systemImage: "arrow.clockwise.circle.fill")
                        .font(.caption.weight(.medium))
                        .frame(maxWidth: .infinity, minHeight: 44)
                }
                .mobileButton()
                .tint(.red)
            }
            .padding(.vertical, 2)
        }
    }

    // MARK: - Unlock Prompt Sheet

    private var unlockPromptSheet: some View {
        NavigationStack {
            Form {
                Section("输入 Windows 登录密码") {
                    SecureField("账户密码 / PIN", text: $unlockPasswordInput)
                        .textContentType(.password)
                    Toggle("存入本机钥匙串，下次自动解锁", isOn: $unlockSaveToKeychain)
                }
                Section {
                    Button {
                        let pw = unlockPasswordInput
                        let save = unlockSaveToKeychain
                        showUnlockPrompt = false
                        Task { await performUnlock(password: pw, saveToKeychain: save) }
                    } label: {
                        HStack {
                            Spacer()
                            Label("立即解锁", systemImage: "lock.open.fill")
                                .font(.headline)
                            Spacer()
                        }
                    }
                    .disabled(unlockPasswordInput.isEmpty)
                }
            }
            .navigationTitle("解锁 Windows")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("取消") { showUnlockPrompt = false }
                }
            }
        }
        .presentationDetents([.medium])
    }

    // MARK: - Core & Sidecar Actions

    private func refreshCoreDisplays() {
        guard isCoreEngine else { return }
        if let snap = RustCoreBridge.coreGetDisplays(), snap.ok {
            coreSnapshot = snap
            if let modeStr = snap.display_mode, let mode = DisplayModeOption(rawValue: modeStr), options.displayMode != mode {
                options.displayMode = mode
            }
            if let priv = snap.privacy_screen, options.privacyScreen != priv {
                options.privacyScreen = priv
            }
            if let activeId = snap.active_display_id, !activeId.isEmpty, options.targetDisplayId != activeId {
                options.targetDisplayId = activeId
            }
        }
    }

    private func applyDisplayMode(_ mode: DisplayModeOption) {
        let prev = options.displayMode
        options.displayMode = mode
        options.privacyScreen = mode.hidesPhysicalDisplays
        Task {
            do {
                try await RustCoreBridge.coreSetDisplay(
                    displayMode: mode.rawValue,
                    targetDisplayId: fitWindow && options.displayMode.usesVirtualDisplay ? nil : options.targetDisplayId,
                    width: UInt32(requestedSize.width),
                    height: UInt32(requestedSize.height),
                    fps: UInt32(options.fps),
                    dpiPercent: isWindowsHost ? Int32(options.dpiPercent) : 0
                )
                statusNotice = "已切换至「\(mode.title)」"
                try? await Task.sleep(nanoseconds: 250_000_000)
                refreshCoreDisplays()
            } catch {
                options.displayMode = prev
                statusNotice = "切换显示模式失败: \(error.localizedDescription)"
            }
        }
    }

    private func switchToDisplay(_ disp: RemoteDisplayInfo) {
        guard !switching else { return }
        switching = true
        statusNotice = mobileActionLabel("正在切换屏幕…", "Switching displays…")
        Task {
            let confirmed = await switchDisplay(disp)
            switching = false
            refreshCoreDisplays()
            statusNotice = confirmed ? nil : mobileActionLabel("远端未确认换屏，请刷新后重试", "Display not confirmed. Refresh and try again.")
        }
    }

    private func toggleDisplayEnabled(_ disp: RemoteDisplayInfo, enabled: Bool) {
        Task {
            do {
                try await RustCoreBridge.coreSetDisplayEnabled(displayId: disp.id, enabled: enabled)
                statusNotice = "\(disp.name.isEmpty ? disp.id : disp.name) 已\(enabled ? "启用" : "停用")"
                try? await Task.sleep(nanoseconds: 300_000_000)
                refreshCoreDisplays()
            } catch {
                statusNotice = "开关显示器失败: \(error.localizedDescription)"
            }
        }
    }

    private func applyResolutionOrFpsChange() {
        if isCoreEngine {
            Task {
                do {
                    try await RustCoreBridge.coreSetDisplay(
                        displayMode: options.displayMode.rawValue,
                        targetDisplayId: fitWindow && options.displayMode.usesVirtualDisplay ? nil : options.targetDisplayId,
                        width: UInt32(requestedSize.width),
                        height: UInt32(requestedSize.height),
                        fps: UInt32(options.fps),
                        dpiPercent: isWindowsHost ? Int32(options.dpiPercent) : 0
                    )
                    statusNotice = "已实时应用 \(options.resolutionWidth)×\(options.resolutionHeight) @ \(options.fps)Hz"
                } catch {
                    statusNotice = "调整分辨率/帧率失败: \(error.localizedDescription)"
                }
            }
        } else {
            onRequestStreamRestart()
        }
    }

    private func triggerUnlock() {
        if let saved = KeychainPasswordStore.load(for: peerEndpointId), !saved.isEmpty {
            Task { await performUnlock(password: saved, saveToKeychain: false) }
        } else {
            unlockPasswordInput = ""
            unlockSaveToKeychain = true
            showUnlockPrompt = true
        }
    }

    private func performUnlock(password: String, saveToKeychain: Bool) async {
        guard !password.isEmpty else { return }
        isUnlocking = true
        defer { isUnlocking = false }
        do {
            if isCoreEngine {
                do {
                    try await RustCoreBridge.coreUnlockDesktop(password: password)
                    if saveToKeychain {
                        KeychainPasswordStore.save(password: password, for: peerEndpointId)
                    }
                    statusNotice = "已发送解锁请求"
                    return
                } catch {
                    // Fall back to authenticated Sidecar unlock
                }
            }
            let res = try await RustCoreBridge.sidecarUnlockDesktop(
                baseURL: sidecarBaseURL,
                trustToken: trustToken,
                password: password
            )
            if saveToKeychain {
                KeychainPasswordStore.save(password: password, for: peerEndpointId)
            }
            statusNotice = res.message ?? "远端桌面已解锁"
        } catch {
            statusNotice = "解锁失败: \(error.localizedDescription)"
        }
    }

    private func executePowerAction(_ action: PowerAction) async {
        do {
            try await RustCoreBridge.sendSystemAction(
                baseURL: sidecarBaseURL,
                trustToken: trustToken,
                action: action.rawValue,
                enabled: nil
            )
            statusNotice = action == .sleep ? "已发送睡眠指令" : "已发送重启指令"
        } catch {
            statusNotice = "电源指令失败: \(error.localizedDescription)"
        }
    }
}

/// The same setting on the home screen and in the control center.
struct ScrollSpeedRow: View {
    @AppStorage(ScrollSpeed.key) private var speed = 1.0

    var body: some View {
        VStack(alignment: .leading, spacing: 2) {
            HStack {
                Text(mobileActionLabel("滚动速度", "Scroll speed"))
                Spacer()
                Text(verbatim: speed.formatted(.number.precision(.fractionLength(0...2))) + "×")
                    .monospacedDigit().foregroundStyle(.secondary)
            }
            .accessibilityHidden(true)
            Slider(value: $speed, in: ScrollSpeed.range, step: 0.25) {
                Text(mobileActionLabel("滚动速度", "Scroll speed"))
            } minimumValueLabel: {
                Image(systemName: "tortoise").foregroundStyle(.secondary)
            } maximumValueLabel: {
                Image(systemName: "hare").foregroundStyle(.secondary)
            }
        }
        .padding(.vertical, 2)
    }
}
