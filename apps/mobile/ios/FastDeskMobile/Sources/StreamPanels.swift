import SwiftUI
import UIKit

enum StreamPanel { case display, controls, input }

/// The five controls of a running desktop. Horizontal at the bottom in portrait and
/// vertical (top-to-bottom) floating beside the orb in landscape, in the same order.
struct StreamDock: View {
    let landscape: Bool
    let ready: Bool
    let open: StreamPanel?
    let toggle: (StreamPanel) -> Void
    let rotate: () -> Void
    let keyboard: () -> Void
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @State private var revealed = false

    var body: some View {
        Group {
            if landscape {
                VStack(spacing: 0) { dockItems }
                    .padding(.vertical, 2)
            } else {
                HStack(spacing: 0) { dockItems }
                    .padding(.horizontal, 4)
            }
        }
        .buttonStyle(.plain)
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .remoteSurface(Capsule())
        // Like a system tab bar, the bar keeps its size. The panels follow the text size.
        .dynamicTypeSize(...DynamicTypeSize.large)
        .onAppear {
            guard landscape && !reduceMotion else {
                revealed = true
                return
            }
            revealed = false
            withAnimation(.spring(response: 0.34, dampingFraction: 0.78)) {
                revealed = true
            }
        }
    }

    @ViewBuilder
    private var dockItems: some View {
        if landscape {
            cascaded(0) {
                panel(.display, "display", mobileActionLabel("显示", "Display"))
                    .disabled(!ready)
                    .tutorialAnchor("dock.display")
            }
            cascaded(1) {
                controlsButton
            }
            cascaded(2) {
                panel(.input, "hand.point.up.left", mobileActionLabel("操作", "Input"))
                    .disabled(!ready)
                    .tutorialAnchor("dock.input")
            }
        } else {
            cascaded(0) {
                panel(.display, "display", mobileActionLabel("显示", "Display"))
                    .disabled(!ready)
                    .tutorialAnchor("dock.display")
            }
            cascaded(1) {
                item("rotate.right", mobileActionLabel("旋转", "Rotate"), action: rotate)
                    .disabled(!ready)
                    .tutorialAnchor("dock.rotate")
                    .accessibilityIdentifier("stream.rotate")
            }
            cascaded(2) {
                controlsButton
            }
            cascaded(3) {
                panel(.input, "hand.point.up.left", mobileActionLabel("操作", "Input"))
                    .disabled(!ready)
                    .tutorialAnchor("dock.input")
            }
            cascaded(4) {
                item("keyboard", mobileActionLabel("键盘", "Keyboard"), action: keyboard)
                    .disabled(!ready)
                    .tutorialAnchor("dock.keyboard")
                    .accessibilityIdentifier("stream.keyboard")
            }
        }
    }

    private var controlsButton: some View {
        Button { press { toggle(.controls) } } label: {
            let circleSize: CGFloat = landscape ? 36 : 48
            Image(systemName: "switch.2")
                .font(.system(size: landscape ? 16 : 20, weight: .medium))
                .frame(width: circleSize, height: circleSize)
                .background(open == .controls ? Color.accentColor : Color.primary.opacity(0.12), in: Circle())
                .tutorialAnchor("dock.controls")
                .foregroundStyle(open == .controls ? Color.white : Color.primary)
                .frame(maxWidth: .infinity, maxHeight: .infinity)
                .contentShape(Rectangle())
        }
        .accessibilityLabel(mobileActionLabel("控制中心", "Control center"))
        .accessibilityIdentifier("stream.controls")
        .accessibilityAddTraits(open == .controls ? .isSelected : [])
    }

    @ViewBuilder
    private func cascaded<Content: View>(_ index: Int, @ViewBuilder content: () -> Content) -> some View {
        if landscape && !reduceMotion {
            content()
                .opacity(revealed ? 1 : 0)
                .scaleEffect(revealed ? 1 : 0.78)
                .offset(y: revealed ? 0 : -6)
                .animation(.spring(response: 0.32, dampingFraction: 0.78).delay(Double(index) * 0.025), value: revealed)
        } else {
            content()
        }
    }

    private func panel(_ kind: StreamPanel, _ icon: String, _ title: String) -> some View {
        item(icon, title, selected: open == kind) { toggle(kind) }
    }

    private func item(_ icon: String, _ title: String, selected: Bool = false, action: @escaping () -> Void) -> some View {
        Button { press(action) } label: {
            Group {
                if landscape {
                    Image(systemName: icon).font(.system(size: 18, weight: .medium))
                } else {
                    VStack(spacing: 2) {
                        Image(systemName: icon).font(.system(size: 18, weight: .medium)).frame(height: 22)
                        Text(title).font(.caption).lineLimit(1).minimumScaleFactor(0.7)
                    }
                }
            }
            .foregroundStyle(selected ? Color.accentColor : Color.primary)
            .padding(.horizontal, 2)
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .contentShape(Rectangle())
        }
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(title)
        .accessibilityAddTraits(selected ? [.isButton, .isSelected] : .isButton)
    }

    private func press(_ action: () -> Void) {
        UIImpactFeedbackGenerator(style: .light).impactOccurred()
        action()
    }
}

/// One layer above the bar. It is as tall as its content and scrolls when tall or when capped.
struct PanelSurface<Content: View>: View {
    var maxHeight: CGFloat? = nil
    var scrollTargetId: String? = nil
    var scrollTrigger: Int = 0
    @ViewBuilder let content: Content

    var body: some View {
        ViewThatFits(in: .vertical) {
            content.padding(16)
            ScrollViewReader { proxy in
                ScrollView(.vertical, showsIndicators: true) { content.padding(16) }
                    .onChange(of: scrollTrigger) { trigger in
                        guard trigger > 0, let id = scrollTargetId else { return }
                        withAnimation(.easeInOut(duration: 0.35)) {
                            proxy.scrollTo(id, anchor: .center)
                        }
                    }
                    .onAppear {
                        guard scrollTrigger > 0, let id = scrollTargetId else { return }
                        DispatchQueue.main.asyncAfter(deadline: .now() + 0.10) {
                            withAnimation(.easeInOut(duration: 0.35)) {
                                proxy.scrollTo(id, anchor: .center)
                            }
                        }
                    }
            }
        }
        .frame(maxWidth: .infinity, maxHeight: maxHeight)
        .clipShape(RoundedRectangle(cornerRadius: Corner.large, style: .continuous))
        .remoteSurface(RoundedRectangle(cornerRadius: Corner.large, style: .continuous))
        .accessibilityElement(children: .contain)
        .accessibilityAddTraits(.isModal)
    }
}

struct PanelTile: View {
    let icon: String
    let title: String
    var on = false
    let action: () -> Void
    @Environment(\.dynamicTypeSize) private var typeSize

