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
        VStack(spacing: 14) {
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
        .padding(24)
        .frame(maxWidth: .infinity, maxHeight: .infinity)
    }
}

struct FilesPage: View {
    let config: WorkspaceConfig
    let peers: [PeerDevice]
    @ObservedObject var computer: WorkComputer
    let retry: () -> Void

    var body: some View {
        NavigationStack {
            VStack(spacing: 0) {
                ComputerPicker(peers: peers).padding(.horizontal, 20)
                Divider()
                if let tunnel = computer.tunnel, let peer = computer.peer {
                    FileTransferSheet(hostName: peer.hostname, baseURL: tunnel.sidecarBaseURL, trustToken: config.trustToken, page: true)
                        .id(tunnel.session_id)
                } else {
                    ComputerState(computer: computer, retry: retry)
                }
            }
            .navigationTitle(mobileActionLabel("文件", "Files"))
            .navigationBarTitleDisplayMode(.inline)
            .toolbar { HomeTitle(title: mobileActionLabel("文件", "Files")) }
        }
    }
}

struct ToolsPage: View {
    let config: WorkspaceConfig
    let peers: [PeerDevice]
    @ObservedObject var computer: WorkComputer
    let retry: () -> Void

    private enum Tool: Identifiable { case terminal, clipboard; var id: Self { self } }
    private enum Power: String, Identifiable { case sleep, reboot; var id: Self { self } }
    @State private var tool: Tool?
    @State private var asking: Power?
    @State private var notice = ""

    var body: some View {
        NavigationStack {
            Form {
                Section { ComputerPicker(peers: peers) }
                if let tunnel = computer.tunnel, let peer = computer.peer {
                    Section {
                        row(mobileActionLabel("终端", "Terminal"), "terminal") { tool = .terminal }
                        row(mobileActionLabel("剪贴板", "Clipboard"), "doc.on.clipboard") { tool = .clipboard }
                    }
                    Section {
                        if peer.isWindows { row(mobileActionLabel("任务管理器", "Task Manager"), "cpu") { send("taskmgr", tunnel) } }
                        row(mobileActionLabel("锁屏", "Lock"), "lock") { send("lock", tunnel) }
                        row(mobileActionLabel("睡眠", "Sleep"), "moon") { asking = .sleep }
                        row(mobileActionLabel("重启", "Restart"), "arrow.clockwise") { asking = .reboot }
                    } footer: {
                        if !notice.isEmpty { Text(verbatim: notice) }
                    }
                } else {
                    Section { ComputerState(computer: computer, retry: retry).frame(minHeight: 160) }
                }
            }
            .navigationTitle(mobileActionLabel("工具", "Tools"))
            .navigationBarTitleDisplayMode(.inline)
            .toolbar { HomeTitle(title: mobileActionLabel("工具", "Tools")) }
            .onChange(of: computer.tunnel?.session_id) { _ in notice = "" }
            .sheet(item: $tool) { tool in
                if let tunnel = computer.tunnel, let peer = computer.peer {
                    switch tool {
                    case .terminal:
                        TerminalView(hostName: peer.hostname, hostOS: peer.os, baseURL: tunnel.sidecarBaseURL, trustToken: config.trustToken)
                    case .clipboard:
                        ClipboardSyncSheet(hostName: peer.hostname, baseURL: tunnel.sidecarBaseURL, trustToken: config.trustToken)
                    }
                }
            }
            .alert(asking == .reboot ? mobileActionLabel("重启这台电脑？", "Restart this computer?") : mobileActionLabel("让这台电脑睡眠？", "Put this computer to sleep?"),
                   isPresented: Binding(get: { asking != nil }, set: { if !$0 { asking = nil } }), presenting: asking) { power in
                Button(power == .reboot ? mobileActionLabel("重启", "Restart") : mobileActionLabel("睡眠", "Sleep"),
                       role: power == .reboot ? .destructive : nil) {
                    if let tunnel = computer.tunnel { send(power.rawValue, tunnel) }
                }
                Button(mobileActionLabel("取消", "Cancel"), role: .cancel) {}
            } message: { power in
                Text(power == .reboot ? mobileActionLabel("没有保存的文档可能会丢失。", "Unsaved documents may be lost.")
                                      : mobileActionLabel("之后可以在「设备」页唤醒它。", "You can wake it later on the Devices page."))
            }
        }
    }

    private func row(_ title: String, _ symbol: String, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Label(title, systemImage: symbol).frame(maxWidth: .infinity, alignment: .leading).contentShape(Rectangle())
        }
        .foregroundStyle(.primary)
    }

    private func send(_ action: String, _ tunnel: TunnelConnectionInfo) {
        notice = ""
        Task {
            do {
                try await RustCoreBridge.sendSystemAction(baseURL: tunnel.sidecarBaseURL, trustToken: config.trustToken, action: action, enabled: nil)
                notice = mobileActionLabel("已发送", "Sent")
            } catch {
                notice = mobileActionLabel("没有成功：", "That did not work: ") + error.localizedDescription
            }
        }
    }
}
