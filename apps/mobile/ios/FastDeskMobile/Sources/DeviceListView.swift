import SwiftUI

struct DeviceListView: View {
    @Environment(\.dynamicTypeSize) private var dynamicTypeSize

    let config: WorkspaceConfig
    let knownPeers: [PeerDevice]
    let namespaceId: String
    @Binding var themePreference: ThemePreference
    let onEditWorkspace: () -> Void
    let onMergeKnownPeers: ([PeerDevice]) -> Void
    let onConnectPeer: (PeerDevice, TunnelConnectionInfo) -> Void

    private struct WorkspaceScope: Equatable {
        let namespaceId: String
        let passphrase: String
        let kdfVersion: Int
        let rendezvousURL: String
        let inviteCode: String
    }

    private struct PendingWakeCheck {
        let hostname: String
        let sentSummary: String
    }

    @State private var peers: [PeerDevice] = []
    @State private var previews: [String: UIImage] = [:]
    @State private var previewingIds: Set<String> = []
    @State private var isRefreshing: Bool = false
    @State private var discoveryTask: Task<Void, Never>?
    @State private var discoveryConfig: WorkspaceConfig?
    @State private var discoveryID: UUID?
    @State private var discoveryError: String?
    @State private var isVisible = false
    @State private var activeWorkspaceScope: WorkspaceScope?
    @State private var connectingId: String?
    @State private var wakingIds: Set<String> = []
    @State private var wakeSendTasks: [String: Task<Void, Never>] = [:]
    @State private var wakeSendIDs: [String: UUID] = [:]
    @State private var wakeCheckTask: Task<Void, Never>?
    @State private var wakeCheckID: UUID?
    @State private var pendingWakeChecks: [String: PendingWakeCheck] = [:]
    @State private var wakeMessages: [String: String] = [:]
    @State private var unlockingId: String?
    @State private var errorBanner: String?
    @State private var infoBanner: String?
    @State private var showQRShare: Bool = false

    @State private var utilityTunnel: TunnelConnectionInfo?
    @State private var utilityPeer: PeerDevice?
    @State private var showFilesSheet: Bool = false
    @State private var showClipboardSheet: Bool = false
    @State private var showTerminalSheet: Bool = false

    @State private var unlockPromptPeer: PeerDevice?
    @State private var unlockPasswordInput: String = ""
    @State private var unlockSaveToKeychain: Bool = true

    private let deviceId = UIDevice.current.identifierForVendor?.uuidString ?? "ios-mobile"

    private var workspaceScope: WorkspaceScope {
        WorkspaceScope(
            namespaceId: namespaceId,
            passphrase: config.passphrase,
            kdfVersion: config.kdfVersion,
            rendezvousURL: config.rendezvousURL,
            inviteCode: config.inviteCode
        )
    }

    private var onlinePeers: [PeerDevice] {
        peers.filter { $0.online }
    }

    private var offlinePeers: [PeerDevice] {
        peers.filter { !$0.online }
    }