    var body: some View {
        Button {
            UIImpactFeedbackGenerator(style: .light).impactOccurred()
            action()
        } label: {
            VStack(spacing: 5) {
                Image(systemName: icon).font(.system(size: 18, weight: .medium)).frame(height: 22)
                Text(title).font(.caption).lineLimit(typeSize.isAccessibilitySize ? 2 : 1).minimumScaleFactor(0.7).multilineTextAlignment(.center)
            }
            .foregroundStyle(on ? Color.white : Color.primary)
            .padding(.horizontal, 4)
            .frame(maxWidth: .infinity, minHeight: 64)
            .background(on ? Color.accentColor : Color.primary.opacity(0.08),
                        in: RoundedRectangle(cornerRadius: Corner.medium, style: .continuous))
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityAddTraits(on ? .isSelected : [])
    }
}

/// A setting with a menu, in the text size and color of the panel.
private struct PanelMenu<Value: Hashable>: View {
    let title: String
    let value: String
    @Binding var selection: Value
    let choices: [(Value, String)]
    @Environment(\.dynamicTypeSize) private var typeSize

    var body: some View {
        let menu = Menu {
            Picker(title, selection: $selection) {
                ForEach(choices, id: \.0) { Text(verbatim: $0.1).tag($0.0) }
            }
        } label: {
            HStack(spacing: 6) {
                Text(verbatim: value).monospacedDigit().lineLimit(1)
                Image(systemName: "chevron.up.chevron.down").font(.caption)
            }
            .foregroundStyle(.secondary)
            .frame(minHeight: 44)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityLabel(title)
        .accessibilityValue(value)

        Group {
            if typeSize.isAccessibilitySize {
                VStack(alignment: .leading, spacing: 2) {
                    Text(title)
                    menu
                }
            } else {
                HStack(spacing: 12) {
                    Text(title)
                    Spacer(minLength: 0)
                    menu
                }
            }
        }
        .font(.subheadline)
    }
}

// MARK: - Control center

enum PowerAction: String, Identifiable {
    case sleep, reboot

    var id: String { rawValue }

    var title: String {
        switch self {
        case .sleep: return mobileActionLabel("让电脑睡眠？", "Put the computer to sleep?")
        case .reboot: return mobileActionLabel("重启电脑？", "Restart the computer?")
        }
    }

    var button: String {
        switch self {
        case .sleep: return mobileActionLabel("睡眠", "Sleep")
        case .reboot: return mobileActionLabel("重启", "Restart")
        }
    }

    var message: String {
        switch self {
        case .sleep: return mobileActionLabel("电脑睡眠后连接会断开，之后可以在设备列表里唤醒它。", "The connection ends when the computer sleeps. You can wake it from the device list.")
        case .reboot: return mobileActionLabel("电脑会马上重启，没保存的文档可能丢失。", "The computer restarts at once. Unsaved documents may be lost.")
        }
    }
}

struct ControlPanel: View {
    let peer: PeerDevice
    let route: String
    /// Nil where the way to the computer is fixed.
    let line: LineStatusModel?
    let pick: (StreamLine) -> Void
    let locked: Bool
    @Binding var options: StreamSessionOptions
    let core: Bool
    let micActive: Bool
    let micBusy: Bool
    let micDevice: String
    let micLevel: Float
    let toggleMic: () -> Void
    let baseURL: String
    let trustToken: String
    let open: (StreamTool) -> Void
    let unlock: (_ askAgain: Bool) -> Void
    let power: (PowerAction) -> Void
    let disconnect: () -> Void
    let notice: (String) -> Void
    var panelWidth: CGFloat = 360
    @Environment(\.dynamicTypeSize) private var typeSize

    var body: some View {
        let compact = typeSize >= .xxLarge || panelWidth < 310
        VStack(spacing: 14) {
            VStack(spacing: 2) {
                Text(peer.hostname).font(.headline).lineLimit(1)
                Text([route, line?.note?.text].compactMap { $0 }.joined(separator: " · "))
                    .font(.caption.monospacedDigit()).foregroundStyle(.secondary).multilineTextAlignment(.center)
            }
            .accessibilityElement(children: .combine)
            if let line {
                let picker = Picker(mobileActionLabel("线路", "Route"), selection: Binding(get: { line.line }, set: pick)) {
                    ForEach(StreamLine.choices(addresses: peer.direct_addrs)) { Text($0.title).tag($0) }
                }
                .accessibilityIdentifier("stream.line")
                if typeSize.isAccessibilitySize {
                    VStack(alignment: .leading, spacing: 2) {
                        Text(mobileActionLabel("线路", "Route")).font(.subheadline)
                        picker.pickerStyle(.menu)
                    }
                } else if compact {
                    HStack {
                        Text(mobileActionLabel("线路", "Route")).font(.subheadline)
                        Spacer()
                        picker.pickerStyle(.menu)
                    }
                } else {
                    picker.pickerStyle(.segmented)
                }
            }
            if core {
                micRow
            }
            // One grid of four columns, two under large text / narrow panels, or single column at AX3+ narrow.
            if typeSize >= .accessibility3 && panelWidth < 340 {
                VStack(spacing: 8) {
                    privacy; phoneSound; computerSound; lock
                    terminal; files; clipboard; tasks
                    sleep; restart; end
                }
            } else {
                Grid(horizontalSpacing: 8, verticalSpacing: 8) {
                    if compact {
                        GridRow { privacy; phoneSound }
                        GridRow { computerSound; lock }
                        GridRow { terminal; files }
                        GridRow { clipboard; tasks }
                        GridRow { sleep; restart }
                        GridRow { end.gridCellColumns(2) }
                    } else {
                        GridRow { privacy; phoneSound; computerSound; lock }
                        GridRow { terminal; files; clipboard; tasks }
                        GridRow { sleep; end.gridCellColumns(2); restart }
                    }
                }
            }
        }
    }

    private var privacy: some View {
        PanelTile(icon: "eye.slash", title: mobileActionLabel("防窥", "Privacy"), on: options.privacyScreen, action: togglePrivacy)
    }

