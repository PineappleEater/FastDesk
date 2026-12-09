import SwiftUI

struct DeviceListView: View {
    let config: WorkspaceConfig
    let knownPeers: [PeerDevice]
    let namespaceId: String
    @Binding var themePreference: ThemePreference
    let onEditWorkspace: () -> Void
    let onMergeKnownPeers: ([PeerDevice]) -> Void
    let onConnectPeer: (PeerDevice, TunnelConnectionInfo) -> Void

    @State private var peers: [PeerDevice] = []
    @State private var previews: [String: UIImage] = [:]
    @State private var previewingIds: Set<String> = []
    @State private var isRefreshing: Bool = false
    @State private var connectingId: String?
    @State private var wakingId: String?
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

                    if onlinePeers.isEmpty && offlinePeers.isEmpty && !isRefreshing {
                        emptyStateCard
                    } else {
                        if !onlinePeers.isEmpty {
                            LazyVStack(spacing: 12) {
                                ForEach(onlinePeers) { peer in
                                    onlineDeviceCard(for: peer)
                                }
                            }
                        } else if !isRefreshing {
                            emptyOnlineNotice
                        }

                        if !offlinePeers.isEmpty {
                            VStack(alignment: .leading, spacing: 10) {
                                HStack {
                                    Label("离线设备", systemImage: "moon.zzz.fill")
                                        .font(.subheadline.weight(.semibold))
                                        .foregroundColor(.secondary)
                                    Spacer()
                                    Text("\(offlinePeers.count) 台")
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
            .task(id: "\(namespaceId)|\(config.rendezvousURL)|\(config.passphrase)") {
                await refreshPeers()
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
            .onDisappear {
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
                     ? "局域网 mDNS 自动发现 · \(config.relayURL.isEmpty ? "默认中继" : config.relayURL)"
                     : (config.relayURL.isEmpty ? "LAN + Rendezvous · 默认中继" : config.relayURL))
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
            Image(systemName: "desktopcomputer.trianglebadge.exclamationmark")
                .font(.system(size: 34))
                .foregroundColor(.secondary)
            Text("暂未发现同工作区在线桌面")
                .font(.headline)
            Text("同一 Wi-Fi 下会自动通过局域网 mDNS 发现，跨网请确保桌面端已加入同一工作区。")
                .font(.caption)
                .foregroundColor(.secondary)
                .multilineTextAlignment(.center)
                .padding(.horizontal, 20)
            Button("重新扫描局域网与工作区") {
                Task { await refreshPeers() }
            }
            .buttonStyle(.borderedProminent)
            .controlSize(.small)
        }
        .frame(maxWidth: .infinity)
        .padding(.vertical, 36)
        .background(Color(.secondarySystemGroupedBackground), in: RoundedRectangle(cornerRadius: 16, style: .continuous))
    }

    private var emptyOnlineNotice: some View {
        HStack(spacing: 10) {
            Image(systemName: "wifi.exclamationmark")
                .foregroundColor(.secondary)
            Text("当前无在线设备，可在下方一键唤醒离线主机或下拉重新扫描。")
                .font(.caption)
                .foregroundColor(.secondary)
            Spacer()
        }
        .padding(12)
        .background(Color(.secondarySystemGroupedBackground), in: RoundedRectangle(cornerRadius: 12))
    }

    // MARK: - Online Device Card

    private func onlineDeviceCard(for peer: PeerDevice) -> some View {
        VStack(alignment: .leading, spacing: 12) {
            // Live desktop preview thumbnail area
            ZStack(alignment: .topLeading) {
                if let img = previews[peer.id] {
                    Image(uiImage: img)
                        .resizable()
                        .scaledToFill()
                        .frame(height: 146)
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
                            Text("轻触进入 \(peer.codec_summary.isEmpty ? "FastDesk Core" : peer.codec_summary)")
                                .font(.caption2)
                                .foregroundColor(.white.opacity(0.55))
                        }
                    }
                }

                VStack {
                    HStack {
                        HStack(spacing: 5) {
                            Circle()
                                .fill(Color.green)
                                .frame(width: 7, height: 7)
                            Text("在线")
                                .font(.caption2.weight(.semibold))
                        }
                        .padding(.horizontal, 9)
                        .padding(.vertical, 4)
                        .background(.ultraThinMaterial, in: Capsule())

                        Spacer()

                        Text(peer.linkBadgeText)
                            .font(.caption2.weight(.semibold))
                            .foregroundColor(.white)
                            .padding(.horizontal, 9)
                            .padding(.vertical, 4)
                            .background(peer.linkBadgeColor.opacity(0.9), in: Capsule())
                    }

                    Spacer()

                    HStack {
                        Spacer()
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
                            .frame(width: 28, height: 28)
                            .background(.black.opacity(0.45), in: Circle())
                        }
                        .disabled(connectingId != nil || previewingIds.contains(peer.id))
                    }
                }
                .padding(10)
            }
            .clipShape(RoundedRectangle(cornerRadius: 12, style: .continuous))

            HStack(alignment: .center) {
                VStack(alignment: .leading, spacing: 3) {
                    Text(peer.hostname)
                        .font(.headline)
                    HStack(spacing: 6) {
                        Text(peer.os)
                            .font(.caption)
                            .foregroundColor(.secondary)
                        Text("·")
                            .foregroundColor(.secondary)
                        Text(peer.codec_summary.isEmpty ? "FastDesk Core · HEVC" : peer.codec_summary)
                            .font(.caption)
                            .foregroundColor(.secondary)
                            .lineLimit(1)
                    }
                    if peer.media_ready == false {
                        Text("远端未启用桌面画面（仍可使用终端、文件与剪贴板）")
                            .font(.caption2)
                            .foregroundColor(.orange)
                    }
                }
                Spacer()
                Button {
                    Task { await connect(to: peer) }
                } label: {
                    if connectingId == peer.id {
                        ProgressView()
                            .controlSize(.small)
                            .frame(width: 68)
                    } else {
                        Text("进入桌面")
                            .font(.subheadline.weight(.semibold))
                    }
                }
                .buttonStyle(.borderedProminent)
                .controlSize(.regular)
                .disabled(connectingId != nil)
            }

            HStack(spacing: 8) {
                Button {
                    Task { await openUtility(peer: peer, target: .terminal) }
                } label: {
                    Label("终端", systemImage: "terminal")
                        .font(.caption.weight(.semibold))
                        .frame(maxWidth: .infinity)
                }
                .buttonStyle(.bordered)
                .tint(.green)
                .controlSize(.small)
                .disabled(connectingId != nil)

                Button {
                    Task { await openUtility(peer: peer, target: .files) }
                } label: {
                    Label("文件", systemImage: "folder")
                        .font(.caption.weight(.medium))
                        .frame(maxWidth: .infinity)
                }
                .buttonStyle(.bordered)
                .controlSize(.small)
                .disabled(connectingId != nil)

                Button {
                    Task { await openUtility(peer: peer, target: .clipboard) }
                } label: {
                    Label("剪贴板", systemImage: "doc.on.clipboard")
                        .font(.caption.weight(.medium))
                        .frame(maxWidth: .infinity)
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
                                .frame(maxWidth: .infinity)
                        } else {
                            Label("解锁", systemImage: KeychainPasswordStore.hasSavedPassword(for: peer.endpoint_id) ? "lock.open.fill" : "key.fill")
                                .font(.caption.weight(.medium))
                                .frame(maxWidth: .infinity)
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
                            Label("输入或修改解锁密码", systemImage: "key")
                        }
                        if KeychainPasswordStore.hasSavedPassword(for: peer.endpoint_id) {
                            Button(role: .destructive) {
                                KeychainPasswordStore.delete(for: peer.endpoint_id)
                                infoBanner = "已清除 \(peer.hostname) 的已保存解锁密码"
                            } label: {
                                Label("清除已保存密码", systemImage: "trash")
                            }
                        }
                    }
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

    // MARK: - Offline Remembered Device Card (WOL)

    private func offlineDeviceCard(for peer: PeerDevice) -> some View {
        let macs = peer.effectiveMacAddrs
        return HStack(spacing: 12) {
            ZStack {
                RoundedRectangle(cornerRadius: 12, style: .continuous)
                    .fill(Color.secondary.opacity(0.12))
                    .frame(width: 44, height: 44)
                Image(systemName: peer.osSymbolName)
                    .font(.title3)
                    .foregroundColor(.secondary)
            }

            VStack(alignment: .leading, spacing: 3) {
                HStack(spacing: 6) {
                    Text(peer.hostname)
                        .font(.subheadline.weight(.semibold))
                    Text("离线")
                        .font(.caption2.weight(.medium))
                        .foregroundColor(.secondary)
                        .padding(.horizontal, 6)
                        .padding(.vertical, 2)
                        .background(Color.secondary.opacity(0.14), in: Capsule())
                }
                if let firstMac = macs.first {
                    Text(macs.count > 1 ? "\(firstMac) 等 \(macs.count) 个网卡" : firstMac)
                        .font(.system(.caption2, design: .monospaced))
                        .foregroundColor(.secondary)
                } else {
                    Text("\(peer.os) · 尚未记录网卡 MAC（上线一次后自动记录）")
                        .font(.caption2)
                        .foregroundColor(.secondary)
                        .lineLimit(1)
                }
            }

            Spacer()

            Button {
                Task { await wakeOfflinePeer(peer) }
            } label: {
                if wakingId == peer.id {
                    ProgressView()
                        .controlSize(.small)
                        .frame(width: 64)
                } else {
                    Label("唤醒", systemImage: "bolt.fill")
                        .font(.caption.weight(.semibold))
                }
            }
            .buttonStyle(.borderedProminent)
            .tint(.indigo)
            .controlSize(.small)
            .disabled(macs.isEmpty || wakingId != nil)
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
                            Text("一键解锁 \(peer.hostname)")
                                .font(.headline)
                            Text("经端到端加密通道提交 Windows 登录密码，约 0.7 秒完成免密唤醒桌面。")
                                .font(.caption)
                                .foregroundColor(.secondary)
                        }
                    }
                    .padding(.vertical, 4)
                }

                Section("Windows 登录密码") {
                    SecureField("输入 Windows 账户密码 / PIN", text: $unlockPasswordInput)
                        .textContentType(.password)
                    Toggle("存入本机钥匙串（下次一键免密）", isOn: $unlockSaveToKeychain)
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
                            Label("立即解锁桌面", systemImage: "lock.open.fill")
                                .font(.headline)
                            Spacer()
                        }
                    }
                    .disabled(unlockPasswordInput.isEmpty)
                }
            }
            .navigationTitle("Win11 远端解锁")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("取消") { unlockPromptPeer = nil }
                }
            }
        }
        .presentationDetents([.medium])
    }

    private enum UtilityTarget { case terminal, files, clipboard }

    private func cycleTheme() {
        let all = ThemePreference.allCases
        if let idx = all.firstIndex(of: themePreference) {
            themePreference = all[(idx + 1) % all.count]
        }
    }

    // MARK: - Discovery (LAN mDNS + Rendezvous + Remembered Offline Peers)

    private func refreshPeers() async {
        isRefreshing = true
        defer { isRefreshing = false }

        let rv = config.rendezvousURL.trimmingCharacters(in: .whitespacesAndNewlines)
        let pass = config.passphrase
        let selfId = deviceId

        async let lanTask: [PeerDevice] = {
            (try? await RustCoreBridge.discoverLanPeers(
                passphrase: pass,
                selfDeviceId: selfId,
                timeoutMs: 1500
            )) ?? []
        }()

        async let rvTask: (peers: [PeerDevice], error: String?) = {
            guard !rv.isEmpty else { return ([], nil) }
            do {
                let fetched = try await RustCoreBridge.fetchPeers(config: config, selfDeviceId: selfId)
                return (fetched, nil)
            } catch {
                return ([], error.localizedDescription)
            }
        }()

        let lanPeers = await lanTask
        let rvResult = await rvTask

        var byKey: [String: PeerDevice] = [:]
        var orderedKeys: [String] = []

        func keyFor(_ p: PeerDevice) -> String {
            p.endpoint_id.isEmpty ? p.device_id : p.endpoint_id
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
            let k = keyFor(p)
            byKey[k] = p
            if !orderedKeys.contains(k) { orderedKeys.append(k) }
        }

        // 2. Merge Rendezvous peers
        for rvPeer in rvResult.peers {
            let k = keyFor(rvPeer)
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
            let k = keyFor(kp)
            if var existing = byKey[k] {
                existing.mac_addrs = mergeStringList(existing.effectiveMacAddrs, kp.effectiveMacAddrs, caseInsensitive: true)
                byKey[k] = existing
            } else {
                var offlineCopy = kp
                offlineCopy.online = false
                offlineCopy.link_mode = "offline"
                byKey[k] = offlineCopy
                orderedKeys.append(k)
            }
        }

        let mergedList = orderedKeys.compactMap { byKey[$0] }
        peers = mergedList

        let discoveredOnline = mergedList.filter { $0.online }
        if !discoveredOnline.isEmpty {
            onMergeKnownPeers(discoveredOnline)
        }

        if let rvErr = rvResult.error, discoveredOnline.isEmpty {
            errorBanner = rvErr
        } else {
            errorBanner = nil
        }
    }

    // MARK: - Actions: Connect Desktop, Terminal/Files/Clipboard, Unlock, WOL

    private func connect(to peer: PeerDevice) async {
        connectingId = peer.id
        defer { connectingId = nil }
        do {
            let tunnel = try await RustCoreBridge.connectPeer(
                passphrase: config.passphrase,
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

    private func wakeOfflinePeer(_ peer: PeerDevice) async {
        let macs = peer.effectiveMacAddrs
        guard !macs.isEmpty else {
            errorBanner = "\(peer.hostname) 暂无可用网卡 MAC 地址"
            return
        }
        wakingId = peer.id
        defer { wakingId = nil }

        var localSent = 0
        for mac in macs {
            if (try? await RustCoreBridge.sendWol(macAddr: mac, broadcastAddr: nil)) != nil {
                localSent += 1
            }
        }

        var relayedVia: String? = nil
        if let helper = onlinePeers.first(where: { $0.id != peer.id }) {
            let reused = (utilityPeer?.id == helper.id) ? utilityTunnel : nil
            if let existing = reused {
                if (try? await RustCoreBridge.sidecarWol(
                    baseURL: existing.sidecarBaseURL,
                    trustToken: config.trustToken,
                    macAddrs: macs
                )) != nil {
                    relayedVia = helper.hostname
                }
            } else if let helperTun = try? await RustCoreBridge.connectPeer(
                passphrase: config.passphrase,
                peer: helper,
                inviteCode: config.inviteCode,
                workspaceRelayURL: config.relayURL
            ) {
                defer { RustCoreBridge.disconnectPeer(sessionId: helperTun.session_id) }
                if (try? await RustCoreBridge.sidecarWol(
                    baseURL: helperTun.sidecarBaseURL,
                    trustToken: config.trustToken,
                    macAddrs: macs
                )) != nil {
                    relayedVia = helper.hostname
                }
            }
        }

        if localSent > 0 || relayedVia != nil {
            errorBanner = nil
            if let relayHost = relayedVia {
                infoBanner = "已向 \(peer.hostname) 发送 WOL 唤醒包（本机广播 + 经 \(relayHost) 局域网代发），请约 10–30 秒后下拉刷新。"
            } else {
                infoBanner = "已向 \(peer.hostname) 本机广播 WOL 唤醒包（\(localSent) 个网卡），请约 10–30 秒后下拉刷新。"
            }
        } else {
            errorBanner = "唤醒 \(peer.hostname) 失败：局域网广播不可达且当前无在线代理主机。"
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
