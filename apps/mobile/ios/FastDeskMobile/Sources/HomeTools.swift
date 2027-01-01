import SwiftUI

/// The computer the Files and Tools pages work on, and one connection to it.
/// They need no picture, so they also work while the desktop is locked or paused.
@MainActor
final class WorkComputer: ObservableObject {
    @Published private(set) var tunnel: TunnelConnectionInfo?
    @Published private(set) var peer: PeerDevice?
    @Published private(set) var problem = ""
    private var request = 0

    func open(_ next: PeerDevice?, config: WorkspaceConfig, again: Bool = false) async {
        guard let next, next.online else { close(); peer = next; return }
        if !again, tunnel != nil, peer?.id == next.id { return }
        close()
        peer = next
        let own = request
        do {
            let found = try await RustCoreBridge.connectPeer(passphrase: config.passphrase, peer: next,
                inviteCode: config.inviteCode, workspaceRelayURL: config.relayURL)
            guard own == request else { RustCoreBridge.disconnectPeer(sessionId: found.session_id); return }
            tunnel = found
        } catch {
            guard own == request else { return }
            problem = mobileActionLabel("连不上 \(next.hostname)。", "Could not reach \(next.hostname).")
        }
    }

    func close() {
        request += 1
        problem = ""
        if let tunnel { RustCoreBridge.disconnectPeer(sessionId: tunnel.session_id) }
        tunnel = nil
    }
}

/// Chooses the computer for both pages.
struct ComputerPicker: View {
    let peers: [PeerDevice]
    @AppStorage("home.computer") private var chosen = ""

    static func current(_ peers: [PeerDevice], _ chosen: String) -> PeerDevice? {
        peers.first { $0.id == chosen } ?? peers.first(where: \.online) ?? peers.first
    }

    var body: some View {
        let now = Self.current(peers, chosen)
        Menu {
            Picker(mobileActionLabel("电脑", "Computer"), selection: Binding(get: { now?.id ?? "" }, set: { chosen = $0 })) {
                ForEach(peers) { peer in
                    Label(peer.hostname + (peer.online ? "" : mobileActionLabel("（离线）", " (offline)")),
                          systemImage: peer.isWindows ? "pc" : "desktopcomputer").tag(peer.id)
                }
            }
        } label: {
            HStack(spacing: 10) {
                Circle().fill(now?.online == true ? Color.green : Color.secondary).frame(width: 8, height: 8)
                Text(now?.hostname ?? mobileActionLabel("还没有电脑", "No computers yet")).font(.body.weight(.medium)).lineLimit(1)
                Spacer(minLength: 8)
                Image(systemName: "chevron.up.chevron.down").font(.footnote).foregroundStyle(.secondary)
            }
            .foregroundStyle(Color.primary)
            .frame(minHeight: 44)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .disabled(peers.isEmpty)
        .accessibilityLabel(mobileActionLabel("电脑", "Computer") + " " + (now?.hostname ?? ""))
    }
}

/// Shown instead of the content until the computer answers.
struct ComputerState: View {
    @ObservedObject var computer: WorkComputer
    let retry: () -> Void

    var body: some View {
        GeometryReader { geo in
            ScrollView(.vertical, showsIndicators: false) {
                VStack(spacing: geo.size.height < 180 ? 10 : 14) {
                    if computer.peer == nil {
                        Text(mobileActionLabel("先在「设备」页添加一台电脑。", "Add a computer on the Devices page first."))
                    } else if computer.peer?.online == false {
                        Text(mobileActionLabel("这台电脑离线。可以在「设备」页唤醒它。", "This computer is offline. You can wake it on the Devices page."))
                    } else if !computer.problem.isEmpty {
                        Text(verbatim: computer.problem)
                        Button(mobileActionLabel("重试", "Try again"), action: retry).mobileButton()
                    } else {
                        ProgressView()
                    }
                }
                .foregroundStyle(.secondary)
                .multilineTextAlignment(.center)
                .padding(geo.size.height < 180 ? 12 : 24)
                .frame(maxWidth: .infinity, minHeight: geo.size.height)
            }
            .dynamicTypeSize(geo.size.height < 190 ? ...DynamicTypeSize.accessibility1 : ...DynamicTypeSize.accessibility5)
        }
    }
}

struct FilesPage: View {
    let config: WorkspaceConfig
    let peers: [PeerDevice]
    @ObservedObject var computer: WorkComputer
    let retry: () -> Void