    private var micRow: some View {
        let stackMic = typeSize.isAccessibilitySize || panelWidth < 310
        let micIcon = ZStack {
            Circle()
                .fill(micActive ? Color.red : Color.primary.opacity(0.10))
                .frame(width: 36, height: 36)
                .scaleEffect(micActive ? 1.0 + CGFloat(micLevel) * 0.14 : 1.0)
                .animation(.easeOut(duration: 0.1), value: micLevel)
            Image(systemName: micActive ? "mic.fill" : "mic")
                .font(.system(size: 16, weight: .semibold))
                .foregroundStyle(micActive ? Color.white : Color.primary)
        }
        let micText = VStack(alignment: .leading, spacing: 2) {
            Text(micActive
                 ? mobileActionLabel("正在接管电脑麦克风", "Using phone as computer mic")
                 : mobileActionLabel("接管电脑麦克风", "Use phone as computer mic"))
                .font(.subheadline.weight(.medium))
                .foregroundStyle(.primary)
                .lineLimit(2)
                .minimumScaleFactor(0.85)
            Text(micActive
                 ? (micDevice.isEmpty
                    ? mobileActionLabel("点击关闭并恢复原麦克风", "Tap to stop and restore")
                    : micDevice)
                 : mobileActionLabel("打开后对手机说话即输入到电脑", "Speak into phone as the computer's mic"))
                .font(.caption)
                .foregroundStyle(.secondary)
                .lineLimit(2)
        }
        let micAction: some View = Group {
            if micBusy {
                ProgressView().controlSize(.small)
            } else {
                Text(micActive ? mobileActionLabel("关闭", "Stop") : mobileActionLabel("开启", "Start"))
                    .font(.caption.weight(.semibold))
                    .lineLimit(1)
                    .foregroundStyle(micActive ? Color.white : Color.primary)
                    .padding(.horizontal, 12)
                    .padding(.vertical, 6)
                    .background(micActive ? Color.red : Color.primary.opacity(0.10), in: Capsule())
            }
        }
        return Button {
            UIImpactFeedbackGenerator(style: .light).impactOccurred()
            toggleMic()
        } label: {
            Group {
                if stackMic {
                    VStack(alignment: .leading, spacing: 8) {
                        HStack(alignment: .top, spacing: 10) {
                            micIcon
                            micText
                        }
                        HStack {
                            Spacer(minLength: 0)
                            micAction
                        }
                    }
                } else {
                    HStack(spacing: 12) {
                        micIcon
                        micText
                        Spacer(minLength: 4)
                        micAction
                    }
                }
            }
            .padding(.horizontal, 12)
            .padding(.vertical, 10)
            .background(
                (micActive ? Color.red.opacity(0.14) : Color.primary.opacity(0.08)),
                in: RoundedRectangle(cornerRadius: Corner.medium, style: .continuous)
            )
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .disabled(micBusy)
        .accessibilityLabel(mobileActionLabel("接管电脑麦克风", "Use phone as computer mic"))
        .accessibilityValue(micActive ? mobileActionLabel("已开启", "On") : mobileActionLabel("未开启", "Off"))
        .accessibilityIdentifier("stream.mic")
    }

    private var phoneSound: some View {
        PanelTile(icon: options.localAudioMuted ? "speaker.slash" : "speaker.wave.2",
                  title: mobileActionLabel("\(deviceWord)静音", "Mute \(deviceWord)"), on: options.localAudioMuted) {
            options.localAudioMuted.toggle()
        }
    }

    private var computerSound: some View {
        PanelTile(icon: options.hostAudioMuted ? "speaker.slash" : "speaker.wave.2",
                  title: mobileActionLabel("电脑静音", "Mute computer"), on: options.hostAudioMuted, action: toggleComputerSound)
    }

    @ViewBuilder
    private var lock: some View {
        let tile = PanelTile(icon: locked ? "lock.open" : "lock",
                             title: locked ? mobileActionLabel("解锁", "Unlock") : mobileActionLabel("锁屏", "Lock")) {
            if locked { unlock(false) } else {
                send("lock", done: mobileActionLabel("已锁屏", "Locked"))
            }
        }
        if peer.isWindows {
            tile.contextMenu {
                Button { unlock(false) } label: { Label(mobileActionLabel("解锁", "Unlock"), systemImage: "lock.open") }
                Button { unlock(true) } label: { Label(mobileActionLabel("重新输入密码", "Enter the password again"), systemImage: "key") }
                if KeychainPasswordStore.hasSavedPassword(for: peer.endpoint_id) {
                    Button(role: .destructive) {
                        KeychainPasswordStore.delete(for: peer.endpoint_id)
                        notice(mobileActionLabel("已清除保存的密码", "Saved password removed"))
                    } label: { Label(mobileActionLabel("清除保存的密码", "Remove saved password"), systemImage: "trash") }
                }
            }
        } else {
            tile
        }
    }

    private var terminal: some View {
        PanelTile(icon: "terminal", title: mobileActionLabel("终端", "Terminal")) { open(.terminal) }
    }

    private var files: some View {
        PanelTile(icon: "folder", title: mobileActionLabel("文件", "Files")) { open(.files) }
    }

    private var clipboard: some View {
        PanelTile(icon: "clipboard", title: mobileActionLabel("剪贴板", "Clipboard")) { open(.clipboard) }
    }

    private var tasks: some View {
        let title = peer.isMacOS ? mobileActionLabel("活动监视器", "Activity Monitor") : mobileActionLabel("任务管理器", "Task Manager")
        return PanelTile(icon: "cpu", title: title) {
            send("taskmgr", done: mobileActionLabel("已在电脑上打开\(title)", "\(title) opened"))
        }
    }

    private var sleep: some View {
        bottom(PowerAction.sleep.button) { power(.sleep) }
    }

    private var restart: some View {
        bottom(PowerAction.reboot.button) { power(.reboot) }
    }

    private var end: some View {
        bottom(mobileActionLabel("断开", "Disconnect"), red: true, action: disconnect)
            .accessibilityIdentifier("stream.disconnect")
    }

    private func bottom(_ title: String, red: Bool = false, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Text(title)
                .font(.subheadline.weight(red ? .semibold : .regular)).lineLimit(1).minimumScaleFactor(0.7)
                .foregroundStyle(red ? Color.white : Color.primary)
                .frame(maxWidth: .infinity, minHeight: 48)
                .background(red ? Color(red: 0.86, green: 0.21, blue: 0.19) : Color.primary.opacity(0.08),
                            in: RoundedRectangle(cornerRadius: Corner.medium, style: .continuous))
                .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
    }

    private func send(_ action: String, done: String) {
        Task {
            do {
                try await RustCoreBridge.sendSystemAction(baseURL: baseURL, trustToken: trustToken, action: action, enabled: nil)
                notice(done)
            } catch {
                notice(mobileActionLabel("没有成功：\(error.localizedDescription)", "That did not work: \(error.localizedDescription)"))
            }
        }
    }

    private func togglePrivacy() {
        let next = !options.privacyScreen
        options.privacyScreen = next
        Task {
            do {
                if core { try await RustCoreBridge.coreSetPrivacy(enabled: next) }
                else { try await RustCoreBridge.setPrivacy(baseURL: baseURL, trustToken: trustToken, enabled: next) }
                notice(next ? mobileActionLabel("防窥已开启", "Privacy on") : mobileActionLabel("防窥已关闭", "Privacy off"))
            } catch {
                options.privacyScreen = !next
                notice(mobileActionLabel("防窥没有切换：\(error.localizedDescription)", "Could not change privacy: \(error.localizedDescription)"))
            }
        }
    }

    private func toggleComputerSound() {
        let next = !options.hostAudioMuted
        options.hostAudioMuted = next
        Task {
            do {
                try await RustCoreBridge.sendSystemAction(baseURL: baseURL, trustToken: trustToken, action: "mute_host", enabled: next)
                notice(next ? mobileActionLabel("电脑已静音", "Computer muted") : mobileActionLabel("电脑已恢复声音", "Computer sound on"))
            } catch {
                options.hostAudioMuted = !next
                notice(mobileActionLabel("电脑的声音没有切换：\(error.localizedDescription)", "Could not change the computer’s sound: \(error.localizedDescription)"))
            }
        }
    }
}

extension StreamLine {
    var title: String {
        switch self {
        case .auto: return mobileActionLabel("自动", "Auto")
        case .direct: return mobileActionLabel("直连", "Direct")
        case .tailscale: return "Tailscale"
        case .relay: return mobileActionLabel("中继", "Relay")
        }
    }
}

extension LineStatusModel.Note {
    var text: String {
        switch self {
        case .switching(let line): return mobileActionLabel("正在切换到\(line.title)…", "switching to \(line.title)…")
        case .failed(let line): return mobileActionLabel("\(line.title)没有接通", "\(line.title) did not connect")
        case .tryingDirect: return mobileActionLabel("正在尝试直连…", "trying a direct route…")
        case .directLoses(let percent): return mobileActionLabel("直连丢包 \(percent)%", "direct route loses \(percent)%")
        case .directIsSlower: return mobileActionLabel("直连更慢", "direct route is slower")
        case .noDirect: return mobileActionLabel("无法直连", "no direct route")
        }
    }
}

enum StreamTool: Int, Identifiable {
    case terminal, files, clipboard, gestures
    var id: Int { rawValue }
}

struct UnlockSheet: View {
    /// The saved password was sent and the computer stayed locked.
    var refused = false
    let submit: (_ password: String, _ save: Bool) -> Void
    @Environment(\.dismiss) private var dismiss
    @Environment(\.dynamicTypeSize) private var typeSize
    @State private var password = ""
    @State private var save = true
    @FocusState private var typing: Bool

