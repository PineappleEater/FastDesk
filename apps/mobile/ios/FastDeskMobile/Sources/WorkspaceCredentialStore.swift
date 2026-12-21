import Foundation
import Security

struct WorkspaceSecrets: Codable, Equatable {
    var passphrase: String
    var invite: String
    var trustToken: String
}

enum WorkspaceCredentialStore {
    private static let service = "com.fastdesk.mobile.workspace"

    private static func query(_ account: String) -> [String: Any] {
        [kSecClass as String: kSecClassGenericPassword,
         kSecAttrService as String: service,
         kSecAttrAccount as String: account]
    }

    static func load(_ account: String) throws -> String? {
        var request = query(account)
        request[kSecReturnData as String] = true
        request[kSecMatchLimit as String] = kSecMatchLimitOne
        var item: CFTypeRef?
        let status = SecItemCopyMatching(request as CFDictionary, &item)
        if status == errSecItemNotFound { return nil }
        guard status == errSecSuccess, let data = item as? Data,
              let value = String(data: data, encoding: .utf8) else {
            throw RustBridgeError.message(mobileActionLabel("暂时无法读取系统钥匙串，请解锁手机后重试。", "Keychain is unavailable. Unlock the device and retry."))
        }
        return value
    }

    static func save(_ value: String, account: String) throws {
        let data = Data(value.utf8)
        let update = [kSecValueData as String: data]
        let status = SecItemUpdate(query(account) as CFDictionary, update as CFDictionary)
        if status == errSecItemNotFound {
            var item = query(account)
            item[kSecValueData as String] = data
            item[kSecAttrAccessible as String] = kSecAttrAccessibleWhenUnlockedThisDeviceOnly
            guard SecItemAdd(item as CFDictionary, nil) == errSecSuccess else {
                throw RustBridgeError.message(mobileActionLabel("无法保存设备凭据，原有配置已保留。", "Could not save device credentials. Existing configuration was retained."))
            }
        } else if status != errSecSuccess {
            throw RustBridgeError.message(mobileActionLabel("无法更新设备凭据，原有配置已保留。", "Could not update device credentials. Existing configuration was retained."))
        }
        guard try load(account) == value else {
            throw RustBridgeError.message(mobileActionLabel("设备凭据未能验证，请重试。", "Device credentials could not be verified. Retry."))
        }
    }

    static func identity() throws -> String {
        let identity: String
        if let existing = try load("device.identity") {
            identity = existing
        } else {
            identity = RustCoreBridge.newDeviceIdentity()
            try save(identity, account: "device.identity")
        }
        guard RustCoreBridge.configureDeviceIdentity(identity) else {
            throw RustBridgeError.message(mobileActionLabel("设备身份无法读取。", "Device identity is unavailable."))
        }
        return identity
    }

    static func secrets() throws -> WorkspaceSecrets? {
        guard let raw = try load("workspace.secrets") else { return nil }
        return try JSONDecoder().decode(WorkspaceSecrets.self, from: Data(raw.utf8))
    }

    static func saveSecrets(_ value: WorkspaceSecrets) throws {
        let data = try JSONEncoder().encode(value)
        guard let raw = String(data: data, encoding: .utf8) else {
            throw RustBridgeError.message("Could not encode workspace credentials")
        }
        try save(raw, account: "workspace.secrets")
    }
}
