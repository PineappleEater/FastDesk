import SwiftUI

struct DeviceListView: View {
    @EnvironmentObject private var devices: MyDevices
    @Environment(\.dynamicTypeSize) private var dynamicTypeSize

    @Environment(\.scenePhase) private var scenePhase
    @AppStorage("home.computer") private var chosen = ""
    @State private var inspecting: PeerDevice?

    let config: WorkspaceConfig
    let knownPeers: [PeerDevice]
    let namespaceId: String
    /// Shared with the Files and Tools pages.
    @Binding var peers: [PeerDevice]
    @Binding var page: HomePage
    let onMergeKnownPeers: ([PeerDevice]) -> Void
    let onConnectPeer: (PeerDevice, TunnelConnectionInfo, ConnectionTrace) -> Void
    @Environment(\.accessibilityReduceMotion) private var reduceConnectionMotion
    @State private var pendingConnection: ConnectionTrace?

    private struct WorkspaceScope: Equatable {
        let namespaceId: String
        let passphrase: String
        let rendezvousURL: String
        let inviteCode: String
    }

    private struct PendingWakeCheck {
        let hostname: String
        let sentSummary: String
    }

    @State private var previews: [String: UIImage] = [:]
    @State private var previewRequests: [String: UUID] = [:]
    @State private var previewEpoch = 0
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

    @State private var utilityTunnel: TunnelConnectionInfo?
    @State private var utilityPeer: PeerDevice?
    @State private var showFilesSheet: Bool = false
    @State private var showClipboardSheet: Bool = false
    @State private var showTerminalSheet: Bool = false

    @State private var unlockPromptPeer: PeerDevice?
    @State private var unlockPasswordInput: String = ""
    @State private var unlockFailure: String?
    @State private var unlockSaveToKeychain: Bool = true

    private let deviceId = UIDevice.current.identifierForVendor?.uuidString ?? "ios-mobile"

    private var workspaceScope: WorkspaceScope {
        WorkspaceScope(
            namespaceId: namespaceId,
            passphrase: config.passphrase,
            rendezvousURL: config.rendezvousURL,
            inviteCode: config.inviteCode
        )
    }

    private var onlinePeers: [PeerDevice] {
        devices.visible(peers, config).filter { $0.online }
    }

    private var offlinePeers: [PeerDevice] {
        devices.visible(peers, config).filter { !$0.online }
    }

    private func deviceList(_ size: CGSize) -> some View {
        let layout = MobileLayout(size: size, oneOnlineDevice: offlinePeers.isEmpty && onlinePeers.count == 1,
                                  largeText: dynamicTypeSize.isAccessibilitySize)
        let deviceColumns = Array(repeating: GridItem(.flexible(minimum: 0), spacing: 12, alignment: .top),
                                  count: layout.columns)
        return ScrollView {
            VStack(spacing: 14) {
                if isRefreshing && peers.isEmpty { ProgressView().frame(minHeight: 156) }

                if !isRefreshing && (onlinePeers.isEmpty || discoveryError != nil) {
                    emptyStateCard
                }
                if !onlinePeers.isEmpty {
                    LazyVGrid(columns: deviceColumns, spacing: 12) {
                        ForEach(onlinePeers) { peer in
                            onlineDeviceCard(for: peer, previewHeight: layout.previewHeight)
                        }
                    }
                }

                if !offlinePeers.isEmpty {
                    VStack(alignment: .leading, spacing: 10) {
                        HStack {
                            Label(mobileActionLabel("离线设备", "Offline devices"), systemImage: "moon.zzz.fill")
                                .font(.subheadline.weight(.semibold))
                                .foregroundColor(.secondary)
                            Spacer()
                            Text(mobileActionLabel("\(offlinePeers.count) 台", "\(offlinePeers.count)"))
                                .font(.caption)
                                .foregroundColor(.secondary)
                        }
                        .padding(.horizontal, 4)
                        .padding(.top, 6)

                        LazyVGrid(columns: deviceColumns, spacing: 10) {
                            ForEach(offlinePeers) { peer in
                                offlineDeviceCard(for: peer)
                            }
                        }
                    }
                }
            }
            .padding(.horizontal, 16)
            .padding(.vertical, layout.short ? 2 : 12)
            .frame(maxWidth: layout.contentWidth)
            .frame(maxWidth: .infinity)
            .animation(reduceConnectionMotion ? nil : .easeOut(duration: 0.25), value: peers.map { $0.id + ($0.online ? "+" : "-") })
        }
        .refreshable { await refreshPeers() }
    }