    var body: some View {
        NavigationStack {
            Form {
                Section {
                    SecureField(mobileActionLabel("密码或 PIN", "Password or PIN"), text: $password)
                        .textContentType(.password)
                        .focused($typing)
                        .submitLabel(.go)
                        .onSubmit(send)
                    Toggle(mobileActionLabel("保存在这台设备上，下次自动解锁", "Save on this device and unlock automatically"), isOn: $save)
                } header: {
                    Text(mobileActionLabel("Windows 登录密码", "Windows password"))
                } footer: {
                    if refused {
                        Text(mobileActionLabel("用保存的密码没能解锁，请重新输入。", "The saved password did not unlock the computer. Enter it again."))
                    }
                }
                Button(action: send) {
                    Text(mobileActionLabel("解锁", "Unlock")).font(.headline).frame(maxWidth: .infinity)
                }
                .disabled(password.isEmpty)
            }
            .navigationTitle(mobileActionLabel("解锁电脑", "Unlock computer"))
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button(mobileActionLabel("取消", "Cancel")) { dismiss() }
                }
            }
        }
        .presentationDetents(typeSize.isAccessibilitySize ? [.large] : [.medium, .large])
        .onAppear { typing = true }
    }

    private func send() {
        guard !password.isEmpty else { return }
        dismiss()
        submit(password, save)
    }
}

// MARK: - Input

struct InputPanel: View {
    let landscape: Bool
    @Binding var mode: TouchControlMode
    @Binding var zoomEnabled: Bool
    @Binding var zoomScale: Double
    let showGestures: () -> Void
    let showTutorial: () -> Void
    var panelWidth: CGFloat = 360
    @AppStorage(TapMagnet.key) private var magnet = true
    @AppStorage(AutoFocus.followKey) private var follow = true
    @AppStorage(AutoFocus.followStyleKey) private var followStyle = FollowStyle.always
    @Environment(\.dynamicTypeSize) private var typeSize

    var body: some View {
        let compact = typeSize >= .xxLarge || panelWidth < 310
        VStack(spacing: 14) {
            let modePicker = Picker(mobileActionLabel("操作方式", "Input mode"), selection: $mode) {
                ForEach(TouchControlMode.allCases, id: \.rawValue) { mode in
                    Text(mode.name(landscape: landscape)).tag(mode)
                }
            }
            if typeSize.isAccessibilitySize {
                VStack(alignment: .leading, spacing: 2) {
                    Text(mobileActionLabel("操作方式", "Input mode")).font(.subheadline)
                    modePicker.pickerStyle(.menu)
                }
            } else if compact {
                HStack {
                    Text(mobileActionLabel("操作方式", "Input mode")).font(.subheadline)
                    Spacer()
                    modePicker.pickerStyle(.menu)
                }
            } else {
                modePicker.pickerStyle(.segmented)
            }
            if mode != .directTouch { PointerSpeedRow() }
            ScrollSpeedRow(mode: mode).id(mode)
            zoomWhileWorking
            if typeSize >= .accessibility3 && panelWidth < 340 {
                VStack(spacing: 8) {
                    PanelTile(icon: "cursorarrow.motionlines", title: follow ? followStyle.title : mobileActionLabel("跟随鼠标", "Follow the mouse"), on: follow) { follow.toggle() }
                    PanelTile(icon: "scope", title: mobileActionLabel("吸附小按钮", "Reach small buttons"), on: magnet) { magnet.toggle() }
                    PanelTile(icon: "hand.draw", title: mobileActionLabel("手势说明", "Gestures"), action: showGestures)
                    PanelTile(icon: "sparkles", title: mobileActionLabel("使用教程", "Tutorial"), action: showTutorial)
                }
            } else {
                VStack(spacing: 8) {
                    HStack(spacing: 8) {
                        PanelTile(icon: "cursorarrow.motionlines", title: follow ? followStyle.title : mobileActionLabel("跟随鼠标", "Follow the mouse"), on: follow) { follow.toggle() }
                            .contextMenu {
                                ForEach(FollowStyle.allCases, id: \.self) { style in
                                    Button {
                                        followStyle = style
                                        follow = true
                                    } label: {
                                        if follow && followStyle == style { Label(style.title, systemImage: "checkmark") } else { Text(style.title) }
                                        Text(style.detail)
                                    }
                                }
                            }
                        PanelTile(icon: "scope", title: mobileActionLabel("吸附小按钮", "Reach small buttons"), on: magnet) { magnet.toggle() }
                    }
                    HStack(spacing: 8) {
                        PanelTile(icon: "hand.draw", title: mobileActionLabel("手势说明", "Gestures"), action: showGestures)
                        PanelTile(icon: "sparkles", title: mobileActionLabel("使用教程", "Tutorial"), action: showTutorial)
                    }
                }
            }
        }
    }

