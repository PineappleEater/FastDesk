import SwiftUI

struct WorkspaceOnboardingView: View {
    @Binding var config: WorkspaceConfig
    @Binding var themePreference: ThemePreference
    let onJoinWorkspace: (String) -> Void

    @State private var revealPassphrase: Bool = false
    @State private var showScanner: Bool = false
    @State private var showQRGenerator: Bool = false
    @State private var errorMessage: String?

    private var derivedNamespacePreview: String {
        guard !config.passphrase.isEmpty,
              let ns = try? RustCoreBridge.deriveNamespaceId(passphrase: config.passphrase)
        else {
            return "未派生"
        }
        return "\(ns.prefix(8))…\(ns.suffix(6))"
    }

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
                            Text("零知识加密工作区")
                                .font(.headline)
                            Text("PBKDF2 100k + BLAKE3 + ChaCha20Poly1305，服务端只见盲化房间号。")
                                .font(.caption)
                                .foregroundColor(.secondary)
                        }
                    }
                    .padding(.vertical, 4)
                }

                Section("工作区密语与校验") {
                    HStack {
                        if revealPassphrase {
                            TextField("输入或生成工作区密语", text: $config.passphrase)
                                .textInputAutocapitalization(.never)
                                .autocorrectionDisabled()
                                .font(.system(.body, design: .monospaced))
                        } else {
                            SecureField("输入或生成工作区密语", text: $config.passphrase)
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
                            Label("随机生成密语", systemImage: "wand.and.stars")
                        }
                        Spacer()
                        Text("房间指纹 \(derivedNamespacePreview)")
                            .font(.system(.caption, design: .monospaced))
                            .foregroundColor(.secondary)
                    }

                    TextField("邀请码 (X-Invite-Code，可选)", text: $config.inviteCode)
                        .textInputAutocapitalization(.never)
                        .autocorrectionDisabled()
                }

                Section("发现与中继节点") {
                    TextField("Rendezvous 服务地址", text: $config.rendezvousURL)
                        .keyboardType(.URL)
                        .textInputAutocapitalization(.never)
                        .autocorrectionDisabled()
                        .font(.system(.subheadline, design: .monospaced))

                    TextField("iroh Relay 地址 (可选)", text: $config.relayURL)
                        .keyboardType(.URL)
                        .textInputAutocapitalization(.never)
                        .autocorrectionDisabled()
                        .font(.system(.subheadline, design: .monospaced))

                    SecureField("Sidecar Trust Token (办公侧通道鉴权)", text: $config.trustToken)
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
                    .disabled(config.passphrase.isEmpty || config.rendezvousURL.trimmingCharacters(in: .whitespaces).isEmpty)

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
                    .disabled(config.passphrase.isEmpty)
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
        }
    }

    private func importScannedURI(_ uri: String) {
        do {
            let parsed = try RustCoreBridge.parseQrURI(uri)
            config.passphrase = parsed.passphrase
            if !parsed.rendezvous_url.isEmpty {
                config.rendezvousURL = parsed.rendezvous_url
            }
            if !parsed.relay_url.isEmpty {
                config.relayURL = parsed.relay_url
            }
            config.inviteCode = parsed.invite_code
            errorMessage = nil
        } catch {
            errorMessage = error.localizedDescription
        }
    }

    private func joinNow() {
        do {
            let ns = try RustCoreBridge.deriveNamespaceId(passphrase: config.passphrase)
            errorMessage = nil
            onJoinWorkspace(ns)
        } catch {
            errorMessage = error.localizedDescription
        }
    }
}
