import SwiftUI

struct WorkspaceOnboardingView: View {
    @Binding var config: WorkspaceConfig
    @Binding var themePreference: ThemePreference
    let onAddKnownPeer: (PeerDevice) -> Void
    let onJoinWorkspace: (String) -> Void

    @State private var revealPassphrase: Bool = false
    @State private var showScanner: Bool = false
    @State private var showQRGenerator: Bool = false
    @State private var errorMessage: String?
    @State private var derivedNamespacePreview: String = "未派生"
    @State private var isJoining: Bool = false

    var body: some View {
        NavigationStack {
            Form {
                Section {
                    HStack(spacing: 12) {
                        ZStack {
                            RoundedRectangle(cornerRadius: 12, style: .continuous)
                                .fill(Color.accentColor.opacity(0.12))
                                .frame(width: 44, height: 44)
                            Image(systemName: "lock.shield.fill")
                                .font(.title3)
                                .foregroundColor(.accentColor)
                        }
                        VStack(alignment: .leading, spacing: 3) {
                            Text("工作区与设备配对")
                                .font(.headline)
                            Text("设备名称与会话密钥均在本地派生加密，支持局域网与点对点直连。")
                                .font(.caption)
                                .foregroundColor(.secondary)
                        }
                    }
                    .padding(.vertical, 4)
                }

                Section("工作区密钥") {
                    HStack {
                        if revealPassphrase {
                            TextField("输入或生成工作区密钥", text: $config.passphrase)
                                .textInputAutocapitalization(.never)
                                .autocorrectionDisabled()
                                .font(.system(.body, design: .monospaced))
                        } else {
                            SecureField("输入或生成工作区密钥", text: $config.passphrase)
                                .textInputAutocapitalization(.never)
                                .autocorrectionDisabled()
                        }
                        Button {
                            revealPassphrase.toggle()
                        } label: {
                            Image(systemName: revealPassphrase ? "eye.slash" : "eye")
                                .foregroundColor(.secondary)
                        }
                        .buttonStyle(.plain)
                    }

                    HStack {
                        Button {
                            config.passphrase = RustCoreBridge.generatePassphrase()
                            errorMessage = nil
                        } label: {
                            Label("随机生成密钥", systemImage: "wand.and.stars")
                        }
                        Spacer()
                        Text("工作区标识 \(derivedNamespacePreview)")
                            .font(.system(.caption, design: .monospaced))
                            .foregroundColor(.secondary)
                    }

                    TextField("中继访问令牌（可选，留空使用直连）", text: $config.inviteCode)
                        .textInputAutocapitalization(.never)
                        .autocorrectionDisabled()
                }

                Section("网络与自建中继（可选）") {
                    TextField("Rendezvous 地址（可选）", text: $config.rendezvousURL)
                        .keyboardType(.URL)
                        .textInputAutocapitalization(.never)
                        .autocorrectionDisabled()
                        .font(.system(.subheadline, design: .monospaced))

                    TextField("Relay 中继地址（可选）", text: $config.relayURL)
                        .keyboardType(.URL)
                        .textInputAutocapitalization(.never)
                        .autocorrectionDisabled()
                        .font(.system(.subheadline, design: .monospaced))

                    SecureField("Sidecar 访问令牌（可选）", text: $config.trustToken)
                        .textInputAutocapitalization(.never)
                        .autocorrectionDisabled()
                }

                if let errorMessage {
                    Section {
                        Text(errorMessage)
                            .font(.footnote)
                            .foregroundColor(.red)
                    }
                }

                Section {
                    Button {
                        joinNow()
                    } label: {
                        HStack {
                            Spacer()
                            Label("进入加密工作区", systemImage: "arrow.right.circle.fill")
                                .font(.headline)
                            Spacer()
                        }
                    }
                    .disabled(config.passphrase.isEmpty || isJoining)

                    Button {
                        showScanner = true
                    } label: {
                        Label("扫描桌面二维码加入", systemImage: "qrcode.viewfinder")
                    }

                    Button {
                        showQRGenerator = true
                    } label: {
                        Label("生成我的端到端二维码", systemImage: "qrcode")
                    }
                    .disabled(config.passphrase.isEmpty || isJoining)
                }
            }
            .navigationTitle("FastDesk Mobile")
            .toolbar {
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
                }
            }
            .sheet(isPresented: $showScanner) {
                QRScannerSheet { uri in
                    importScannedURI(uri)
                }
            }
            .sheet(isPresented: $showQRGenerator) {
                QRGeneratorSheet(config: config)
            }
            .task(id: config.passphrase) {
                let pass = config.passphrase.trimmingCharacters(in: .whitespacesAndNewlines)
                guard !pass.isEmpty else {
                    derivedNamespacePreview = "未派生"
                    return
                }
                try? await Task.sleep(nanoseconds: 160_000_000)
                guard !Task.isCancelled else { return }
                if let ns = try? await RustCoreBridge.deriveNamespaceIdAsync(passphrase: pass),
                   ns.count >= 16
                {
                    derivedNamespacePreview = "\(ns.prefix(8))…\(ns.suffix(6))"
                } else {
                    derivedNamespacePreview = "未派生"
                }
            }
        }
    }

    private func importScannedURI(_ uri: String) {
        let trimmed = uri.trimmingCharacters(in: .whitespacesAndNewlines)
        do {
            if trimmed.hasPrefix("fastdesk://relay") {
                let relay = try RustCoreBridge.parseRelayURI(trimmed)
                if !relay.relay_url.isEmpty { config.relayURL = relay.relay_url }
                if !relay.rendezvous_url.isEmpty { config.rendezvousURL = relay.rendezvous_url }
                if !relay.access_token.isEmpty { config.inviteCode = relay.access_token }
                errorMessage = nil
                return
            }
            let parsed = try RustCoreBridge.parseQrURI(trimmed)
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
            if let directPeer = PeerDevice.fromQrPayload(parsed) {
                onAddKnownPeer(directPeer)
            }
            errorMessage = nil
        } catch {
            errorMessage = error.localizedDescription
        }
    }

    private func joinNow() {
        guard !isJoining else { return }
        isJoining = true
        let pass = config.passphrase
        Task { @MainActor in
            defer { isJoining = false }
            do {
                let ns = try await RustCoreBridge.deriveNamespaceIdAsync(passphrase: pass)
                errorMessage = nil
                onJoinWorkspace(ns)
            } catch {
                errorMessage = error.localizedDescription
            }
        }
    }
}