    var body: some View {
        NavigationStack {
            GeometryReader { geo in
                VStack(spacing: 0) {
                    ComputerPicker(peers: peers)
                        .padding(.horizontal, 20)
                        .dynamicTypeSize(geo.size.height < 380 ? ...DynamicTypeSize.large : ...DynamicTypeSize.accessibility1)
                    Divider()
                    if let tunnel = computer.tunnel, let peer = computer.peer {
                        FileTransferSheet(hostName: peer.hostname, baseURL: tunnel.sidecarBaseURL, trustToken: config.trustToken, page: true)
                            .id(tunnel.session_id)
                    } else {
                        ComputerState(computer: computer, retry: retry)
                    }
                }
            }
            .navigationTitle(mobileActionLabel("文件", "Files"))
            .navigationBarTitleDisplayMode(.inline)
            .toolbar { HomeTitle(title: mobileActionLabel("文件", "Files")) }
        }
    }
}

/// Everything that needs no desktop, for one computer. The page keeps its shape while the
/// connection opens, so nothing jumps: the picture fades in and the tiles light up.
struct ToolsPage: View {
    let config: WorkspaceConfig
    let peers: [PeerDevice]
    @ObservedObject var computer: WorkComputer
    @Binding var page: HomePage
    let retry: () -> Void

    private enum Tool: Identifiable { case terminal, clipboard, unlock; var id: Self { self } }
    @State private var tool: Tool?
    @State private var asking: PowerAction?
    @State private var notice = ""
    @State private var picture: UIImage?
    @AppStorage("home.computer") private var chosen = ""
    @Environment(\.dynamicTypeSize) private var typeSize

    private var peer: PeerDevice? { ComputerPicker.current(peers, chosen) }
    private var tunnel: TunnelConnectionInfo? { computer.peer?.id == peer?.id ? computer.tunnel : nil }