    private var zoomWhileWorking: some View {
        let value = zoomEnabled ? zoomScale : 1
        let title = mobileActionLabel("操作时放大", "Zoom while working")
        return ValueSlider(title: title, text: zoomEnabled ? value.formatted() + "×" : mobileActionLabel("关闭", "Off")) {
            Slider(value: Binding(get: { value }, set: { next in
                zoomEnabled = next > 1
                if next > 1 { zoomScale = next }
            }), in: 1...2, step: 0.25) { Text(title) }
        }
    }
}

/// A name, the current value, and a slider under both.
struct ValueSlider<Control: View>: View {
    let title: String
    let text: String
    @ViewBuilder let control: Control

    var body: some View {
        VStack(alignment: .leading, spacing: 2) {
            HStack {
                Text(title)
                Spacer()
                Text(verbatim: text).monospacedDigit().foregroundStyle(.secondary)
            }
            .font(.subheadline)
            .accessibilityHidden(true)
            control.accessibilityValue(text)
        }
    }
}

struct FollowPointerRow: View {
    @AppStorage(AutoFocus.followKey) private var enabled = true
    @AppStorage(AutoFocus.followStyleKey) private var style = FollowStyle.always

    var body: some View {
        Picker(mobileActionLabel("放大时跟随鼠标", "Follow the mouse when enlarged"), selection: Binding<FollowStyle?>(
            get: { enabled ? style : nil },
            set: { next in
                enabled = next != nil
                if let next { style = next }
            }
        )) {
            ForEach(FollowStyle.allCases, id: \.self) { Text($0.title).tag(FollowStyle?.some($0)) }
            Text(mobileActionLabel("关闭", "Off")).tag(FollowStyle?.none)
        }
    }
}

extension FollowStyle {
    var title: String {
        self == .always ? mobileActionLabel("始终跟随", "Always follow") : mobileActionLabel("靠边时跟随", "Follow at the edge")
    }

    var detail: String {
        self == .always ? mobileActionLabel("画面跟着鼠标一起移动", "The picture moves together with the mouse")
            : mobileActionLabel("鼠标靠近边缘时才移动画面", "Moves the picture when the mouse gets close to the edge")
    }
}

/// The same setting on the home screen and while connected.
struct TapMagnetRow: View {
    @AppStorage(TapMagnet.key) private var enabled = true

    var body: some View {
        Toggle(mobileActionLabel("吸附小按钮", "Reach small buttons"), isOn: $enabled)
    }
}

struct PointerSpeedRow: View {
    @AppStorage(PointerSpeed.key) private var speed = 1.0

    var body: some View {
        let title = mobileActionLabel("鼠标速度", "Mouse speed")
        ValueSlider(title: title, text: speed.formatted(.number.precision(.fractionLength(0...2))) + "×") {
            Slider(value: $speed, in: PointerSpeed.range, step: 0.25) { Text(title) }
        }
    }
}

/// The speed of the input mode in use. The other modes keep theirs.
struct ScrollSpeedRow: View {
    @AppStorage private var speed: Double

    init(mode: TouchControlMode) {
        _speed = AppStorage(wrappedValue: ScrollSpeed.standard(mode), ScrollSpeed.key(mode))
    }

    var body: some View {
        let title = mobileActionLabel("滚动速度", "Scroll speed")
        ValueSlider(title: title, text: speed.formatted(.number.precision(.fractionLength(0...2))) + "×") {
            Slider(value: $speed, in: ScrollSpeed.range, step: 0.25) { Text(title) }
        }
    }
}

// MARK: - Display

struct DisplayPanel: View {
    let peer: PeerDevice
    let core: Bool
    let guest: Bool
    let activeDisplay: String?
    let canvas: CGSize
    let landscape: Bool
    let zoom: CGFloat
    @Binding var switching: Bool
    let baseURL: String
    let trustToken: String
    @Binding var options: StreamSessionOptions
    @Binding var fitWindow: Bool
    @Binding var snapshot: CoreDisplaysSnapshotModel?
    let setZoom: (CGFloat) -> Void
    let fill: () -> Void
    let showAll: () -> Void
    let select: (RemoteDisplayInfo) -> Void
    var panelWidth: CGFloat = 360
    @Environment(\.dynamicTypeSize) private var typeSize
    let restart: () -> Void
    let notice: (String) -> Void
    @State private var scales: [UInt32] = [100, 125, 150, 175, 200]
    @AppStorage(PictureFilter.lookKey) private var look = PictureFilter.Look.original
    @AppStorage(PictureFilter.strengthKey) private var strength = PictureFilter.standardStrength
    @AppStorage(StreamBackdrop.key) private var backdrop = StreamBackdrop.gray

    private static let resolutions = ["3024x1890", "2560x1600", "1920x1200", "1920x1080", "1280x720"]
    /// Fitted virtual-display long-edge presets so users can choose bigger text or more workspace under Fit phone/iPad.
    private static let fitLimits: [(limit: Int, zh: String, en: String)] = [
        (1120, "超大字", "Largest text"),
        (1440, "大字", "Large text"),
        (2400, "标准 Retina", "Standard Retina"),
        (2560, "清晰 Retina", "Sharp Retina"),
        (3024, "超清 Retina", "Ultra Retina")
    ]

    private var supportsVirtual: Bool { core && snapshot?.supports_virtual_display != false }
    private var supportsPrivacy: Bool { core && (snapshot?.supports_privacy_screen ?? peer.isWindows) }
    private var canFit: Bool { supportsVirtual && options.displayMode.usesVirtualDisplay }

