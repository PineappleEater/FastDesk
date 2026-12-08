import SwiftUI

struct DeviceListView: View {
    let config: WorkspaceConfig
    let knownPeers: [PeerDevice]
    let namespaceId: String
    @Binding var themePreference: ThemePreference
    let onEditWorkspace: () -> Void
    let onConnectPeer: (PeerDevice, TunnelConnectionInfo) -> Void

    @State private var peers: [PeerDevice] = []
    @State private var previews: [String: UIImage] = [:]
    @State private var previewingIds: Set<String> = []
    @State private var isRefreshing: Bool = false
    @State private var connectingId: String?
    @State private var errorBanner: String?
    @State private var showQRShare: Bool = false

    @State private var utilityTunnel: TunnelConnectionInfo?
    @State private var utilityPeer: PeerDevice?
    @State private var showFilesSheet: Bool = false
    @State private var showClipboardSheet: Bool = false

    private let deviceId = UIDevice.current.identifierForVendor?.uuidString ?? "ios-mobile"

    var body: some View {
        NavigationStack {
            ScrollView {
                VStack(spacing: 14) {
                    workspaceStatusHeader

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

                    if peers.isEmpty && !isRefreshing {
                        emptyStateCard
                    } else {
                        LazyVStack(spacing: 12) {
                            ForEach(peers) { peer in
                                deviceCard(for: peer)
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
            .task(id: "\(namespaceId)|\(config.rendezvousURL)|\(knownPeers.map(\.endpoint_id).joined(separator: ","))") {
                await refreshPeers()
            }
            .sheet(isPresented: $showQRShare) {
                QRGeneratorSheet(config: config)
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
            .onDisappear {
                if let tun = utilityTunnel {
                    RustCoreBridge.disconnectPeer(sessionId: tun.session_id)
                    utilityTunnel = nil
                    utilityPeer = nil
                }
            }
        }
    }

    private var workspaceStatusHeader: some View {
        HStack(spacing: 12) {
            Circle()
                .fill(Color.green)
                .frame(width: 8, height: 8)
            VStack(alignment: .leading, spacing: 2) {
                Text("端到端空间 \(namespaceId.prefix(8))…\(namespaceId.suffix(6))")
                    .font(.system(.subheadline, design: .monospaced).weight(.semibold))
                Text(config.relayURL.isEmpty ? "iroh 默认中继" : config.relayURL)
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
            Text("请确保桌面端已输入相同密语或扫入同一工作区二维码，下拉可立即刷新。")
                .font(.caption)
                .foregroundColor(.secondary)
                .multilineTextAlignment(.center)
                .padding(.horizontal, 20)
            Button("重新扫描房间") {
                Task { await refreshPeers() }
            }
            .buttonStyle(.borderedProminent)
            .controlSize(.small)
        }
        .frame(maxWidth: .infinity)
        .padding(.vertical, 36)
        .background(Color(.secondarySystemGroupedBackground), in: RoundedRectangle(cornerRadius: 16, style: .continuous))
    }

    private func deviceCard(for peer: PeerDevice) -> some View {
        VStack(alignment: .leading, spacing: 12) {
            // Live desktop preview thumbnail area
            ZStack(alignment: .topLeading) {
                if let img = previews[peer.device_id] {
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
                            Text(peer.online ? "轻触连接进入 \(peer.codec_summary)" : "主机当前离线")
                                .font(.caption2)
                                .foregroundColor(.white.opacity(0.55))
                        }
                    }
                }

                HStack {
                    HStack(spacing: 5) {
                        Circle()
                            .fill(peer.online ? Color.green : Color.gray)
                            .frame(width: 7, height: 7)
                        Text(peer.online ? "在线" : "离线")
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
                        Text(peer.codec_summary.isEmpty ? "H.264 / HEVC" : peer.codec_summary)
                            .font(.caption)
                            .foregroundColor(.secondary)
                    }
                    if peer.media_ready == false {
                        Text("远端未启用媒体服务（仅支持文件与剪贴板）")
                            .font(.caption2)
                            .foregroundColor(.orange)
                    }
                }
                Spacer()
                Button {
                    Task { await connect(to: peer) }
                } label: {
                    if connectingId == peer.device_id {
                        ProgressView()
                            .controlSize(.small)
                            .frame(width: 68)
                    } else {
                        Text("连接桌面")
                            .font(.subheadline.weight(.semibold))
                    }
                }
                .buttonStyle(.borderedProminent)
                .controlSize(.regular)
                .disabled(!peer.online || connectingId != nil)
            }

            HStack(spacing: 10) {
                Button {
                    Task { await openUtility(peer: peer, target: .files) }
                } label: {
                    Label("文件传输", systemImage: "folder")
                        .font(.caption.weight(.medium))
                        .frame(maxWidth: .infinity)
                }
                .buttonStyle(.bordered)
                .controlSize(.small)
                .disabled(!peer.online || connectingId != nil)

                Button {
                    Task { await openUtility(peer: peer, target: .clipboard) }
                } label: {
                    Label("剪贴板", systemImage: "doc.on.clipboard")
                        .font(.caption.weight(.medium))
                        .frame(maxWidth: .infinity)
                }
                .buttonStyle(.bordered)
                .controlSize(.small)
                .disabled(!peer.online || connectingId != nil)

                Button {
                    Task { await refreshPreview(for: peer) }
                } label: {
                    if previewingIds.contains(peer.device_id) {
                        ProgressView().controlSize(.mini)
                    } else {
                        Image(systemName: "photo.on.rectangle")
                            .font(.caption.weight(.medium))
                    }
                }
                .buttonStyle(.bordered)
                .controlSize(.small)
                .disabled(!peer.online || connectingId != nil || previewingIds.contains(peer.device_id))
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

    private enum UtilityTarget { case files, clipboard }

    private func cycleTheme() {
        let all = ThemePreference.allCases
        if let idx = all.firstIndex(of: themePreference) {
            themePreference = all[(idx + 1) % all.count]
        }
    }

    private func refreshPeers() async {
        isRefreshing = true
        defer { isRefreshing = false }
        let rv = config.rendezvousURL.trimmingCharacters(in: .whitespacesAndNewlines)
        if rv.isEmpty {
            peers = knownPeers
            errorBanner = nil
            return
        }
        do {
            let list = try await RustCoreBridge.fetchPeers(config: config, selfDeviceId: deviceId)
            var merged = list
            let existingEps = Set(list.map { $0.endpoint_id })
            for kp in knownPeers where !existingEps.contains(kp.endpoint_id) {
                merged.append(kp)
            }
            peers = merged
            errorBanner = nil
        } catch {
            if !knownPeers.isEmpty {
                peers = knownPeers
            }
            errorBanner = error.localizedDescription
        }
    }

    private func connect(to peer: PeerDevice) async {
        connectingId = peer.device_id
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
                let engineHint = peer.os.lowercased().contains("mac")
                    ? "Sunshine (:47989)"
                    : "Apollo / Sunshine"
                errorBanner = "\(peer.hostname) 尚未启动桌面画面服务（需安装并运行 \(engineHint)），当前仅可使用文件传输与剪贴板。"
                return
            }
            onConnectPeer(peer, tunnel)
        } catch {
            errorBanner = "连接 \(peer.hostname) 失败: \(error.localizedDescription)"
        }
    }

    private func cleanupUtilityTunnelIfIdle() {
        if !showFilesSheet && !showClipboardSheet, let tun = utilityTunnel {
            RustCoreBridge.disconnectPeer(sessionId: tun.session_id)
            utilityTunnel = nil
            utilityPeer = nil
        }
    }

    private func openUtility(peer: PeerDevice, target: UtilityTarget) async {
        connectingId = peer.device_id
        defer { connectingId = nil }
        do {
            let tun: TunnelConnectionInfo
            if let existing = utilityTunnel, utilityPeer?.device_id == peer.device_id {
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
            case .files: showFilesSheet = true
            case .clipboard: showClipboardSheet = true
            }
        } catch {
            errorBanner = "侧通道连接失败: \(error.localizedDescription)"
        }
    }

    private func refreshPreview(for peer: PeerDevice) async {
        guard !previewingIds.contains(peer.device_id) else { return }
        previewingIds.insert(peer.device_id)
        defer { previewingIds.remove(peer.device_id) }
        do {
            let reused = (utilityPeer?.device_id == peer.device_id) ? utilityTunnel : nil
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
                previews[peer.device_id] = img
            }
        } catch {
            errorBanner = "刷新桌面预览失败: \(error.localizedDescription)"
        }
    }
}