    var body: some View {
        NavigationStack {
            GeometryReader { proxy in
                deviceList(proxy.size)
            }
            .navigationTitle(mobileActionLabel("设备", "Devices"))
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                HomeTitle(title: mobileActionLabel("设备", "Devices"),
                          detail: isRefreshing && peers.isEmpty ? mobileActionLabel("正在查找设备…", "Looking for devices…")
                              : mobileActionLabel("\(onlinePeers.count) 台在线", "\(onlinePeers.count) online"))
                ToolbarItem(placement: .topBarTrailing) {
                    UpdateAction()
                }
                ToolbarItem(placement: .topBarTrailing) {
                    Button { devices.presented = true } label: { Image(systemName: "plus") }
                        .accessibilityLabel(mobileActionLabel("添加设备", "Add a device"))
                }
            }
            .toolbar(inspecting == nil ? .visible : .hidden, for: .navigationBar)
            .toolbar(inspecting == nil && pendingConnection == nil ? .visible : .hidden, for: .tabBar)
            .accessibilityHidden(inspecting != nil)
            .overlay {
                if let peer = inspecting, let image = previews[peer.id] {
                    ScreenshotViewer(image: image, name: peer.hostname, refreshing: previewRequests[peer.id] != nil,
                        refresh: { Task { await refreshPreview(for: peer) } }, close: { inspecting = nil })
                }
            }
            .onChange(of: scenePhase) { phase in
                if phase == .active { previewEpoch += 1 }
                else { pendingConnection?.backdrop = nil; clearPreviews() }
            }
            .task(id: config) {
                await refreshPeers()
            }
            .onChange(of: workspaceScope) { nextScope in
                clearPreviews()
                activeWorkspaceScope = nextScope
                cancelWakeWork(clearMessages: true)
                infoBanner = nil
                errorBanner = nil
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
                // The settings page keeps wake checks and previews. A desktop does not.
                guard page == .devices else { return }
                isVisible = false
                clearPreviews()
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
        .overlay {
            ZStack {
                if let pendingConnection {
                    ConnectionTimeline(trace: pendingConnection)
                        .transition(.opacity)
                } else if let notice = errorBanner ?? infoBanner {
                    let isError = errorBanner != nil
                    GeometryReader { geo in
                        ZStack {
                            Color.black.opacity(0.28)
                                .ignoresSafeArea()
                                .onTapGesture {
                                    if isError { self.errorBanner = nil } else { self.infoBanner = nil }
                                }
                            VStack(spacing: 12) {
                                ScrollView(.vertical, showsIndicators: true) {
                                    VStack(spacing: 10) {
                                        Image(systemName: isError ? "exclamationmark.triangle.fill" : "checkmark.circle.fill")
                                            .font(.title2)
                                            .foregroundColor(isError ? .orange : .green)
                                        Text(isError ? StreamView.localizeStreamError(notice) : notice)
                                            .font(.subheadline.weight(.medium))
                                            .foregroundStyle(.primary)
                                            .multilineTextAlignment(.center)
                                    }
                                    .frame(maxWidth: .infinity)
                                }
                                .frame(maxHeight: max(60, geo.size.height - 140))
                                Button(mobileActionLabel("知道了", "OK")) {
                                    if isError { self.errorBanner = nil } else { self.infoBanner = nil }
                                }
                                .mobileButton(prominent: true)
                                .controlSize(.small)
                            }
                            .padding(.horizontal, 24)
                            .padding(.vertical, 20)
                            .frame(maxWidth: 360, maxHeight: max(140, geo.size.height - 32))
                            .remoteSurface(RoundedRectangle(cornerRadius: Corner.large, style: .continuous))
                            .padding(.horizontal, 32)
                        }
                        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .center)
                    }
                    .transition(.opacity)
                }
            }
            .animation(reduceConnectionMotion ? nil : .easeInOut(duration: 0.22),
                       value: pendingConnection != nil)
            .animation(reduceConnectionMotion ? nil : .easeInOut(duration: 0.2),
                       value: (errorBanner ?? infoBanner) != nil)
        }
    }

