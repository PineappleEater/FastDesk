import SwiftUI

struct WorkspaceOnboardingView: View {
    @EnvironmentObject private var devices: MyDevices
    @Binding var config: WorkspaceConfig
    @Binding var themePreference: ThemePreference
    let onCancel: (() -> Void)?
    let onAddKnownPeer: (PeerDevice) -> Void
    let onJoinWorkspace: (String) -> Void

    @State private var pendingPeer: (passphrase: String, peer: PeerDevice)?
    @State private var revealPassphrase: Bool = false
    private enum PairMethod: Int, Identifiable {
        case scan, paste
        var id: Int { rawValue }
    }
    @State private var pairMethod: PairMethod?
    @State private var showQRGenerator: Bool = false
    @State private var errorMessage: String?
    @State private var importMessage: String?
    @State private var derivedNamespacePreview = ""
    @State private var showKey = false
    @State private var showNetwork = false
    @State private var isJoining: Bool = false

    var body: some View {
        NavigationStack {
            ScrollView {
                VStack(spacing: 14) {
                    VStack(spacing: 14) {
                        HomeMark(size: 76)
                        Text(mobileActionLabel("添加设备", "Add device")).font(.title2.bold())
                        Text(mobileActionLabel("在电脑的 FastDesk 中打开「添加设备」",
                                              "On your computer, open Add Device in FastDesk."))
                            .font(.subheadline).foregroundStyle(.secondary).multilineTextAlignment(.center)
                        Button { pairMethod = .scan } label: {
                            Label(mobileActionLabel("扫码配对", "Scan QR code"), systemImage: "qrcode.viewfinder")
                                .font(.headline).frame(maxWidth: .infinity, minHeight: 44)
                        }
                        .mobileButton(prominent: true).disabled(isJoining)
                        Button { pairMethod = .paste } label: {
                            Label(mobileActionLabel("粘贴连接码", "Paste connection code"), systemImage: "doc.on.clipboard")
                                .frame(maxWidth: .infinity, minHeight: 44)
                        }.disabled(isJoining)
                    }
                    .padding(.horizontal, 20).padding(.vertical, 28)
                    Divider()
                    VStack(spacing: 12) {
                        if let importMessage {
                            Text(importMessage).font(.footnote).foregroundStyle(.secondary)
                            if !config.passphrase.isEmpty { joinButton }
                        }
                        DisclosureGroup(isExpanded: $showKey) {
                            VStack(alignment: .leading, spacing: 12) {
                                HStack {
                                    if revealPassphrase {
                                        TextField(mobileActionLabel("输入工作区密钥", "Enter workspace key"), text: $config.passphrase)
                                            .textInputAutocapitalization(.never)
                                            .autocorrectionDisabled()
                                            .font(.system(.body, design: .monospaced))
                                    } else {
                                        SecureField(mobileActionLabel("输入工作区密钥", "Enter workspace key"), text: $config.passphrase)
                                            .textInputAutocapitalization(.never)
                                            .autocorrectionDisabled()
                                    }
                                    Button {
                                        revealPassphrase.toggle()
                                    } label: {
                                        Image(systemName: revealPassphrase ? "eye.slash" : "eye")
                                            .foregroundColor(.secondary)
                                            .frame(width: 44, height: 44)
                                            .contentShape(Rectangle())
                                    }
                                    .buttonStyle(.plain)
                                    .accessibilityLabel(Text(revealPassphrase
                                        ? mobileActionLabel("隐藏密钥", "Hide key")
                                        : mobileActionLabel("显示密钥", "Show key")))
                                }

                                if !derivedNamespacePreview.isEmpty {
                                    Text(mobileActionLabel("工作区", "Workspace") + " · \(derivedNamespacePreview)")
                                        .font(.caption.monospacedDigit())
                                        .foregroundStyle(.secondary)
                                }
                                Button {
                                    config.passphrase = RustCoreBridge.generatePassphrase()
                                    errorMessage = nil
                                    importMessage = nil
                                } label: {
                                    Label(mobileActionLabel("生成新密钥", "Create new key"), systemImage: "key")
                                }
                                if !config.passphrase.isEmpty {
                                    Button { showQRGenerator = true } label: {
                                        Label(mobileActionLabel("显示配对二维码", "Show pairing QR code"), systemImage: "qrcode")
                                    }
                                }
                                if importMessage == nil || config.passphrase.isEmpty { joinButton }
                            }.textFieldStyle(.roundedBorder)
                        } label: {
                            Label(mobileActionLabel("使用工作区密钥", "Use a workspace key"), systemImage: "key")
                                .frame(minHeight: 44)
                        }
                        Divider()
                        DisclosureGroup(mobileActionLabel("高级网络设置", "Advanced network settings"), isExpanded: $showNetwork) {
                            TextField(mobileActionLabel("设备发现服务地址", "Discovery service URL"), text: $config.rendezvousURL)
                                .keyboardType(.URL)
                                .textInputAutocapitalization(.never)
                                .autocorrectionDisabled()
                                .font(.system(.subheadline, design: .monospaced))

                            TextField(mobileActionLabel("中继地址", "Relay address"), text: $config.relayURL)
                                .keyboardType(.URL)
                                .textInputAutocapitalization(.never)
                                .autocorrectionDisabled()
                                .font(.system(.subheadline, design: .monospaced))

                            SecureField(mobileActionLabel("Sidecar 访问令牌", "Sidecar access token"), text: $config.trustToken)
                                .textInputAutocapitalization(.never)
                                .autocorrectionDisabled()
                            SecureField(mobileActionLabel("中继访问令牌", "Relay token"), text: $config.inviteCode)
                                .textInputAutocapitalization(.never)
                                .autocorrectionDisabled()
                        }
                        if let errorMessage { Text(errorMessage).font(.footnote).foregroundStyle(.red) }
                    }
                    .textFieldStyle(.roundedBorder).padding(.horizontal, 6)
                }.padding(16).frame(maxWidth: 620).frame(maxWidth: .infinity)
            }
            .navigationTitle(onCancel == nil ? "FastDesk" : mobileActionLabel("工作区设置", "Workspace settings"))
            .navigationBarTitleDisplayMode(.inline)
            .onAppear { if !config.passphrase.isEmpty { showKey = true } }
            .onChange(of: config.passphrase) { value in if !value.isEmpty { showKey = true } }
            .toolbar {
                if let onCancel {
                    ToolbarItem(placement: .cancellationAction) {
                        Button(mobileActionLabel("取消", "Cancel"), action: onCancel).disabled(isJoining)
                    }
                }
                ToolbarItem(placement: .topBarTrailing) {
                    Button { devices.presented = true } label: { Image(systemName: "desktopcomputer.and.macbook") }
                        .accessibilityLabel(mobileActionLabel("设备同步与临时控制", "Device sync and guest access"))
                }
                ToolbarItem(placement: .topBarTrailing) { UpdateAction() }
                ToolbarItem(placement: .topBarTrailing) {
                    Menu {
                        ForEach(ThemePreference.allCases, id: \.self) { pref in
                            Button {
                                themePreference = pref
                            } label: {
                                Label(pref.label, systemImage: pref.iconName)
                            }
                        }
                    } label: {
                        Image(systemName: themePreference.iconName)
                    }
                    .accessibilityLabel(Text(mobileActionLabel("外观", "Appearance")))
                }
            }
            .sheet(item: $pairMethod) { method in
                QRScannerSheet(manualEntry: method == .paste) { uri in
                    importScannedURI(uri)
                }
            }
            .sheet(isPresented: $showQRGenerator) {
                QRGeneratorSheet(config: config)
            }
            .task(id: config.passphrase) {
                let pass = config.passphrase.trimmingCharacters(in: .whitespacesAndNewlines)
                guard !pass.isEmpty else {
                    derivedNamespacePreview = ""
                    return
                }
                try? await Task.sleep(nanoseconds: 160_000_000)
                guard !Task.isCancelled else { return }
                if let ns = try? await RustCoreBridge.deriveNamespaceIdAsync(passphrase: pass),
                   ns.count >= 16
                {
                    derivedNamespacePreview = "\(ns.prefix(8))…\(ns.suffix(6))"
                } else {
                    derivedNamespacePreview = ""
                }
            }
        }
    }