    var body: some View {
        VStack(spacing: 14) {
            if let displays = snapshot?.displays, !displays.isEmpty { cards(displays) }
            VStack(spacing: 10) {
                if supportsVirtual {
                    let shapePicker = Picker(mobileActionLabel("画面比例", "Picture shape"), selection: Binding(get: { canFit && fitWindow }, set: fit)) {
                        Text(mobileActionLabel("适应\(deviceWord)", "Fit \(deviceWord)")).tag(true)
                        Text(mobileActionLabel("原始比例", "Original")).tag(false)
                    }
                    if typeSize.isAccessibilitySize {
                        VStack(alignment: .leading, spacing: 2) {
                            Text(mobileActionLabel("画面比例", "Picture shape")).font(.subheadline)
                            shapePicker.pickerStyle(.menu)
                        }
                    } else if typeSize >= .xxLarge || panelWidth < 310 {
                        HStack {
                            Text(mobileActionLabel("画面比例", "Picture shape")).font(.subheadline)
                            Spacer()
                            shapePicker.pickerStyle(.menu)
                        }
                    } else {
                        shapePicker.pickerStyle(.segmented)
                    }
                }
                let presetPicker = Picker(mobileActionLabel("画质", "Quality"), selection: $options.preset) {
                    ForEach(StreamPreset.allCases) { Text($0.title).tag($0) }
                }
                .onChange(of: options.preset, perform: apply)
                if typeSize.isAccessibilitySize {
                    VStack(alignment: .leading, spacing: 2) {
                        Text(mobileActionLabel("画质", "Quality")).font(.subheadline)
                        presetPicker.pickerStyle(.menu)
                    }
                } else if typeSize >= .xxLarge || panelWidth < 310 {
                    HStack {
                        Text(mobileActionLabel("画质", "Quality")).font(.subheadline)
                        Spacer()
                        presetPicker.pickerStyle(.menu)
                    }
                } else {
                    presetPicker.pickerStyle(.segmented)
                }
                VStack(alignment: .leading, spacing: 6) {
                    Text(mobileActionLabel("帧率 (fps)", "Frame rate (fps)"))
                        .font(.subheadline)
                        .lineLimit(2)
                    Picker(mobileActionLabel("帧率", "Frame rate"), selection: Binding(
                        get: { options.fps },
                        set: { applyFps($0) }
                    )) {
                        ForEach(StreamQualityChoices.fpsOptions, id: \.self) { fps in
                            Text(verbatim: "\(fps)").tag(fps)
                        }
                    }
                    .pickerStyle(.segmented)
                    .accessibilityIdentifier("stream.fps")
                }
                PanelMenu(
                    title: mobileActionLabel("码率", "Bitrate"),
                    value: StreamQualityChoices.bitrateLabel(options.bitrateKbps),
                    selection: Binding(
                        get: { options.bitrateKbps },
                        set: { next in
                            options.bitrateKbps = next
                            options.preset = .custom
                            options.saveAsDefaults()
                        }
                    ),
                    choices: StreamQualityChoices.bitrateOptions.map { ($0, StreamQualityChoices.bitrateLabel($0)) }
                )
            }
            zoomSlider
            Divider()
            details
        }
        .task(id: core) {
            refresh()
            guard peer.isWindows, let scale = try? await RustCoreBridge.getDisplayScale(baseURL: baseURL, trustToken: trustToken),
                  !Task.isCancelled else { return }
            if let percent = scale.percent, options.dpiPercent != percent { options.dpiPercent = percent }
            if let available = scale.available, !available.isEmpty { scales = available.filter { (100...250).contains($0) } }
        }
        .onChange(of: activeDisplay) { _ in refresh() }
    }

    // MARK: Displays

    private var physicalDisplay: RemoteDisplayInfo? {
        let real = snapshot?.displays?.filter { !$0.is_virtual } ?? []
        return real.first(where: { $0.id == options.targetDisplayId })
            ?? real.first(where: { $0.is_primary })
            ?? real.first
    }

    /// The picture can only take the shape of this device on the virtual display, and that one is
    /// then the only display: the computer's own are dark until the session ends.
    private func fit(_ on: Bool) {
        let previousFit = fitWindow
        fitWindow = on
        if on {
            apply(.superScreen, onFailure: { fitWindow = previousFit })
        } else if options.displayMode.usesVirtualDisplay {
            options.targetDisplayId = physicalDisplay?.id
            apply(.physical, onFailure: { fitWindow = previousFit })
        }
    }

    /// In place of the virtual display, not beside it. "Both" stays a choice in the menu below.
    private func useOwn(_ display: RemoteDisplayInfo) {
        guard core, !display.is_virtual else { return setEnabled(display, true) }
        options.targetDisplayId = display.id
        apply(.physical, then: {
            // Windows may number the displays anew.
            guard let shown = snapshot?.visibleDisplays,
                  let same = shown.first(where: { $0.id == display.id }) ?? shown.first(where: { $0.name == display.name }),
                  same.id != snapshot?.active_display_id else { return }
            select(same)
        })
    }

    private func cards(_ displays: [RemoteDisplayInfo]) -> some View {
        let all = !guest && (snapshot?.visibleDisplays.count ?? 0) > 1
        return ViewThatFits(in: .horizontal) {
            HStack(alignment: .top, spacing: 12) { cardRow(displays, all: all) }
            ScrollView(.horizontal, showsIndicators: false) {
                HStack(alignment: .top, spacing: 12) { cardRow(displays, all: all) }
            }
        }
        .frame(maxWidth: .infinity)
        .disabled(switching)
        .opacity(switching ? 0.5 : 1)
    }

    @ViewBuilder
    private func cardRow(_ displays: [RemoteDisplayInfo], all: Bool) -> some View {
        ForEach(displays) { display in
            let active = snapshot?.active_display_id == display.id
            Button { display.isEnabled ? select(display) : useOwn(display) } label: {
                card(display.name.isEmpty ? display.id : display.name,
                     display.isEnabled ? "\(display.width) × \(display.height)" : mobileActionLabel("已停用", "Off"),
                     active: active) {
                    Image(systemName: display.is_virtual ? "rectangle.dashed" : "display")
                }
            }
            .opacity(display.isEnabled ? 1 : 0.5)
            .disabled(display.id.isEmpty || active)
            .accessibilityIdentifier("display." + display.id)
            .accessibilityAddTraits(active ? .isSelected : [])
            .contextMenu {
                if core, displays.count > 1, !display.is_primary {
                    Button { setEnabled(display, !display.isEnabled) } label: {
                        display.isEnabled ? Label(mobileActionLabel("停用这台显示器", "Turn this display off"), systemImage: "rectangle.slash")
                            : Label(mobileActionLabel("启用这台显示器", "Turn this display on"), systemImage: "display")
                    }
                }
            }
        }
        if supportsVirtual, !guest, !options.displayMode.usesVirtualDisplay {
            Button { apply(.superScreen) } label: {
                card(mobileActionLabel("虚拟显示器", "Virtual"),
                     fitWindow ? mobileActionLabel("适应\(deviceWord)", "Fit \(deviceWord)") : mobileActionLabel("已停用", "Off"),
                     active: false) {
                    Image(systemName: "rectangle.dashed")
                }
            }
            .opacity(0.5)
            .accessibilityIdentifier("display.virtual")
        }
        if all {
            Button(action: showAll) {
                card(mobileActionLabel("全部", "All"), mobileActionLabel("\(snapshot?.visibleDisplays.count ?? 0) 台显示器", "\(snapshot?.visibleDisplays.count ?? 0) displays"), active: false) {
                    Image(systemName: "rectangle.split.2x1")
                }
            }
        }
    }