    // MARK: - Header & Empty States

    private var emptyStateCard: some View {
        VStack(spacing: 12) {
            if peers.isEmpty {
                Image(systemName: "desktopcomputer.trianglebadge.exclamationmark")
                    .font(.system(size: 34))
                    .foregroundColor(.secondary)
            }
            Text(discoveryError == nil
                 ? mobileActionLabel("暂未发现在线设备", "No devices online")
                 : mobileActionLabel("设备扫描遇到问题", "Couldn’t scan for devices"))
                .font(.headline)
            Text(discoveryError ?? (offlinePeers.isEmpty
                 ? mobileActionLabel("请打开电脑上的 FastDesk，确认两端已加入同一工作区。", "Open FastDesk on your computer and join the same workspace.")
                 : mobileActionLabel("试试唤醒离线设备，或重新扫描。", "Try waking a device or scanning again.")))
                .font(.caption)
                .foregroundColor(.secondary)
                .multilineTextAlignment(.center)
                .padding(.horizontal, 20)
            Button(mobileActionLabel("重新扫描", "Scan again")) {
                Task { await refreshPeers() }
            }
            .mobileButton()
            .controlSize(.large)
        }
        .frame(maxWidth: .infinity)
        .padding(.vertical, peers.isEmpty ? 36 : 16)
    }

    // MARK: - Online Device Card

    private func onlineDeviceCard(for peer: PeerDevice, previewHeight: CGFloat) -> some View {
        VStack(alignment: .leading, spacing: 12) {
            deviceHeader(for: peer)

            DesktopPreview(
                id: peer.id, image: previews[peer.id], icon: peer.osSymbolName, hostname: peer.hostname,
                maxHeight: previewHeight, expand: { inspecting = peer },
                connecting: connectingId == peer.id, busy: connectingId != nil,
                refreshing: previewRequests[peer.id] != nil,
                connect: { Task { await connect(to: peer) } },
                refresh: { Task { await refreshPreview(for: peer) } }
            )

            if peer.media_engine?.lowercased() == "paused" {
                Text(mobileActionLabel(
                    "远端画面已暂停，仍可使用终端、文件和剪贴板。",
                    "Video is paused. Terminal, files, and clipboard are available."
                ))
                .font(.caption)
                .foregroundStyle(.secondary)
            }

            if dynamicTypeSize.isAccessibilitySize {
                let minCol: CGFloat = dynamicTypeSize >= .accessibility2 ? 220 : 128
                LazyVGrid(columns: [GridItem(.adaptive(minimum: minCol), spacing: 8, alignment: .leading)], spacing: 4) {
                    deviceUtilities(for: peer, expanded: true)
                }
            } else {
                HStack(spacing: 4) { deviceUtilities(for: peer, expanded: false) }
            }
        }
        .padding(.horizontal, 4).padding(.vertical, 6)
        .task(id: previewEpoch) {
            try? await Task.sleep(nanoseconds: 250_000_000)
            guard !Task.isCancelled else { return }
            await refreshPreview(for: peer, manual: false)
        }
    }

