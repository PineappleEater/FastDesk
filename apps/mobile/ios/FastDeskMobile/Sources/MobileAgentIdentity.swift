import Security
import SwiftUI
import UIKit

enum MobileAgentIdentityStore {
    private static var item: [String: Any] {
        [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: "com.fastdesk.mobile.agent-identity",
            kSecAttrAccount as String: "endpoint",
            kSecAttrSynchronizable as String: false,
        ]
    }

    private enum StorageError: Error {
        case inaccessible
        case malformed
    }

    static func loadSecret() throws -> String? {
        var query = item
        query[kSecReturnData as String] = true
        query[kSecMatchLimit as String] = kSecMatchLimitOne
        var result: CFTypeRef?
        let status = SecItemCopyMatching(query as CFDictionary, &result)
        if status == errSecItemNotFound { return nil }
        guard status == errSecSuccess else { throw StorageError.inaccessible }
        guard let data = result as? Data, let secret = String(data: data, encoding: .utf8), isIdentityHex(secret) else {
            throw StorageError.malformed
        }
        return secret
    }

    static func publicID() throws -> String? {
        guard let secret = try loadSecret() else { return nil }
        return try RustCoreBridge.agentIdentity(secret: secret).publicID
    }

    static func generate() throws -> String {
        if let existingID = try publicID() { return existingID }
        let identity = try RustCoreBridge.agentIdentity(secret: "")
        var query = item
        query[kSecValueData as String] = Data(identity.secret.utf8)
        query[kSecAttrAccessible as String] = kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly
        let status = SecItemAdd(query as CFDictionary, nil)
        if status == errSecDuplicateItem, let existingID = try publicID() { return existingID }
        guard status == errSecSuccess else { throw StorageError.inaccessible }
        return identity.publicID
    }

    static func isIdentityHex(_ value: String) -> Bool {
        value.utf8.count == 64 && value.utf8.allSatisfy {
            (48...57).contains($0) || (65...70).contains($0) || (97...102).contains($0)
        }
    }
}

struct MobileAgentIdentitySheet: View {
    @Environment(\.dismiss) private var dismiss
    @State private var publicID: String?
    @State private var status: String?
    @State private var canGenerate = false
    let reconnect: () -> Void

    var body: some View {
        NavigationStack {
            List {
                Section {
                    if let publicID {
                        Text(publicID)
                            .font(.system(.footnote, design: .monospaced))
                            .textSelection(.enabled)
                            .accessibilityLabel(mobileActionLabel("公开授权 ID", "Public authorization ID"))
                            .accessibilityValue(publicID)
                        Button {
                            UIPasteboard.general.string = publicID
                            status = mobileActionLabel("已复制公开授权 ID", "Public authorization ID copied")
                        } label: {
                            Label(mobileActionLabel("复制公开授权 ID", "Copy public authorization ID"), systemImage: "doc.on.doc")
                        }
                    } else {
                        Button(action: generate) {
                            Label(mobileActionLabel("生成助手身份", "Create assistant identity"), systemImage: "person.badge.key")
                        }
                        .disabled(!canGenerate)
                    }
                    if let status {
                        Text(status).font(.footnote).foregroundStyle(.secondary)
                    }
                } header: {
                    Text(mobileActionLabel("公开授权 ID", "Public authorization ID"))
                } footer: {
                    Text(mobileActionLabel(
                        "身份密钥保存在本机钥匙串。请在电脑上授权这个公开 ID，重启电脑上的 FastDesk 后重新连接。",
                        "The identity key stays in this device’s Keychain. Authorize this public ID on your computer, restart FastDesk on your computer, then reconnect."
                    ))
                }
                if publicID != nil {
                    Button(mobileActionLabel("重新连接", "Reconnect")) {
                        dismiss()
                        reconnect()
                    }
                }
            }
            .navigationTitle(mobileActionLabel("助手身份", "Assistant identity"))
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .confirmationAction) {
                    Button(mobileActionLabel("完成", "Done")) { dismiss() }
                }
            }
            .onAppear(perform: load)
        }
    }

    private func load() {
        do {
            publicID = try MobileAgentIdentityStore.publicID()
            canGenerate = publicID == nil
        } catch {
            status = mobileActionLabel("无法读取本机的助手身份", "Couldn’t read the assistant identity from this device")
        }
    }

    private func generate() {
        do {
            publicID = try MobileAgentIdentityStore.generate()
            canGenerate = false
            status = nil
        } catch {
            status = mobileActionLabel("无法保存助手身份", "Couldn’t save the assistant identity")
        }
    }
}