    private func card<Icon: View>(_ name: String, _ detail: String, active: Bool, @ViewBuilder icon: () -> Icon) -> some View {
        let shape = RoundedRectangle(cornerRadius: Corner.medium, style: .continuous)
        return VStack(spacing: 4) {
            icon()
                .font(.system(size: 22, weight: .regular))
                .frame(width: 112, height: 60)
                .background(Color.primary.opacity(0.08), in: shape)
                .overlay { if active { shape.strokeBorder(Color.accentColor, lineWidth: 2) } }
            Text(name).font(.caption.weight(active ? .semibold : .regular))
                .multilineTextAlignment(.center)
            Text(detail).font(.caption.monospacedDigit()).foregroundStyle(.secondary)
                .multilineTextAlignment(.center)
        }
        .lineLimit(typeSize.isAccessibilitySize ? 2 : 1)
        .frame(minWidth: 112, maxWidth: typeSize.isAccessibilitySize ? 180 : 112)
        .foregroundStyle(.primary)
        .contentShape(Rectangle())
        .accessibilityElement(children: .combine)
    }

    private func refresh() {
        guard core, let next = RustCoreBridge.coreGetDisplays(), next.ok else { return }
        snapshot = next
        if let mode = next.display_mode.flatMap(DisplayModeOption.init), options.displayMode != mode { options.displayMode = mode }
        if let privacy = next.privacy_screen, options.privacyScreen != privacy { options.privacyScreen = privacy }
        if let active = next.active_display_id, !active.isEmpty, options.targetDisplayId != active { options.targetDisplayId = active }
    }

    private func setEnabled(_ display: RemoteDisplayInfo, _ enabled: Bool) {
        Task {
            do {
                try await RustCoreBridge.coreSetDisplayEnabled(displayId: display.id, enabled: enabled)
                try? await Task.sleep(nanoseconds: 300_000_000)
                refresh()
            } catch {
                notice(mobileActionLabel("显示器没有切换：\(error.localizedDescription)", "Could not change the display: \(error.localizedDescription)"))
            }
        }
    }

    // MARK: Zoom

    private var zoomSlider: some View {
        let title = mobileActionLabel("缩放", "Zoom")
        return ValueSlider(title: title, text: String(format: "%.1f×", zoom)) {
            HStack(spacing: 4) {
                end("arrow.down.right.and.arrow.up.left", mobileActionLabel("显示完整画面", "Show the whole picture")) { setZoom(1) }
                Slider(value: Binding(get: { Double(zoom) }, set: { setZoom(CGFloat($0)) }), in: 1...5) { Text(title) }
                end("arrow.up.left.and.arrow.down.right", mobileActionLabel("填满", "Fill the screen"), action: fill)
            }
        }
    }

    private func end(_ icon: String, _ label: String, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Image(systemName: icon).font(.system(size: 15, weight: .medium)).frame(width: 44, height: 44).contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityLabel(label)
    }

    // MARK: Details

    private var details: some View {
        VStack(spacing: 0) {
            let modes = DisplayModeOption.allCases.filter {
                (!$0.usesVirtualDisplay || supportsVirtual) && ($0 != .physicalPrivacy || supportsPrivacy)
            }
            if core, modes.count > 1 {
                PanelMenu(title: mobileActionLabel("使用的显示器", "Display to use"), value: options.displayMode.title,
                          selection: Binding(get: { options.displayMode }, set: apply),
                          choices: modes.map { ($0, $0.title) })
            }
            if canFit && fitWindow {
                let currentLimit = max(options.resolutionWidth, options.resolutionHeight)
                let currentFitted = DesktopSize.matching(
                    canvas: canvas,
                    landscape: landscape,
                    separate: options.touchMode == .trackpadRelative,
                    limit: currentLimit
                )
                let selectedLimit = Self.fitLimits.min(by: { abs($0.limit - currentLimit) < abs($1.limit - currentLimit) })?.limit ?? 2400
                let valueLabel = currentFitted.map { "\($0.width) × \($0.height)" } ?? "\(currentLimit)p"
                PanelMenu(
                    title: mobileActionLabel("分辨率 / 文字大小", "Resolution & text size"),
                    value: valueLabel,
                    selection: Binding(get: { selectedLimit }, set: { nextLimit in
                        let fitted = DesktopSize.matching(
                            canvas: canvas,
                            landscape: landscape,
                            separate: options.touchMode == .trackpadRelative,
                            limit: nextLimit
                        )
                        options.resolutionWidth = fitted?.width ?? nextLimit
                        options.resolutionHeight = fitted?.height ?? (nextLimit * 9 / 16)
                        options.preset = .custom
                        options.saveAsDefaults()
                        applySize()
                    }),
                    choices: Self.fitLimits.map { item in
                        let dim = DesktopSize.matching(
                            canvas: canvas,
                            landscape: landscape,
                            separate: options.touchMode == .trackpadRelative,
                            limit: item.limit
                        ).map { " · \($0.width) × \($0.height)" } ?? ""
                        return (item.limit, mobileActionLabel(item.zh, item.en) + dim)
                    }
                )
            } else {
                PanelMenu(title: mobileActionLabel("分辨率", "Resolution"),
                          value: "\(options.resolutionWidth) × \(options.resolutionHeight)",
                          selection: Binding(get: { "\(options.resolutionWidth)x\(options.resolutionHeight)" }, set: { raw in
                              let size = raw.split(separator: "x").compactMap { Int($0) }
                              guard size.count == 2 else { return }
                              (options.resolutionWidth, options.resolutionHeight) = (size[0], size[1])
                              options.preset = .custom
                              options.saveAsDefaults()
                              applySize()
                          }),
                          choices: Self.resolutions.map { ($0, $0.replacingOccurrences(of: "x", with: " × ")) })
            }
            if peer.isWindows {
                PanelMenu(title: mobileActionLabel("电脑上的文字大小", "Text size on the computer"), value: "\(options.dpiPercent)%",
                          selection: Binding(get: { options.dpiPercent }, set: applyScale),
                          choices: scales.map { ($0, "\($0)%") })
            }
            filter
            PanelMenu(
                title: mobileActionLabel("边缘背景", "Edge backdrop"),
                value: backdrop.title,
                selection: $backdrop,
                choices: StreamBackdrop.allCases.map { ($0, $0.title) }
            )
            Toggle(isOn: Binding(get: { options.chroma444 }, set: {
                options.chroma444 = $0
                options.preset = .custom
                options.saveAsDefaults()
                restart()
            })) {
                Text(mobileActionLabel("彩色文字更清楚", "Sharper colored text")).font(.subheadline)
            }
            .frame(minHeight: 44)
            Button(action: refreshPicture) {
                Label(mobileActionLabel("刷新画面", "Refresh the picture"), systemImage: "arrow.clockwise")
                    .font(.subheadline).frame(maxWidth: .infinity, minHeight: 44).contentShape(Rectangle())
            }
            .buttonStyle(.plain)
        }
    }