    var body: some View {
        NavigationStack {
            ScrollView {
                VStack(alignment: .leading, spacing: 24) {
                    header
                    section(mobileActionLabel("打开", "Open")) {
                        let columns = typeSize.isAccessibilitySize ? 1 : 2
                        LazyVGrid(columns: Array(repeating: GridItem(.flexible(), spacing: 10), count: columns), spacing: 10) {
                            card("terminal", mobileActionLabel("终端", "Terminal"), mobileActionLabel("在电脑上运行命令", "Run commands")) { tool = .terminal }
                            card("folder", mobileActionLabel("文件", "Files"), mobileActionLabel("浏览、上传和下载", "Browse and transfer")) { page = .files }
                            card("clipboard", mobileActionLabel("剪贴板", "Clipboard"), mobileActionLabel("两边互相传送", "Send either way")) { tool = .clipboard }
                            card("cpu", peer?.isMacOS == true ? mobileActionLabel("活动监视器", "Activity Monitor") : mobileActionLabel("任务管理器", "Task Manager"),
                                 mobileActionLabel("在电脑上打开", "Opens on the computer")) { send("taskmgr") }
                        }
                    }
                    section(mobileActionLabel("这台电脑", "This computer")) {
                        let columns = typeSize.isAccessibilitySize ? 2 : (peer?.isWindows == true ? 4 : 3)
                        LazyVGrid(columns: Array(repeating: GridItem(.flexible(), spacing: 10), count: columns), spacing: 10) {
                            if peer?.isWindows == true {
                                PanelTile(icon: "lock.open", title: mobileActionLabel("解锁", "Unlock"), action: unlock)
                            }
                            PanelTile(icon: "lock", title: mobileActionLabel("锁屏", "Lock")) { send("lock") }
                            PanelTile(icon: "moon", title: mobileActionLabel("睡眠", "Sleep")) { asking = .sleep }
                            PanelTile(icon: "arrow.clockwise", title: mobileActionLabel("重启", "Restart")) { asking = .reboot }
                        }
                    }
                    if !notice.isEmpty {
                        Text(verbatim: notice).font(.footnote).foregroundStyle(.secondary)
                            .frame(maxWidth: .infinity, alignment: .leading)
                            .padding(.top, 4)
                    }
                }
                .padding(.horizontal, 16).padding(.top, 8).padding(.bottom, 24)
                .frame(maxWidth: 640).frame(maxWidth: .infinity)
                .animation(.easeInOut(duration: 0.25), value: tunnel?.session_id)
                .animation(.easeInOut(duration: 0.2), value: notice)
            }
            .navigationTitle(mobileActionLabel("工具", "Tools"))
            .navigationBarTitleDisplayMode(.inline)
            .toolbar { HomeTitle(title: mobileActionLabel("工具", "Tools")) }
            .onChange(of: peer?.id) { _ in picture = nil; notice = "" }
            .task(id: tunnel?.session_id) { await loadPicture() }
            .sheet(item: $tool) { tool in
                if let tunnel, let peer {
                    switch tool {
                    case .terminal:
                        TerminalView(hostName: peer.hostname, hostOS: peer.os, baseURL: tunnel.sidecarBaseURL, trustToken: config.trustToken)
                    case .clipboard:
                        ClipboardSyncSheet(hostName: peer.hostname, baseURL: tunnel.sidecarBaseURL, trustToken: config.trustToken)
                    case .unlock:
                        UnlockSheet { password, save in unlock(password, save: save) }
                    }
                }
            }
            .alert(asking?.title ?? "", isPresented: Binding(get: { asking != nil }, set: { if !$0 { asking = nil } }), presenting: asking) { power in
                Button(power.button, role: power == .reboot ? .destructive : nil) { send(power.rawValue) }
                Button(mobileActionLabel("取消", "Cancel"), role: .cancel) {}
            } message: { power in
                Text(power == .reboot ? mobileActionLabel("没有保存的文档可能会丢失。", "Unsaved documents may be lost.")
                                      : mobileActionLabel("之后可以在「设备」页唤醒它。", "You can wake it later on the Devices page."))
            }
        }
    }

    // MARK: Header

    private var header: some View {
        ViewThatFits(in: .horizontal) {
            HStack(alignment: .center, spacing: 14) {
                headerThumb
                VStack(alignment: .leading, spacing: 2) {
                    ComputerPicker(peers: peers)
                    status.font(.subheadline).foregroundStyle(.secondary)
                }
            }
            VStack(alignment: .leading, spacing: 10) {
                headerThumb
                ComputerPicker(peers: peers)
                status.font(.subheadline).foregroundStyle(.secondary)
            }
        }
    }

    private var headerThumb: some View {
        ZStack {
            RoundedRectangle(cornerRadius: Corner.medium, style: .continuous).fill(Color(uiColor: .tertiarySystemFill))
            if picture == nil {
                Group {
                    if peer?.online == true, tunnel == nil, computer.problem.isEmpty { ProgressView() }
                    else { Image(systemName: peer?.osSymbolName ?? "desktopcomputer").font(.title).foregroundStyle(.secondary) }
                }
                .transition(.opacity)
            }
            FadingImage(image: picture)
        }
        .frame(width: 132, height: 82)
        .clipShape(RoundedRectangle(cornerRadius: Corner.medium, style: .continuous))
        .accessibilityHidden(true)
    }