    var body: some View {
        NavigationStack {
            ScrollView {
                VStack(spacing: 14) {
                    workspaceStatusHeader

                    if let infoBanner {
                        HStack(spacing: 8) {
                            Image(systemName: "checkmark.circle.fill")
                                .foregroundColor(.green)
                            Text(infoBanner)
                                .font(.caption)
                                .foregroundColor(.primary)
                            Spacer()
                            Button("关闭") { self.infoBanner = nil }
                                .font(.caption.weight(.medium))
                        }
                        .padding(12)
                        .background(Color(.secondarySystemGroupedBackground), in: RoundedRectangle(cornerRadius: 12))
                    }

                    if let errorBanner {
                        HStack(spacing: 8) {
                            Image(systemName: "exclamationmark.triangle.fill")
                                .foregroundColor(.orange)
                            Text(errorBanner)
                                .font(.caption)
                                .foregroundColor(.primary)
                            Spacer()
                            Button("关闭") { self.errorBanner = nil }
                                .font(.caption.weight(.medium))
                        }
                        .padding(12)
                        .background(Color(.secondarySystemGroupedBackground), in: RoundedRectangle(cornerRadius: 12))
                    }

                    if !isRefreshing && (onlinePeers.isEmpty || discoveryError != nil) {
                        emptyStateCard
                    }
                    if !onlinePeers.isEmpty {
                        LazyVStack(spacing: 12) {
                            ForEach(onlinePeers) { peer in
                                onlineDeviceCard(for: peer)
                            }
                        }
                    }

                    if !offlinePeers.isEmpty {
                        VStack(alignment: .leading, spacing: 10) {
                            HStack {
                                Label(mobileActionLabel("离线设备", "Offline Devices"), systemImage: "moon.zzz.fill")
                                    .font(.subheadline.weight(.semibold))
                                    .foregroundColor(.secondary)
                                Spacer()
                                Text(mobileActionLabel("\(offlinePeers.count) 台", "\(offlinePeers.count)"))
                                    .font(.caption)
                                    .foregroundColor(.secondary)
                            }
                            .padding(.horizontal, 4)
                            .padding(.top, 6)

                            LazyVStack(spacing: 10) {
                                ForEach(offlinePeers) { peer in
                                    offlineDeviceCard(for: peer)
                                }
                            }
                        }
                    }
                }
                .padding(.horizontal, 16)
                .padding(.vertical, 12)
            }
            .background(Color(.systemGroupedBackground))
            .navigationTitle("我的桌面")
            .refreshable {
                await refreshPeers()
            }
            .toolbar {
                ToolbarItemGroup(placement: .topBarTrailing) {
                    Button {
                        showQRShare = true
                    } label: {
                        Image(systemName: "qrcode")
                    }
                    Button {
                        cycleTheme()
                    } label: {
                        Image(systemName: themePreference.iconName)
                    }
                    Button {
                        onEditWorkspace()
                    } label: {
                        Image(systemName: "gearshape")
                    }
                }
            }
            .task(id: config) {
                await refreshPeers()
            }
            .onChange(of: workspaceScope) { nextScope in
                activeWorkspaceScope = nextScope
                cancelWakeWork(clearMessages: true)
                infoBanner = nil
                errorBanner = nil
            }
            .sheet(isPresented: $showQRShare) {
                QRGeneratorSheet(config: config)
            }
            .sheet(isPresented: $showTerminalSheet, onDismiss: cleanupUtilityTunnelIfIdle) {
                if let tun = utilityTunnel, let peer = utilityPeer {
                    TerminalView(
                        hostName: peer.hostname,
                        hostOS: peer.os,
                        baseURL: tun.sidecarBaseURL,
                        trustToken: config.trustToken
                    )
                }
            }
            .sheet(isPresented: $showFilesSheet, onDismiss: cleanupUtilityTunnelIfIdle) {
                if let tun = utilityTunnel, let peer = utilityPeer {
                    FileTransferSheet(
                        hostName: peer.hostname,
                        baseURL: tun.sidecarBaseURL,
                        trustToken: config.trustToken
                    )
                }
            }
            .sheet(isPresented: $showClipboardSheet, onDismiss: cleanupUtilityTunnelIfIdle) {
                if let tun = utilityTunnel, let peer = utilityPeer {
                    ClipboardSyncSheet(
                        hostName: peer.hostname,
                        baseURL: tun.sidecarBaseURL,
                        trustToken: config.trustToken
                    )
                }
            }
            .sheet(item: $unlockPromptPeer) { targetPeer in
                unlockPasswordSheet(for: targetPeer)
            }
            .onAppear {
                isVisible = true
                activeWorkspaceScope = workspaceScope
            }
            .onDisappear {
                isVisible = false
                discoveryTask?.cancel()
                discoveryTask = nil
                discoveryID = nil
                isRefreshing = false
                cancelWakeWork(clearMessages: true)
                if let tun = utilityTunnel {
                    RustCoreBridge.disconnectPeer(sessionId: tun.session_id)
                    utilityTunnel = nil
                    utilityPeer = nil
                }
            }
        }
    }

    // MARK: - Header & Empty States

    private var workspaceStatusHeader: some View {
        HStack(spacing: 12) {
            Circle()
                .fill(Color.green)
                .frame(width: 8, height: 8)
            VStack(alignment: .leading, spacing: 2) {
                Text("端到端空间 \(namespaceId.prefix(8))…\(namespaceId.suffix(6))")
                    .font(.system(.subheadline, design: .monospaced).weight(.semibold))
                Text(config.rendezvousURL.isEmpty
                     ? "局域网 + 云端发现 · \(config.relayURL.isEmpty ? "默认香港节点" : config.relayURL)"
                     : (config.relayURL.isEmpty ? "LAN + Rendezvous · 默认香港节点" : config.relayURL))
                    .font(.caption2)
                    .foregroundColor(.secondary)
                    .lineLimit(1)
            }
            Spacer()
            Button {
                Task { await refreshPeers() }
            } label: {
                if isRefreshing {
                    ProgressView()
                        .controlSize(.small)
                } else {
                    Image(systemName: "arrow.clockwise")
                        .font(.subheadline.weight(.medium))
                }
            }
            .buttonStyle(.bordered)
            .controlSize(.small)
            .accessibilityLabel("扫描设备")
            .disabled(isRefreshing)
        }
        .padding(.horizontal, 14)
        .padding(.vertical, 10)
        .background(Color(.secondarySystemGroupedBackground), in: RoundedRectangle(cornerRadius: 14, style: .continuous))
        .overlay(
            RoundedRectangle(cornerRadius: 14, style: .continuous)
                .stroke(Color.primary.opacity(0.06), lineWidth: 0.5)
        )
    }

    private var emptyStateCard: some View {
        VStack(spacing: 12) {
            if peers.isEmpty {
                Image(systemName: "desktopcomputer.trianglebadge.exclamationmark")
                    .font(.system(size: 34))
                    .foregroundColor(.secondary)
            }
            Text(discoveryError == nil ? "暂未发现在线桌面" : "设备扫描遇到问题")
                .font(.headline)
            Text(discoveryError ?? (offlinePeers.isEmpty
                 ? "请打开桌面端并确认已加入同一工作区。同一 Wi-Fi 下可自动发现。"
                 : "可以唤醒支持网络唤醒的离线桌面，或重新扫描。"))
                .font(.caption)
                .foregroundColor(.secondary)
                .multilineTextAlignment(.center)
                .padding(.horizontal, 20)
            Button("重新扫描") {
                Task { await refreshPeers() }
            }
            .buttonStyle(.borderedProminent)
            .controlSize(.small)
        }
        .frame(maxWidth: .infinity)
        .padding(.vertical, peers.isEmpty ? 36 : 16)
        .background(Color(.secondarySystemGroupedBackground), in: RoundedRectangle(cornerRadius: 16, style: .continuous))
    }