    private var filter: some View {
        VStack(spacing: 4) {
            PanelMenu(title: mobileActionLabel("画面滤镜", "Display filter"), value: look.title,
                      selection: Binding(get: { look }, set: { look = $0; filterChanged() }),
                      choices: PictureFilter.Look.allCases.map { ($0, $0.title) })
            if look != .original {
                let title = mobileActionLabel("滤镜强度", "Filter intensity")
                ValueSlider(title: title, text: strength.formatted(.percent.precision(.fractionLength(0)))) {
                    Slider(value: Binding(get: { strength }, set: { strength = $0; filterChanged() }), in: 0.25...1, step: 0.05) { Text(title) }
                }
            }
        }
        .id("display.filter")
        .tutorialAnchor("display.filter")
    }

    private func filterChanged() {
        NotificationCenter.default.post(name: PictureFilter.changed, object: nil)
    }

    private var requested: DesktopSize {
        if options.displayMode.usesVirtualDisplay {
            if fitWindow,
               let fit = DesktopSize.matching(canvas: canvas, landscape: landscape, separate: options.touchMode == .trackpadRelative,
                                              limit: max(options.resolutionWidth, options.resolutionHeight)) {
                return fit
            }
            return DesktopSize(width: options.resolutionWidth, height: options.resolutionHeight)
        }
        if !fitWindow, let own = physicalDisplay, own.width >= 640, own.height >= 480 {
            return DesktopSize(width: max(options.resolutionWidth, Int(own.width)),
                               height: max(options.resolutionHeight, Int(own.height)))
        }
        return DesktopSize(width: options.resolutionWidth, height: options.resolutionHeight)
    }

    private func sendDisplay(scale: UInt32? = nil) async throws {
        var targetId: String? = nil
        if !(fitWindow && options.displayMode.usesVirtualDisplay) {
            targetId = options.targetDisplayId
            if !options.displayMode.usesVirtualDisplay,
               snapshot?.displays?.first(where: { $0.id == targetId })?.is_virtual == true {
                targetId = physicalDisplay?.id
                options.targetDisplayId = targetId
            }
        }
        let dpi: Int32 = {
            guard peer.isWindows else { return 0 }
            if let scale { return Int32(scale) }
            return options.displayMode.usesVirtualDisplay ? Int32(options.dpiPercent) : 0
        }()
        try await RustCoreBridge.coreSetDisplay(
            displayMode: options.displayMode.rawValue,
            targetDisplayId: targetId,
            width: UInt32(requested.width),
            height: UInt32(requested.height),
            fps: UInt32(options.fps),
            dpiPercent: dpi
        )
    }

    private func applyFps(_ next: Int) {
        options.fps = next
        options.preset = .custom
        options.saveAsDefaults()
        guard core else { restart(); return }
        Task {
            do { try await sendDisplay() } catch {
                notice(mobileActionLabel("帧率没有切换：\(error.localizedDescription)", "Could not change the frame rate: \(error.localizedDescription)"))
            }
        }
    }

    private func apply(_ preset: StreamPreset) {
        guard preset != .custom else {
            options.saveAsDefaults()
            return
        }
        let sharpnessChanged = options.chroma444 != preset.defaultChroma444
        options.fps = preset.defaultFps
        options.bitrateKbps = preset.defaultBitrateKbps
        (options.resolutionWidth, options.resolutionHeight) = preset.resolution
        options.dpiPercent = preset.scaling
        options.chroma444 = preset.defaultChroma444
        options.saveAsDefaults()
        guard core else { restart(); return }
        Task { try? await sendDisplay() }
        if sharpnessChanged { restart() }
    }

    private func apply(_ mode: DisplayModeOption) { apply(mode, then: {}, onFailure: {}) }

    private func apply(_ mode: DisplayModeOption, then done: @escaping () -> Void = {}, onFailure: @escaping () -> Void = {}) {
        let previous = options.displayMode
        let previousPrivacy = options.privacyScreen
        options.displayMode = mode
        options.privacyScreen = mode.hidesPhysicalDisplays
        switching = true
        Task {
            defer { switching = false }
            do {
                try await sendDisplay()
                refresh()
                done()
            } catch {
                options.displayMode = previous
                options.privacyScreen = previousPrivacy
                onFailure()
                notice(mobileActionLabel("显示器没有切换：\(error.localizedDescription)", "Could not change the display: \(error.localizedDescription)"))
            }
        }
    }

    private func applySize() {
        guard core else { restart(); return }
        switching = true
        Task {
            defer { switching = false }
            do { try await sendDisplay() } catch {
                notice(mobileActionLabel("分辨率没有切换：\(error.localizedDescription)", "Could not change the resolution: \(error.localizedDescription)"))
            }
        }
    }

    private func applyScale(_ percent: UInt32) {
        let previous = options.dpiPercent
        options.dpiPercent = percent
        Task {
            do {
                if core { try await sendDisplay(scale: percent) } else {
                    options.dpiPercent = try await RustCoreBridge.setDisplayScale(baseURL: baseURL, trustToken: trustToken, percent: percent).percent ?? percent
                }
            } catch {
                options.dpiPercent = previous
                notice(mobileActionLabel("文字大小没有切换：\(error.localizedDescription)", "Could not change the text size: \(error.localizedDescription)"))
            }
        }
    }

    private func refreshPicture() {
        guard core else { RustCoreBridge.requestIdrFrame(); return }
        Task { try? await RustCoreBridge.coreForceIdr() }
    }
}

extension PictureFilter.Look {
    var title: String {
        switch self {
        case .original: return mobileActionLabel("原画", "Original")
        case .sharpen: return mobileActionLabel("锐化", "Sharpen")
        case .warm: return mobileActionLabel("暖色", "Warm")
        case .dark: return mobileActionLabel("深色", "Dark")
        case .vivid: return mobileActionLabel("鲜艳", "Vivid")
        case .mono: return mobileActionLabel("单色", "Mono")
        }
    }
}