    @ViewBuilder private var status: some View {
        if let peer {
            if !peer.online {
                Button(mobileActionLabel("离线，去唤醒", "Offline. Wake it")) { page = .devices }
            } else if !computer.problem.isEmpty, tunnel == nil {
                Button(action: retry) { Text(mobileActionLabel("连不上，重试", "No answer. Try again")) }
            } else {
                Text(verbatim: peer.os + " · " + (tunnel.map { mobileRouteLabel(mode: $0.link_mode, rttMs: $0.rtt_ms > 0 ? $0.rtt_ms : nil) } ?? peer.linkBadgeText))
                    .monospacedDigit().lineLimit(2)
            }
        } else {
            Button(mobileActionLabel("去添加一台电脑", "Add a computer")) { page = .devices }
        }
    }

    // MARK: Tiles

    private func section<Content: View>(_ title: String, @ViewBuilder content: () -> Content) -> some View {
        VStack(alignment: .leading, spacing: 10) {
            Text(title).font(.subheadline.weight(.medium)).foregroundStyle(.secondary).accessibilityAddTraits(.isHeader)
            content()
        }
        .disabled(tunnel == nil)
        .opacity(tunnel == nil ? 0.45 : 1)
    }

    private func card(_ icon: String, _ title: String, _ detail: String, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            VStack(alignment: .leading, spacing: 10) {
                Image(systemName: icon).font(.system(size: 20, weight: .medium)).foregroundStyle(Color.accentColor).frame(height: 24)
                VStack(alignment: .leading, spacing: 2) {
                    Text(title).font(.body.weight(.medium)).foregroundStyle(.primary)
                    Text(detail).font(.footnote).foregroundStyle(.secondary)
                }
                .lineLimit(1).minimumScaleFactor(0.8)
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(14)
            .background(Color.primary.opacity(0.06), in: RoundedRectangle(cornerRadius: Corner.medium, style: .continuous))
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityElement(children: .combine)
    }

    // MARK: Actions

    private func loadPicture() async {
        guard let tunnel else { return }
        guard let found = try? await RustCoreBridge.fetchPreview(baseURL: tunnel.sidecarBaseURL, trustToken: config.trustToken, refresh: false, maxWidth: 480),
              !Task.isCancelled, let text = found.data_base64, let data = Data(base64Encoded: text) else { return }
        picture = UIImage(data: data)
    }

    private func send(_ action: String) {
        run(mobileActionLabel("已发送", "Sent")) { tunnel in
            try await RustCoreBridge.sendSystemAction(baseURL: tunnel.sidecarBaseURL, trustToken: config.trustToken, action: action, enabled: nil)
        }
    }

    private func unlock() {
        guard let peer, let saved = KeychainPasswordStore.load(for: peer.endpoint_id) else { tool = .unlock; return }
        unlock(saved, save: false)
    }

    private func unlock(_ password: String, save: Bool) {
        guard let account = peer?.endpoint_id else { return }
        run(mobileActionLabel("已解锁", "Unlocked")) { tunnel in
            _ = try await RustCoreBridge.sidecarUnlockDesktop(baseURL: tunnel.sidecarBaseURL, trustToken: config.trustToken, password: password)
            if save { KeychainPasswordStore.save(password: password, for: account) }
        }
    }

    private func run(_ done: String, _ work: @escaping (TunnelConnectionInfo) async throws -> Void) {
        guard let tunnel else { return }
        notice = ""
        UIImpactFeedbackGenerator(style: .light).impactOccurred()
        Task {
            do {
                try await work(tunnel)
                notice = done
            } catch {
                notice = mobileActionLabel("没有成功：", "That did not work: ") + error.localizedDescription
            }
            let shown = notice
            try? await Task.sleep(nanoseconds: 4_000_000_000)
            if notice == shown { notice = "" }
        }
    }
}