    // MARK: - Online Device Card

    private func onlineDeviceCard(for peer: PeerDevice) -> some View {
        VStack(alignment: .leading, spacing: 12) {
            // Live desktop preview thumbnail area
            ZStack(alignment: .bottomTrailing) {
                if let img = previews[peer.id] {
                    Color.clear
                        .frame(maxWidth: .infinity)
                        .frame(height: 146)
                        .overlay {
                            Image(uiImage: img).resizable().scaledToFill()
                        }
                        .clipped()
                } else {
                    LinearGradient(
                        colors: [Color(white: 0.11), Color(white: 0.07)],
                        startPoint: .top,
                        endPoint: .bottom
                    )
                    .frame(height: 146)
                    .overlay {
                        VStack(spacing: 6) {
                            Image(systemName: peer.osSymbolName)
                                .font(.title)
                                .foregroundColor(.white.opacity(0.55))
                            Text(peer.codec_summary.isEmpty ? "FastDesk Core" : peer.codec_summary)
                                .font(.caption2)
                                .foregroundColor(.white.opacity(0.55))
                                .lineLimit(2)
                        }
                        .padding(.horizontal, 12)
                    }
                }

                Button {
                    Task { await refreshPreview(for: peer) }
                } label: {
                    Group {
                        if previewingIds.contains(peer.id) {
                            ProgressView().controlSize(.mini).tint(.white)
                        } else {
                            Image(systemName: "camera.viewfinder")
                                .font(.caption.weight(.semibold))
                                .foregroundColor(.white)
                        }
                    }
                    .frame(width: 44, height: 44)
                    .background(.black.opacity(0.45), in: Circle())
                    .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .accessibilityLabel(Text(mobileActionLabel("刷新预览", "Refresh Preview")))
                .disabled(connectingId != nil || previewingIds.contains(peer.id))
                .padding(10)
            }
            .clipShape(RoundedRectangle(cornerRadius: 12, style: .continuous))

            if dynamicTypeSize.isAccessibilitySize {
                VStack(alignment: .leading, spacing: 6) {
                    deviceStatusBadges(for: peer, allowWrap: true)
                }
            } else {
                ViewThatFits(in: .horizontal) {
                    HStack(spacing: 6) {
                        deviceStatusBadges(for: peer, allowWrap: false)
                    }
                    VStack(alignment: .leading, spacing: 6) {
                        deviceStatusBadges(for: peer, allowWrap: true)
                    }
                }
            }

            VStack(alignment: .leading, spacing: 3) {
                Text(peer.hostname)
                    .font(.headline)
                    .lineLimit(2)
                Text("\(peer.os) · \(peer.codec_summary.isEmpty ? "FastDesk Core · HEVC" : peer.codec_summary)")
                    .font(.caption)
                    .foregroundColor(.secondary)
                    .lineLimit(2)
                if peer.media_ready == false {
                    Text(mobileActionLabel(
                        "远端未启用桌面画面（仍可使用终端、文件与剪贴板）",
                        "Desktop video unavailable. Terminal, files, and clipboard are available."
                    ))
                        .font(.caption2)
                        .foregroundColor(.orange)
                }
            }
            Button {
                Task { await connect(to: peer) }
            } label: {
                HStack {
                    if connectingId == peer.id {
                        ProgressView().controlSize(.small)
                    }
                    Text(connectingId == peer.id
                         ? mobileActionLabel("正在连接…", "Connecting…")
                         : mobileActionLabel("进入桌面", "Connect"))
                        .font(.subheadline.weight(.semibold))
                        .fixedSize(horizontal: false, vertical: true)
                }
                .frame(maxWidth: .infinity, minHeight: 44)
            }
            .buttonStyle(.borderedProminent)
            .controlSize(.regular)
            .disabled(connectingId != nil)

            if dynamicTypeSize.isAccessibilitySize {
                VStack(spacing: 8) { deviceUtilities(for: peer, expanded: true) }
            } else {
                ViewThatFits(in: .horizontal) {
                    HStack(spacing: 8) { deviceUtilities(for: peer, expanded: false) }
                    VStack(spacing: 8) { deviceUtilities(for: peer, expanded: true) }
                }
            }
        }
        .padding(14)
        .background(.ultraThinMaterial, in: RoundedRectangle(cornerRadius: 20, style: .continuous))
        .overlay(
            RoundedRectangle(cornerRadius: 20, style: .continuous)
                .strokeBorder(
                    LinearGradient(
                        colors: [.white.opacity(0.55), .primary.opacity(0.08)],
                        startPoint: .top,
                        endPoint: .bottom
                    ),
                    lineWidth: 0.75
                )
        )
        .shadow(color: .black.opacity(0.07), radius: 14, y: 6)
    }

    @ViewBuilder
    private func deviceStatusBadges(for peer: PeerDevice, allowWrap: Bool) -> some View {
        let presenceText = peer.device_id.hasPrefix("qr-")
            ? mobileActionLabel("已配对", "Paired")
            : mobileActionLabel("在线", "Online")
        deviceStatusBadge(text: presenceText, dotColor: .green, allowWrap: allowWrap)
        deviceStatusBadge(text: peer.linkBadgeText, dotColor: peer.linkBadgeColor, allowWrap: allowWrap)
    }

    private func deviceStatusBadge(text: String, dotColor: Color, allowWrap: Bool) -> some View {
        HStack(spacing: 5) {
            Circle()
                .fill(dotColor)
                .frame(width: 7, height: 7)
                .accessibilityHidden(true)
            Text(text)
                .font(.caption2.weight(.semibold))
                .foregroundColor(.primary)
                .fixedSize(horizontal: !allowWrap, vertical: true)
        }
        .padding(.horizontal, 9)
        .padding(.vertical, 4)
        .background(
            Color(.secondarySystemFill),
            in: RoundedRectangle(cornerRadius: allowWrap ? 12 : 999, style: .continuous)
        )
    }

    @ViewBuilder
    private func deviceUtilities(for peer: PeerDevice, expanded: Bool) -> some View {
        Button {
            Task { await openUtility(peer: peer, target: .terminal) }
        } label: {
            deviceUtilityLabel(mobileActionLabel("终端", "Terminal"), icon: "terminal", expanded: expanded)
        }
        .buttonStyle(.bordered)
        .tint(.green)
        .controlSize(.small)
        .disabled(connectingId != nil)

        Button {
            Task { await openUtility(peer: peer, target: .files) }
        } label: {
            deviceUtilityLabel(mobileActionLabel("文件", "Files"), icon: "folder", expanded: expanded)
        }
        .buttonStyle(.bordered)
        .controlSize(.small)
        .disabled(connectingId != nil)

        Button {
            Task { await openUtility(peer: peer, target: .clipboard) }
        } label: {
            deviceUtilityLabel(mobileActionLabel("剪贴板", "Clipboard"), icon: "doc.on.clipboard", expanded: expanded)
        }
        .buttonStyle(.bordered)
        .controlSize(.small)
        .disabled(connectingId != nil)

        if peer.isWindows {
            Button {
                triggerWindowsUnlock(for: peer)
            } label: {
                if unlockingId == peer.id {
                    ProgressView()
                        .controlSize(.mini)
                        .frame(minWidth: 44, maxWidth: expanded ? .infinity : nil, minHeight: 44)
                        .accessibilityLabel(Text(mobileActionLabel("正在解锁…", "Unlocking…")))
                } else {
                    deviceUtilityLabel(
                        mobileActionLabel("解锁", "Unlock"),
                        icon: KeychainPasswordStore.hasSavedPassword(for: peer.endpoint_id) ? "lock.open.fill" : "key.fill",
                        expanded: expanded
                    )
                }
            }
            .buttonStyle(.bordered)
            .tint(.orange)
            .controlSize(.small)
            .disabled(connectingId != nil || unlockingId != nil)
            .contextMenu {
                Button {
                    unlockPasswordInput = KeychainPasswordStore.load(for: peer.endpoint_id) ?? ""
                    unlockSaveToKeychain = true
                    unlockPromptPeer = peer
                } label: {
                    Label(mobileActionLabel("输入或修改解锁密码", "Enter or Change Password"), systemImage: "key")
                }
                if KeychainPasswordStore.hasSavedPassword(for: peer.endpoint_id) {
                    Button(role: .destructive) {
                        KeychainPasswordStore.delete(for: peer.endpoint_id)
                        infoBanner = mobileActionLabel(
                            "已清除 \(peer.hostname) 的已保存解锁密码",
                            "Cleared saved unlock password for \(peer.hostname)"
                        )
                    } label: {
                        Label(mobileActionLabel("清除已保存密码", "Clear Saved Password"), systemImage: "trash")
                    }
                }
            }
        }
    }

    private func deviceUtilityLabel(_ title: String, icon: String, expanded: Bool) -> some View {
        Label(title, systemImage: icon)
            .font(.caption.weight(.medium))
            .fixedSize(horizontal: !expanded, vertical: true)
            .frame(minWidth: 44, maxWidth: expanded ? .infinity : nil, minHeight: 44)
    }

    // MARK: - Offline Remembered Device Card (WOL)

    private func offlineDeviceCard(for peer: PeerDevice) -> some View {
        let macs = peer.effectiveMacAddrs
        return VStack(alignment: .leading, spacing: 10) {
            VStack(alignment: .leading, spacing: 3) {
                Label(peer.hostname, systemImage: peer.osSymbolName)
                    .font(.subheadline.weight(.semibold))
                    .lineLimit(2)
                if let firstMac = macs.first {
                    Text(macs.count > 1
                         ? mobileActionLabel("\(firstMac) 等 \(macs.count) 个网卡", "\(firstMac) +\(macs.count - 1) more")
                         : firstMac)
                        .font(.system(.caption2, design: .monospaced))
                        .foregroundColor(.secondary)
                } else {
                    Text(mobileActionLabel(
                        "\(peer.os) · 尚未记录网卡 MAC（上线一次后自动记录）",
                        "\(peer.os) · No MAC address recorded yet (saved automatically once online)"
                    ))
                        .font(.caption2)
                        .foregroundColor(.secondary)
                }
            }

            if !macs.isEmpty {
                let isWaking = wakingIds.contains(peer.id)
                Button {
                    startWakeOfflinePeer(peer)
                } label: {
                    HStack {
                        if isWaking {
                            ProgressView().controlSize(.small)
                        } else {
                            Image(systemName: "bolt.fill")
                        }
                        Text(isWaking
                             ? mobileActionLabel("正在唤醒…", "Waking…")
                             : mobileActionLabel("唤醒桌面", "Wake Desktop"))
                            .font(.subheadline.weight(.semibold))
                            .fixedSize(horizontal: false, vertical: true)
                    }
                    .frame(maxWidth: .infinity, minHeight: 44)
                }
                .buttonStyle(.borderedProminent)
                .tint(.indigo)
                .controlSize(.regular)
                .disabled(isWaking || connectingId != nil)
                if let message = wakeMessages[peer.id] {
                    Text(message)
                        .font(.footnote)
                        .foregroundColor(.secondary)
                }
            }
        }
        .padding(12)
        .background(Color(.secondarySystemGroupedBackground), in: RoundedRectangle(cornerRadius: 16, style: .continuous))
        .overlay(
            RoundedRectangle(cornerRadius: 16, style: .continuous)
                .stroke(Color.primary.opacity(0.06), lineWidth: 0.5)
        )
    }

    // MARK: - Unlock Password Prompt Sheet

    private func unlockPasswordSheet(for peer: PeerDevice) -> some View {
        NavigationStack {
            Form {
                Section {
                    HStack(spacing: 10) {
                        Image(systemName: "lock.open.fill")
                            .font(.title2)
                            .foregroundColor(.orange)
                        VStack(alignment: .leading, spacing: 2) {
                            Text(mobileActionLabel("一键解锁 \(peer.hostname)", "Unlock \(peer.hostname)"))
                                .font(.headline)
                            Text(mobileActionLabel(
                                "经端到端加密通道提交 Windows 登录密码，约 0.7 秒完成免密唤醒桌面。",
                                "Sends your Windows sign-in password over the end-to-end encrypted tunnel to unlock the desktop."
                            ))
                                .font(.caption)
                                .foregroundColor(.secondary)
                        }
                    }
                    .padding(.vertical, 4)
                }

                Section(mobileActionLabel("Windows 登录密码", "Windows Password")) {
                    SecureField(mobileActionLabel("输入 Windows 账户密码 / PIN", "Enter Windows Password or PIN"), text: $unlockPasswordInput)
                        .textContentType(.password)
                    Toggle(mobileActionLabel("存入本机钥匙串（下次一键免密）", "Save to Keychain"), isOn: $unlockSaveToKeychain)
                }

                Section {
                    Button {
                        let pw = unlockPasswordInput
                        let save = unlockSaveToKeychain
                        unlockPromptPeer = nil
                        Task { await performWindowsUnlock(peer: peer, password: pw, saveToKeychain: save) }
                    } label: {
                        HStack {
                            Spacer()
                            Label(mobileActionLabel("立即解锁桌面", "Unlock Desktop"), systemImage: "lock.open.fill")
                                .font(.headline)
                            Spacer()
                        }
                    }
                    .disabled(unlockPasswordInput.isEmpty)
                }
            }
            .navigationTitle(mobileActionLabel("Win11 远端解锁", "Remote Windows Unlock"))
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button(mobileActionLabel("取消", "Cancel")) { unlockPromptPeer = nil }
                }
            }
        }
        .presentationDetents(dynamicTypeSize.isAccessibilitySize ? [.large] : [.medium, .large])
    }

    private enum UtilityTarget { case terminal, files, clipboard }

    private func cycleTheme() {
        let all = ThemePreference.allCases
        if let idx = all.firstIndex(of: themePreference) {
            themePreference = all[(idx + 1) % all.count]
        }
    }

    // MARK: - Discovery (LAN mDNS + Rendezvous + Remembered Offline Peers)

    @MainActor
    private func refreshPeers() async {
        guard !Task.isCancelled else { return }
        if let discoveryTask, discoveryConfig == config {
            await discoveryTask.value
            return
        }
        discoveryTask?.cancel()
        activeWorkspaceScope = workspaceScope
        if let discoveryConfig, discoveryConfig.passphrase != config.passphrase || discoveryConfig.kdfVersion != config.kdfVersion {
            peers = []
            cancelWakeWork(clearMessages: true)
            infoBanner = nil
            errorBanner = nil
        }
        let requestID = UUID()
        discoveryID = requestID
        discoveryConfig = config
        isRefreshing = true
        let task = Task { @MainActor in
            await scanPeers()
            if discoveryID == requestID {
                discoveryTask = nil
                discoveryID = nil
                isRefreshing = false
            }
        }
        discoveryTask = task
        await task.value
    }

    @MainActor
    private func scanPeers() async {
        let pass = config.passphrase
        let selfId = deviceId

        async let lanTask: [PeerDevice]? = try? RustCoreBridge.discoverLanPeers(
            passphrase: pass,
            kdfVersion: config.kdfVersion,
            selfDeviceId: selfId,
            timeoutMs: 1500
        )

        async let rvTask: [PeerDevice]? = try? RustCoreBridge.fetchPeers(config: config, selfDeviceId: selfId)
        let (lanResult, rvResult) = await (lanTask, rvTask)
        guard !Task.isCancelled else { return }
        let lanPeers = lanResult ?? []
        let rvPeers = rvResult ?? []
        let bothFailed = lanResult == nil && rvResult == nil
        let advertisedOnline = Set(lanPeers.map(\.id) + rvPeers.filter(\.online).map(\.id))

        var byKey: [String: PeerDevice] = [:]
        var orderedKeys: [String] = []
        if bothFailed {
            for peer in peers {
                byKey[peer.id] = peer
                orderedKeys.append(peer.id)
            }
        }

        func mergeStringList(_ a: [String], _ b: [String], caseInsensitive: Bool = false) -> [String] {
            var out = a
            for item in b {
                let trimmed = item.trimmingCharacters(in: .whitespacesAndNewlines)
                guard !trimmed.isEmpty else { continue }
                let exists = out.contains {
                    caseInsensitive ? ($0.caseInsensitiveCompare(trimmed) == .orderedSame) : ($0 == trimmed)
                }
                if !exists { out.append(trimmed) }
            }
            return out
        }

        // 1. Prioritize LAN mDNS peers (lowest latency, works with empty rendezvousURL)
        for rawPeer in lanPeers {
            var p = rawPeer
            p.online = true
            p.lastSeenOnline = true
            if p.link_mode.isEmpty || p.link_mode == "offline" || p.link_mode == "direct" {
                p.link_mode = "lan"
            }
            let k = p.id
            byKey[k] = p
            if !orderedKeys.contains(k) { orderedKeys.append(k) }
        }

        // 2. Merge Rendezvous peers
        for rvPeer in rvPeers {
            let k = rvPeer.id
            if var existing = byKey[k] {
                existing.direct_addrs = mergeStringList(existing.direct_addrs, rvPeer.direct_addrs)
                existing.mac_addrs = mergeStringList(existing.effectiveMacAddrs, rvPeer.effectiveMacAddrs, caseInsensitive: true)
                if existing.relay_url.isEmpty { existing.relay_url = rvPeer.relay_url }
                if existing.media_engine == nil || existing.media_engine?.isEmpty == true {
                    existing.media_engine = rvPeer.media_engine
                }
                if existing.media_ready == nil { existing.media_ready = rvPeer.media_ready }
                byKey[k] = existing
            } else {
                var p = rvPeer
                p.lastSeenOnline = p.online
                byKey[k] = p
                orderedKeys.append(k)
            }
        }

        // 3. Merge remembered knownPeers (enrich MACs for online peers; show missing ones as offline)
        for kp in knownPeers {
            let k = kp.id
            if var existing = byKey[k] {
                existing.mac_addrs = mergeStringList(existing.effectiveMacAddrs, kp.effectiveMacAddrs, caseInsensitive: true)
                byKey[k] = existing
            } else {
                var remembered = kp
                remembered.online = kp.device_id.hasPrefix("qr-")
                if !remembered.online { remembered.link_mode = "offline" }
                byKey[k] = remembered
                orderedKeys.append(k)
            }
        }

        let mergedList = orderedKeys.compactMap { byKey[$0] }
        peers = mergedList

        let discoveredOnline = mergedList.filter { $0.online && advertisedOnline.contains($0.id) }
        if !discoveredOnline.isEmpty {
            for peer in discoveredOnline { wakeMessages.removeValue(forKey: peer.id) }
            onMergeKnownPeers(discoveredOnline)
        }

        if bothFailed {
            discoveryError = "局域网和云端扫描均失败。检查网络连接后重试。"
        } else if advertisedOnline.isEmpty && rvResult == nil {
            discoveryError = "云端扫描失败。检查网络连接或工作区设置后重试。"
        } else if advertisedOnline.isEmpty && lanResult == nil {
            discoveryError = "局域网扫描失败。检查手机和桌面端的 Wi-Fi 连接后重试。"
        } else {
            discoveryError = nil
        }
    }

    // MARK: - Actions: Connect Desktop, Terminal/Files/Clipboard, Unlock, WOL

    private func connect(to peer: PeerDevice) async {
        connectingId = peer.id
        defer { connectingId = nil }
        do {
            let tunnel = try await RustCoreBridge.connectPeer(
                passphrase: config.passphrase,
                kdfVersion: config.kdfVersion,
                peer: peer,
                inviteCode: config.inviteCode,
                workspaceRelayURL: config.relayURL
            )
            if let health = try? await RustCoreBridge.fetchHealth(
                baseURL: tunnel.sidecarBaseURL,
                trustToken: config.trustToken
            ), health.media_ready == false {
                RustCoreBridge.disconnectPeer(sessionId: tunnel.session_id)
                if health.media_engine == "paused" {
                    errorBanner = "\(peer.hostname) 当前已暂停桌面共享，但仍可直接打开「终端」、文件传输与剪贴板。"
                } else {
                    errorBanner = "\(peer.hostname) 尚未启动 FastDesk Core / Apollo 媒体服务，当前可直接使用「终端」、文件传输与剪贴板。"
                }
                return
            }
            onConnectPeer(peer, tunnel)
        } catch {
            errorBanner = "连接 \(peer.hostname) 失败: \(error.localizedDescription)"
        }
    }

    private func cleanupUtilityTunnelIfIdle() {
        if !showFilesSheet && !showClipboardSheet && !showTerminalSheet, let tun = utilityTunnel {
            RustCoreBridge.disconnectPeer(sessionId: tun.session_id)
            utilityTunnel = nil
            utilityPeer = nil
        }
    }

    private func openUtility(peer: PeerDevice, target: UtilityTarget) async {
        connectingId = peer.id
        defer { connectingId = nil }
        do {
            let tun: TunnelConnectionInfo
            if let existing = utilityTunnel, utilityPeer?.id == peer.id {
                tun = existing
            } else {
                if let old = utilityTunnel {
                    RustCoreBridge.disconnectPeer(sessionId: old.session_id)
                    utilityTunnel = nil
                    utilityPeer = nil
                }
                tun = try await RustCoreBridge.connectPeer(
                    passphrase: config.passphrase,
                    kdfVersion: config.kdfVersion,
                    peer: peer,
                    inviteCode: config.inviteCode,
                    workspaceRelayURL: config.relayURL
                )
                utilityTunnel = tun
                utilityPeer = peer
            }
            switch target {
            case .terminal: showTerminalSheet = true
            case .files: showFilesSheet = true
            case .clipboard: showClipboardSheet = true
            }
        } catch {
            errorBanner = "侧通道连接失败: \(error.localizedDescription)"
        }
    }

    private func triggerWindowsUnlock(for peer: PeerDevice) {
        if let saved = KeychainPasswordStore.load(for: peer.endpoint_id), !saved.isEmpty {
            Task { await performWindowsUnlock(peer: peer, password: saved, saveToKeychain: false) }
        } else {
            unlockPasswordInput = ""
            unlockSaveToKeychain = true
            unlockPromptPeer = peer
        }
    }

    private func performWindowsUnlock(peer: PeerDevice, password: String, saveToKeychain: Bool) async {
        guard !password.isEmpty else { return }
        unlockingId = peer.id
        defer { unlockingId = nil }
        do {
            let reused = (utilityPeer?.id == peer.id) ? utilityTunnel : nil
            let tun: TunnelConnectionInfo
            let shouldClose: Bool
            if let existing = reused {
                tun = existing
                shouldClose = false
            } else {
                tun = try await RustCoreBridge.connectPeer(
                    passphrase: config.passphrase,
                    kdfVersion: config.kdfVersion,
                    peer: peer,
                    inviteCode: config.inviteCode,
                    workspaceRelayURL: config.relayURL
                )
                shouldClose = true
            }
            defer {
                if shouldClose {
                    RustCoreBridge.disconnectPeer(sessionId: tun.session_id)
                }
            }
            let res = try await RustCoreBridge.sidecarUnlockDesktop(
                baseURL: tun.sidecarBaseURL,
                trustToken: config.trustToken,
                password: password
            )
            if saveToKeychain {
                KeychainPasswordStore.save(password: password, for: peer.endpoint_id)
            }
            errorBanner = nil
            infoBanner = "\(peer.hostname)：\(res.message ?? "桌面已解锁")"
        } catch {
            errorBanner = "解锁 \(peer.hostname) 失败: \(error.localizedDescription)"
        }
    }

    @MainActor
    private func cancelWakeWork(clearMessages: Bool) {
        for task in wakeSendTasks.values {
            task.cancel()
        }
        wakeSendTasks.removeAll()
        wakeSendIDs.removeAll()
        wakeCheckTask?.cancel()
        wakeCheckTask = nil
        wakeCheckID = nil
        pendingWakeChecks.removeAll()
        wakingIds.removeAll()
        if clearMessages {
            wakeMessages.removeAll()
        }
    }

    @MainActor
    private func startWakeOfflinePeer(_ peer: PeerDevice) {
        guard !wakingIds.contains(peer.id) else { return }
        let macs = peer.effectiveMacAddrs
        guard !macs.isEmpty else {
            errorBanner = "\(peer.hostname) 暂无可用网卡 MAC 地址"
            return
        }
        let targetWorkspace = workspaceScope
        activeWorkspaceScope = targetWorkspace
        let activeConfig = config
        let helper = onlinePeers.first(where: { $0.id != peer.id })
        let sendID = UUID()

        wakingIds.insert(peer.id)
        wakeMessages.removeValue(forKey: peer.id)
        pendingWakeChecks.removeValue(forKey: peer.id)
        wakeCheckTask?.cancel()
        wakeCheckTask = nil
        wakeCheckID = nil
        wakeSendTasks[peer.id]?.cancel()
        wakeSendIDs[peer.id] = sendID

        wakeSendTasks[peer.id] = Task { @MainActor in
            await sendWakeOfflinePeer(
                peer,
                macs: macs,
                helper: helper,
                activeConfig: activeConfig,
                sendID: sendID,
                targetWorkspace: targetWorkspace
            )
        }
    }

    @MainActor
    private func isActiveWakeSend(_ sendID: UUID, peerId: String, workspace: WorkspaceScope) -> Bool {
        !Task.isCancelled && isVisible && wakeSendIDs[peerId] == sendID && activeWorkspaceScope == workspace
    }

    @MainActor
    private func isActiveWakeCheck(_ checkID: UUID, workspace: WorkspaceScope) -> Bool {
        !Task.isCancelled && isVisible && wakeCheckID == checkID && activeWorkspaceScope == workspace
    }

    @MainActor
    private func sendWakeOfflinePeer(
        _ peer: PeerDevice,
        macs: [String],
        helper: PeerDevice?,
        activeConfig: WorkspaceConfig,
        sendID: UUID,
        targetWorkspace: WorkspaceScope
    ) async {
        var scheduledFollowUp = false
        defer {
            if wakeSendIDs[peer.id] == sendID {
                wakeSendIDs.removeValue(forKey: peer.id)
                wakeSendTasks.removeValue(forKey: peer.id)
                if activeWorkspaceScope == targetWorkspace {
                    if !scheduledFollowUp {
                        wakingIds.remove(peer.id)
                    }
                    if isVisible && !pendingWakeChecks.isEmpty && wakeCheckTask == nil {
                        scheduleWakeCheck(for: targetWorkspace)
                    }
                }
            }
        }

        var localSent = 0
        for mac in macs {
            guard isActiveWakeSend(sendID, peerId: peer.id, workspace: targetWorkspace) else { return }
            if (try? await RustCoreBridge.sendWol(macAddr: mac, broadcastAddr: nil)) != nil {
                localSent += 1
            }
        }
        guard isActiveWakeSend(sendID, peerId: peer.id, workspace: targetWorkspace) else { return }

        var relayedVia: String? = nil
        if let helper {
            let reused = (utilityPeer?.id == helper.id) ? utilityTunnel : nil
            if let existing = reused {
                if (try? await RustCoreBridge.sidecarWol(
                    baseURL: existing.sidecarBaseURL,
                    trustToken: activeConfig.trustToken,
                    macAddrs: macs
                )) != nil {
                    relayedVia = helper.hostname
                }
            } else if let helperTun = try? await RustCoreBridge.connectPeer(
                passphrase: activeConfig.passphrase,
                kdfVersion: activeConfig.kdfVersion,
                peer: helper,
                inviteCode: activeConfig.inviteCode,
                workspaceRelayURL: activeConfig.relayURL
            ) {
                defer { RustCoreBridge.disconnectPeer(sessionId: helperTun.session_id) }
                if !Task.isCancelled,
                   (try? await RustCoreBridge.sidecarWol(
                       baseURL: helperTun.sidecarBaseURL,
                       trustToken: activeConfig.trustToken,
                       macAddrs: macs
                   )) != nil
                {
                    relayedVia = helper.hostname
                }
            }
        }
        guard isActiveWakeSend(sendID, peerId: peer.id, workspace: targetWorkspace) else { return }

        if localSent > 0 || relayedVia != nil {
            var delivery: [String] = []
            if localSent > 0 { delivery.append("本机局域网广播（\(localSent) 个网卡）") }
            if let relayHost = relayedVia {
                delivery.append("经 \(relayHost) 代理转发")
            }
            let sent = "已发送唤醒请求（\(delivery.joined(separator: " + "))）"
            wakeMessages[peer.id] = "\(sent)，正在检查主机是否上线…"
            pendingWakeChecks[peer.id] = PendingWakeCheck(hostname: peer.hostname, sentSummary: sent)
            scheduledFollowUp = true
            scheduleWakeCheck(for: targetWorkspace)
        } else {
            wakeMessages[peer.id] = "唤醒请求发送失败。检查 Wi-Fi 连接后再次唤醒。"
        }
    }

    @MainActor
    private func scheduleWakeCheck(for targetWorkspace: WorkspaceScope) {
        guard isVisible, activeWorkspaceScope == targetWorkspace, !pendingWakeChecks.isEmpty else { return }
        wakeCheckTask?.cancel()
        let checkID = UUID()
        wakeCheckID = checkID
        wakeCheckTask = Task { @MainActor in
            defer {
                if wakeCheckID == checkID {
                    wakeCheckTask = nil
                    wakeCheckID = nil
                }
            }
            do {
                try await Task.sleep(nanoseconds: 3_500_000_000)
            } catch {
                return
            }
            guard isActiveWakeCheck(checkID, workspace: targetWorkspace) else { return }
            await refreshPeers()
            guard isActiveWakeCheck(checkID, workspace: targetWorkspace) else { return }

            let checks = pendingWakeChecks
            pendingWakeChecks.removeAll()
            guard !checks.isEmpty else { return }

            let onlineIds = discoveryError == nil ? Set(onlinePeers.map(\.id)) : []
            var onlineHostnames: [String] = []
            for (peerId, check) in checks {
                wakingIds.remove(peerId)
                if onlineIds.contains(peerId) {
                    onlineHostnames.append(check.hostname)
                    wakeMessages.removeValue(forKey: peerId)
                } else {
                    wakeMessages[peerId] = "\(check.sentSummary)。主机可能需要 10–30 秒启动，稍后下拉刷新。"
                }
            }
            if !onlineHostnames.isEmpty {
                infoBanner = "\(onlineHostnames.sorted().joined(separator: "、")) 已上线。"
            }
        }
    }

    private func refreshPreview(for peer: PeerDevice) async {
        guard !previewingIds.contains(peer.id) else { return }
        previewingIds.insert(peer.id)
        defer { previewingIds.remove(peer.id) }
        do {
            let reused = (utilityPeer?.id == peer.id) ? utilityTunnel : nil
            let tun: TunnelConnectionInfo
            let shouldClose: Bool
            if let existing = reused {
                tun = existing
                shouldClose = false
            } else {
                tun = try await RustCoreBridge.connectPeer(
                    passphrase: config.passphrase,
                    kdfVersion: config.kdfVersion,
                    peer: peer,
                    inviteCode: config.inviteCode,
                    workspaceRelayURL: config.relayURL
                )
                shouldClose = true
            }
            defer {
                if shouldClose {
                    RustCoreBridge.disconnectPeer(sessionId: tun.session_id)
                }
            }
            let preview = try await RustCoreBridge.fetchPreview(
                baseURL: tun.sidecarBaseURL,
                trustToken: config.trustToken,
                refresh: true,
                maxWidth: 640
            )
            if let b64 = preview.data_base64,
               let data = Data(base64Encoded: b64),
               let img = UIImage(data: data)
            {
                previews[peer.id] = img
            }
        } catch {
            errorBanner = "刷新桌面预览失败: \(error.localizedDescription)"
        }
    }
}