    private func importScannedURI(_ uri: String) -> String? {
        let trimmed = uri.trimmingCharacters(in: .whitespacesAndNewlines)
        if devices.accept(trimmed, config: config) { return nil }
        guard let uriKind = FastDeskURIKind.classify(trimmed) else {
            return mobileActionLabel("扫描电脑上 FastDesk 显示的二维码，或粘贴完整的连接码。", "Scan the code FastDesk shows on your computer, or paste the whole link.")
        }
        do {
            switch uriKind {
            case .relay:
                let relay = try RustCoreBridge.parseRelayURI(trimmed)
                if !relay.relay_url.isEmpty { config.relayURL = relay.relay_url }
                if !relay.rendezvous_url.isEmpty { config.rendezvousURL = relay.rendezvous_url }
                if !relay.access_token.isEmpty { config.inviteCode = relay.access_token }
                errorMessage = nil
                showNetwork = true
                importMessage = mobileActionLabel("已导入中继设置。配对还需要工作区密钥，或电脑上的二维码。", "Relay settings imported. To pair, you also need the workspace key or the code on your computer.")
                return nil
            case .join:
                let parsed = try RustCoreBridge.parseQrURI(trimmed)
                guard !parsed.passphrase.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else {
                    return mobileActionLabel("连接码缺少工作区密钥，请在电脑上重新生成。", "The link has no workspace key. Create a new one on your computer.")
                }
                config.passphrase = parsed.passphrase
                if !parsed.rendezvous_url.isEmpty {
                    config.rendezvousURL = parsed.rendezvous_url
                }
                if !parsed.relay_url.isEmpty {
                    config.relayURL = parsed.relay_url
                }
                if !parsed.invite_code.isEmpty {
                    config.inviteCode = parsed.invite_code
                }
                pendingPeer = PeerDevice.fromQrPayload(parsed).map { (parsed.passphrase, $0) }
                errorMessage = nil
                showKey = true
                importMessage = mobileActionLabel("连接码已就绪", "Connection code imported")
                return nil
            }
        } catch {
            return uriKind == .relay
                ? mobileActionLabel("无法导入中继设置，请在电脑上重新生成链接。", "Could not import the relay settings. Create a new link on your computer.")
                : mobileActionLabel("无法读取配对数据。请重新扫描电脑上的二维码，或粘贴完整链接。", "Could not read the pairing data. Scan the code again or paste the whole link.")
        }
    }

    private var joinButton: some View {
        Button { joinNow() } label: {
            Group {
                if isJoining { ProgressView() }
                else { Text(mobileActionLabel("进入工作区", "Join workspace")) }
            }.frame(maxWidth: .infinity, minHeight: 44)
        }.mobileButton(prominent: true).disabled(config.passphrase.isEmpty || isJoining)
    }

    private func joinNow() {
        guard !isJoining else { return }
        isJoining = true
        let pass = config.passphrase
        Task { @MainActor in
            defer { isJoining = false }
            do {
                let ns = try await RustCoreBridge.deriveNamespaceIdAsync(passphrase: pass)
                guard !Task.isCancelled, pass == config.passphrase else { return }
                if let pendingPeer, pendingPeer.passphrase == pass { onAddKnownPeer(pendingPeer.peer) }
                errorMessage = nil
                onJoinWorkspace(ns)
            } catch {
                errorMessage = error.localizedDescription
            }
        }
    }
}