    /// The dot says online. At the right, More stands above how the computer is reached.
    private func deviceHeader(for peer: PeerDevice) -> some View {
        HStack(alignment: .center, spacing: 10) {
            Image(systemName: peer.osSymbolName)
                .font(dynamicTypeSize.isAccessibilitySize ? .body : .title2)
                .foregroundStyle(peer.online ? Color.accentColor : Color.secondary)
                .frame(minWidth: 28).accessibilityHidden(true)
            VStack(alignment: .leading, spacing: 4) {
                HStack(alignment: .firstTextBaseline, spacing: 8) {
                    OnlineDot(online: peer.online)
                    Text(peer.hostname).font(.title3.weight(.semibold)).lineLimit(2)
                }
                Text(peer.device_id.hasPrefix("qr-") ? peer.os + " · " + mobileActionLabel("已配对", "Paired") : peer.os)
                    .font(.subheadline).foregroundStyle(.secondary).lineLimit(1)
                if dynamicTypeSize >= .xLarge {
                    Text(peer.linkBadgeText).font(.subheadline.monospacedDigit()).foregroundStyle(.secondary).lineLimit(2)
                }
            }
            .accessibilityElement(children: .combine)
            Spacer(minLength: 4)
            VStack(alignment: .trailing, spacing: 0) {
                Button {
                    chosen = peer.id
                    page = .tools
                } label: {
                    Image(systemName: "ellipsis").font(.body.weight(.semibold))
                        .frame(width: 44, height: 32, alignment: .trailing)
                        .contentShape(Rectangle().inset(by: -6))
                }
                .buttonStyle(.plain)
                .accessibilityLabel(mobileActionLabel("\(peer.hostname) 的更多工具", "More tools for \(peer.hostname)"))
                .accessibilityIdentifier("device.more")
                if dynamicTypeSize < .xLarge {
                    Text(peer.linkBadgeText).font(.subheadline.monospacedDigit()).foregroundStyle(.secondary).lineLimit(1).minimumScaleFactor(0.75).layoutPriority(1)
                }
            }
        }
    }

    @ViewBuilder
    private func deviceUtilities(for peer: PeerDevice, expanded: Bool) -> some View {
        Button {
            Task { await openUtility(peer: peer, target: .files) }
        } label: {
            deviceUtilityLabel(mobileActionLabel("文件", "Files"), icon: "folder", expanded: expanded)
        }
        .buttonStyle(.plain)
        .disabled(connectingId != nil)

        Button {
            Task { await openUtility(peer: peer, target: .terminal) }
        } label: {
            deviceUtilityLabel(mobileActionLabel("终端", "Terminal"), icon: "terminal", expanded: expanded)
        }
        .buttonStyle(.plain)
        .disabled(connectingId != nil)

        Button {
            Task { await openUtility(peer: peer, target: .clipboard) }
        } label: {
            deviceUtilityLabel(mobileActionLabel("剪贴板", "Clipboard"), icon: "clipboard", expanded: expanded)
        }
        .buttonStyle(.plain)
        .disabled(connectingId != nil)

        if peer.isWindows && !peer.isMacOS {
            Button {
                triggerWindowsUnlock(for: peer)
            } label: {
                if unlockingId == peer.id {
                    ProgressView()
                        .controlSize(.mini)
                        .frame(minWidth: 44, maxWidth: .infinity, minHeight: 44)
                        .accessibilityLabel(Text(mobileActionLabel("正在解锁…", "Unlocking…")))
                } else {
                    deviceUtilityLabel(
                        mobileActionLabel("解锁", "Unlock"),
                        icon: KeychainPasswordStore.hasSavedPassword(for: peer.endpoint_id) ? "lock.open" : "key",
                        expanded: expanded
                    )
                }
            }
            .buttonStyle(.plain)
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
                        Label(mobileActionLabel("清除保存的密码", "Remove saved password"), systemImage: "trash")
                    }
                }
            }
        }
    }

    private func deviceUtilityLabel(_ title: String, icon: String, expanded: Bool) -> some View {
        Group {
            if expanded {
                Label(title, systemImage: icon).frame(maxWidth: .infinity, alignment: .leading)
            } else {
                VStack(spacing: 5) {
                    Image(systemName: icon).font(.body).frame(height: 22)
                    Text(title).multilineTextAlignment(.center)
                        .lineLimit(2).minimumScaleFactor(0.9)
                }
            }
        }
        .font(.caption.weight(.medium))
        .fixedSize(horizontal: false, vertical: true)
        .frame(minWidth: 44, maxWidth: .infinity, minHeight: 44)
        .padding(.vertical, 6)
        .contentShape(Rectangle())
    }

    // MARK: - Offline Remembered Device Card (WOL)

    private func offlineDeviceCard(for peer: PeerDevice) -> some View {
        let macs = peer.effectiveMacAddrs
        return VStack(alignment: .leading, spacing: 10) {
            VStack(alignment: .leading, spacing: 3) {
                deviceHeader(for: peer)
                if let firstMac = macs.first {
                    Text(macs.count > 1
                         ? mobileActionLabel("\(firstMac) 等 \(macs.count) 个网卡", "\(firstMac) +\(macs.count - 1) more")
                         : firstMac)
                        .font(.system(.caption, design: .monospaced))
                        .foregroundColor(.secondary)
                } else {
                    Text(mobileActionLabel(
                        "设备上线后可记录唤醒地址",
                        "Wake address available after discovery"
                    ))
                        .font(.caption)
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
                             : mobileActionLabel("唤醒电脑", "Wake computer"))
                            .font(.subheadline.weight(.semibold))
                            .fixedSize(horizontal: false, vertical: true)
                    }
                    .frame(maxWidth: .infinity, minHeight: 44)
                }
                .mobileButton()
                .controlSize(.regular)
                .disabled(isWaking || connectingId != nil)
                if let message = wakeMessages[peer.id] {
                    Text(message)
                        .font(.footnote)
                        .foregroundColor(.secondary)
                }
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(.horizontal, 4).padding(.vertical, 6)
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
                            Text(mobileActionLabel("解锁 \(peer.hostname)", "Unlock \(peer.hostname)"))
                                .font(.headline)
                            Text(mobileActionLabel(
                                "通过加密连接发送 Windows 登录密码并解锁桌面。",
                                "Sends your Windows sign-in password over the end-to-end encrypted tunnel to unlock the desktop."
                            ))
                                .font(.caption)
                                .foregroundColor(.secondary)
                        }
                    }
                    .padding(.vertical, 4)
                }

                Section(mobileActionLabel("Windows 登录密码", "Windows password")) {
                    if let unlockFailure { Text(unlockFailure).foregroundStyle(.red) }
                    SecureField(mobileActionLabel("密码或 PIN", "Password or PIN"), text: $unlockPasswordInput)
                        .textContentType(.password)
                    Toggle(mobileActionLabel("保存在这台设备上，下次自动解锁", "Save on this device and unlock automatically"), isOn: $unlockSaveToKeychain)
                }

                Section {
                    Button {
                        let pw = unlockPasswordInput
                        let save = unlockSaveToKeychain
                        unlockPromptPeer = nil
                        unlockFailure = nil
                        Task { await performWindowsUnlock(peer: peer, password: pw, saveToKeychain: save) }
                    } label: {
                        HStack {
                            Spacer()
                            Label(mobileActionLabel("解锁", "Unlock"), systemImage: "lock.open.fill")
                                .font(.headline)
                            Spacer()
                        }
                    }
                    .disabled(unlockPasswordInput.isEmpty)
                }
            }
            .navigationTitle(mobileActionLabel("解锁电脑", "Unlock computer"))
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button(mobileActionLabel("取消", "Cancel")) { unlockPromptPeer = nil; unlockFailure = nil }
                }
            }
        }
        .presentationDetents(dynamicTypeSize.isAccessibilitySize ? [.large] : [.medium, .large])
    }

    private enum UtilityTarget { case terminal, files, clipboard }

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
        if let discoveryConfig, discoveryConfig.passphrase != config.passphrase {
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
        let visible = Set(onlinePeers.map(\.id))
        if let inspecting, !visible.contains(inspecting.id) { self.inspecting = nil }
        previews = previews.filter { visible.contains($0.key) }
        previewRequests.removeAll()
        previewEpoch += 1

        let discoveredOnline = mergedList.filter { $0.online && advertisedOnline.contains($0.id) }
        if !discoveredOnline.isEmpty {
            for peer in discoveredOnline { wakeMessages.removeValue(forKey: peer.id) }
            onMergeKnownPeers(discoveredOnline)
        }

        if bothFailed {
            discoveryError = mobileActionLabel("局域网和云端扫描均失败。检查网络连接后重试。", "Could not search the local network or online. Check the network and try again.")
        } else if advertisedOnline.isEmpty && rvResult == nil {
            discoveryError = mobileActionLabel("云端扫描失败。检查网络连接或工作区设置后重试。", "Could not search online. Check the network or workspace settings and try again.")
        } else if advertisedOnline.isEmpty && lanResult == nil {
            discoveryError = mobileActionLabel("局域网里没有找到电脑。检查手机和电脑的 Wi-Fi 后重试。", "Could not search the local network. Check Wi-Fi on both devices and try again.")
        } else {
            discoveryError = nil
        }
    }

    // MARK: - Actions: Connect Desktop, Terminal/Files/Clipboard, Unlock, WOL

    private func connect(to peer: PeerDevice) async {
        guard connectingId == nil, unlockingId == nil, peer.online else { return }
        connectingId = peer.id
        let trace = ConnectionTrace(peer.hostname, backdrop: previews[peer.id])
        pendingConnection = trace
        defer { connectingId = nil; pendingConnection = nil }
        do {
            let tunnel = try await RustCoreBridge.connectPeer(
                passphrase: config.passphrase,
                peer: peer,
                inviteCode: config.inviteCode,
                workspaceRelayURL: config.relayURL
            )
            trace.selected(tunnel)
            if let health = try? await RustCoreBridge.fetchHealth(
                baseURL: tunnel.sidecarBaseURL,
                trustToken: config.trustToken
            ), health.media_engine?.lowercased() == "paused" {
                RustCoreBridge.disconnectPeer(sessionId: tunnel.session_id)
                errorBanner = mobileActionLabel(
                    "\(peer.hostname) 暂停了远程画面，终端、文件和剪贴板仍可使用。",
                    "\(peer.hostname) paused its picture. Terminal, files and clipboard still work."
                )
                return
            }
            guard isVisible, scenePhase == .active, activeWorkspaceScope == workspaceScope else {
                RustCoreBridge.disconnectPeer(sessionId: tunnel.session_id)
                return
            }
            onConnectPeer(peer, tunnel, trace)
        } catch {
            errorBanner = mobileActionLabel("连接 \(peer.hostname) 失败: \(error.localizedDescription)", "Could not connect to \(peer.hostname): \(error.localizedDescription)")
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
        guard connectingId == nil, unlockingId == nil, peer.online else { return }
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
                    peer: peer,
                    inviteCode: config.inviteCode,
                    workspaceRelayURL: config.relayURL
                )
                guard isVisible, scenePhase == .active, activeWorkspaceScope == workspaceScope else {
                    RustCoreBridge.disconnectPeer(sessionId: tun.session_id)
                    return
                }
                utilityTunnel = tun
                utilityPeer = peer
            }
            switch target {
            case .terminal: showTerminalSheet = true
            case .files: showFilesSheet = true
            case .clipboard: showClipboardSheet = true
            }
        } catch {
            errorBanner = mobileActionLabel("没有连上：\(error.localizedDescription)", "Could not connect: \(error.localizedDescription)")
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
        guard !password.isEmpty, connectingId == nil, unlockingId == nil else { return }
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
            let kept = !saveToKeychain || KeychainPasswordStore.save(password: password, for: peer.endpoint_id)
            errorBanner = kept ? nil : mobileActionLabel("密码没有保存", "The password was not saved")
            infoBanner = "\(peer.hostname)：\(res.message ?? mobileActionLabel("电脑已解锁", "Unlocked"))"
        } catch {
            guard isVisible, activeWorkspaceScope == workspaceScope else { return }
            unlockFailure = mobileActionLabel("解锁失败，请检查连接和密码。", "Check the connection and password, then try again.")
            unlockPasswordInput = ""
            unlockSaveToKeychain = saveToKeychain
            unlockPromptPeer = peer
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
            errorBanner = mobileActionLabel("还不知道怎么唤醒 \(peer.hostname)，先在它开机时连接一次", "Connect to \(peer.hostname) once while it is on, to be able to wake it later")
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
            let sent = mobileActionLabel("已发送唤醒请求", "Wake request sent")
            wakeMessages[peer.id] = sent
            pendingWakeChecks[peer.id] = PendingWakeCheck(hostname: peer.hostname, sentSummary: sent)
            scheduledFollowUp = true
            scheduleWakeCheck(for: targetWorkspace)
        } else {
            wakeMessages[peer.id] = mobileActionLabel("唤醒请求发送失败。检查 Wi-Fi 连接后再次唤醒。", "Could not send the wake request. Check Wi-Fi and try again.")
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
                    wakeMessages[peerId] = mobileActionLabel("\(check.sentSummary)。电脑可能需要 10–30 秒启动，稍后下拉刷新。", "\(check.sentSummary). It may take 10–30 seconds to start. Pull down to refresh.")
                }
            }
            if !onlineHostnames.isEmpty {
                infoBanner = mobileActionLabel("\(onlineHostnames.sorted().joined(separator: "、")) 已上线。", "\(onlineHostnames.sorted().joined(separator: ", ")) is online.")
            }
        }
    }

    private func clearPreviews() {
        inspecting = nil
        previews.removeAll()
        previewRequests.removeAll()
    }

    @MainActor
    private func refreshPreview(for peer: PeerDevice, manual: Bool = true) async {
        guard isVisible, scenePhase == .active, connectingId == nil,
              activeWorkspaceScope == workspaceScope, previewRequests[peer.id] == nil else { return }
        let request = UUID()
        previewRequests[peer.id] = request
        defer {
            if previewRequests[peer.id] == request { previewRequests[peer.id] = nil }
        }
        func current() -> Bool {
            !Task.isCancelled && isVisible && scenePhase == .active && previewRequests[peer.id] == request
                && activeWorkspaceScope == workspaceScope && connectingId == nil
        }
        do {
            // A preview never takes ownership of an open file or terminal session.
            let tun = try await RustCoreBridge.connectPeer(
                passphrase: config.passphrase, peer: peer, inviteCode: config.inviteCode,
                workspaceRelayURL: config.relayURL)
            defer { RustCoreBridge.disconnectPeer(sessionId: tun.session_id) }
            guard current() else { return }
            let preview = try await RustCoreBridge.fetchPreview(
                baseURL: tun.sidecarBaseURL, trustToken: config.trustToken, refresh: manual, maxWidth: 960)
            guard current() else { return }
            guard preview.ok, let b64 = preview.data_base64, let data = Data(base64Encoded: b64),
                  let img = UIImage(data: data) else { throw URLError(.cannotDecodeContentData) }
            previews[peer.id] = img
        } catch {
            if manual && current() {
                errorBanner = mobileActionLabel("无法刷新截图，请稍后重试。", "Couldn’t refresh the preview. Try again later.")
            }
        }
    }
}

/// Separate controls keep refresh taps and scroll gestures out of the connect action.
private struct DesktopPreview: View {
    let id: String
    let image: UIImage?
    let icon: String
    let hostname: String
    let maxHeight: CGFloat
    let expand: () -> Void
    let connecting: Bool
    let busy: Bool
    let refreshing: Bool
    let connect: () -> Void
    let refresh: () -> Void
    @State private var hovering = false

    /// The shape of the last picture, so that the page does not move when the next one arrives.
    private var ratio: CGFloat {
        let key = "preview.ratio." + id
        guard let image, image.size.height > 0 else {
            let last = UserDefaults.standard.double(forKey: key)
            return last > 0 ? CGFloat(last) : 16.0 / 10
        }
        let now = min(2.4, max(0.65, image.size.width / image.size.height))
        if UserDefaults.standard.double(forKey: key) != Double(now) { UserDefaults.standard.set(Double(now), forKey: key) }
        return now
    }

    var body: some View {
        ZStack(alignment: .bottomTrailing) {
            Button(action: connect) {
                Color(uiColor: .tertiarySystemFill)
                    .aspectRatio(ratio, contentMode: .fit)
                    .overlay {
                        if image == nil {
                            VStack(spacing: 12) {
                                Image(systemName: icon).font(.largeTitle)
                                Text(refreshing
                                     ? mobileActionLabel("正在加载截图…", "Loading preview…")
                                     : mobileActionLabel("暂无截图，轻点连接", "Tap to connect without a preview"))
                                    .font(.caption)
                            }.foregroundStyle(.secondary).transition(.opacity)
                        }
                        FadingImage(image: image)
                    }
                    .clipped()
                    .contentShape(Rectangle())
            }
            .buttonStyle(PreviewButtonStyle(hovering: hovering && !busy, connecting: connecting))
            .onHover { hovering = $0 }
            .disabled(busy)
            .accessibilityLabel(Text(connecting
                ? mobileActionLabel("正在连接 \(hostname)", "Connecting to \(hostname)")
                : mobileActionLabel("连接 \(hostname)", "Connect to \(hostname)")))

            if image != nil {
                Button(action: expand) {
                    Image(systemName: "arrow.up.left.and.arrow.down.right")
                        .frame(width: 44, height: 44)
                        .remoteSurface(Circle(), interactive: true)
                }
                .buttonStyle(.plain)
                .accessibilityLabel(mobileActionLabel("查看截图", "View screenshot"))
                .padding(8).frame(maxWidth: .infinity, alignment: .leading)
                .transition(.opacity)
            }

            Button(action: refresh) {
                Group {
                    if refreshing {
                        ProgressView().controlSize(.small)
                    } else {
                        Image(systemName: "arrow.clockwise").font(.body.weight(.medium))
                    }
                }
                .frame(width: 44, height: 44)
                .contentShape(Rectangle())
                .remoteSurface(Circle(), interactive: true)
            }
            .buttonStyle(.plain)
            .accessibilityLabel(Text(mobileActionLabel("刷新预览", "Refresh preview")))
            .disabled(busy || refreshing)
            .padding(8)
        }
        .frame(minWidth: 132, maxWidth: max(132, maxHeight * ratio))
        .frame(maxWidth: .infinity)
        .animation(.easeInOut(duration: 0.35), value: image == nil)
    }
}

private struct PreviewButtonStyle: ButtonStyle {
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    let hovering: Bool
    let connecting: Bool

    func makeBody(configuration: Configuration) -> some View {
        let active = hovering || configuration.isPressed || connecting
        configuration.label
            .scaleEffect(active && !reduceMotion ? 1.05 : 1)
            .blur(radius: active && !reduceMotion ? 2 : 0)
            .overlay {
                if connecting {
                    Color.black.opacity(0.48)
                    ProgressView().tint(.white)
                } else if active {
                    Color.black.opacity(0.12)
                }
            }
            .clipShape(RoundedRectangle(cornerRadius: Corner.small, style: .continuous))
            .animation(reduceMotion ? nil : .easeOut(duration: 0.16), value: active)
    }
}

/// A new picture fades in over the one before it, or over the empty frame.
struct FadingImage: View {
    let image: UIImage?

    var body: some View {
        ZStack {
            if let image {
                Image(uiImage: image).resizable().scaledToFill()
                    .id(ObjectIdentifier(image))
                    .transition(.asymmetric(insertion: .opacity, removal: .opacity.animation(.linear(duration: 0.1).delay(0.35))))
            }
        }
        .animation(.easeInOut(duration: 0.35), value: image.map(ObjectIdentifier.init))
    }
}

struct OnlineDot: View {
    let online: Bool

    var body: some View {
        Circle().fill(online ? Color.green : Color.secondary.opacity(0.5)).frame(width: 8, height: 8)
            .alignmentGuide(.firstTextBaseline) { $0[.bottom] + 3 }
            .accessibilityElement()
            .accessibilityLabel(online ? mobileActionLabel("在线", "Online") : mobileActionLabel("离线", "Offline"))
    }
}
