import SwiftUI
import CoreImage.CIFilterBuiltins

struct SyncedDevice: Decodable, Identifiable {
    struct Profile: Decodable {
        var name, platform, note, group: String
        var favorite: Bool
    }
    let identity, endpoint, request_id: String
    let is_self: Bool
    let profile: Profile
    var id: String { identity }
    var label: String { profile.note.isEmpty ? profile.name : profile.note }
}

struct PersonalDirectory: Decodable {
    let group_id: String
    let members, requests: [SyncedDevice]
    let offline, admitted: Bool
}

@MainActor
final class MyDevices: ObservableObject {
    @Published var data: PersonalDirectory?
    @Published var presented = false
    @Published var busy = false
    @Published var code = ""
    @Published var error = ""
    @Published var link = ""
    @Published var recovery = ""
    var install: ((WorkspaceConfig) throws -> Void)?
    var connectGuest: ((PeerDevice,WorkspaceConfig) -> Void)?
    @Published var guest: String = ""
    private var guestPeer: (PeerDevice,WorkspaceConfig)?
    func openGuest() {
        if let pair = guestPeer { connectGuest?(pair.0,pair.1) }
        guest = ""
        guestPeer = nil
        presented = false
    }
    private var waiting: Task<Void, Never>?
    private var generation = UUID()
    private var asked: Set<String> = []
    private weak var alert: UIAlertController?
    private var alertRequest = ""

    func visible(_ peers: [PeerDevice], _ config: WorkspaceConfig) -> [PeerDevice] {
        guard !config.groupID.isEmpty else { return peers }
        guard let data, data.group_id == config.groupID, data.admitted else { return [] }
        return data.members.compactMap { member in
            guard !member.is_self, ["macos","windows","linux"].contains(member.profile.platform) else { return nil }
            var p = peers.first { $0.endpoint_id == member.endpoint } ?? PeerDevice(
                device_id: member.endpoint, hostname: member.label, os: member.profile.platform,
                endpoint_id: member.endpoint, direct_addrs: [], relay_url: "", media_port: 37989,
                sidecar_port: 27995, codec_summary: "", ssh_user: "", updated_at: 0, online: false, link_mode: "offline")
            p.hostname = member.label
            return p
        }
    }

    /// Asks about a waiting device over whatever screen is open. My devices lists
    /// the same requests, so it needs no alert while it is on screen.
    private func askAboutRequests(_ cfg: WorkspaceConfig) {
        let pending = data?.requests ?? []
        asked.formIntersection(pending.map(\.request_id))
        if let open = alert, open.presentingViewController != nil {
            if asked.contains(alertRequest) { return }
            // Answered on another device, or expired.
            open.dismiss(animated: true)
            alert = nil
            return
        }
        alert = nil
        if presented {
            asked.formUnion(pending.map(\.request_id))
            return
        }
        guard let row = pending.first(where: { !asked.contains($0.request_id) }),
              let screen = Self.topScreen() else { return }
        let next = UIAlertController(
            title: mobileActionLabel("新设备想加入“我的设备”", "A new device wants to join My devices"),
            message: row.label + "\n" + String(row.request_id.prefix(8)) + "\n\n" + mobileActionLabel(
                "请核对新设备上的代码是否相同。加入后，它可以控制你的电脑。如果不是你在添加，请拒绝。",
                "Check that the new device shows the same code. Once added, it can control your computers. Decline if you did not start this."),
            preferredStyle: .alert)
        let edit = ["target": row.identity, "request_id": row.request_id]
        next.addAction(UIAlertAction(title: mobileActionLabel("允许", "Allow"), style: .default) { [weak self] _ in
            self?.send("approve", cfg, edit: edit)
        })
        next.addAction(UIAlertAction(title: mobileActionLabel("拒绝", "Decline"), style: .destructive) { [weak self] _ in
            self?.send("reject", cfg, edit: edit)
        })
        next.addAction(UIAlertAction(title: mobileActionLabel("稍后", "Later"), style: .cancel))
        asked.insert(row.request_id)
        alertRequest = row.request_id
        alert = next
        screen.present(next, animated: true)
    }

    /// Nil while a screen is moving or another alert is open. The next refresh tries again.
    private static func topScreen() -> UIViewController? {
        let scene = UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }
            .first { $0.activationState == .foregroundActive }
        var top = scene?.windows.first(where: \.isKeyWindow)?.rootViewController
        while let next = top?.presentedViewController { top = next }
        guard let top, !(top is UIAlertController), !top.isBeingDismissed, !top.isBeingPresented else { return nil }
        return top
    }

    func stop() {
        generation = UUID()
        waiting?.cancel()
        busy = false
        code = ""
        link = ""
        recovery = ""
        guest = ""
        guestPeer = nil
    }

    func accept(_ raw: String, config: WorkspaceConfig) -> Bool {
        let text = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        if text.hasPrefix("FD-RECOVER-") { recovery = text; presented = true; return true }
        guard text.hasPrefix("fastdesk://join?data="), text.count < 16384 else { return false }
        var value = String(text.dropFirst("fastdesk://join?data=".count))
            .replacingOccurrences(of: "_", with: "/").replacingOccurrences(of: "-", with: "+")
        while value.count % 4 != 0 { value.append("=") }
        guard let bytes = Data(base64Encoded: value),
              let obj = try? JSONSerialization.jsonObject(with: bytes) as? [String: Any],
              let version = obj["v"] as? Int else { return false }
        if version == 3 {
            guard let secret = obj["guest_secret"] as? String, secret.count == 64,
                  let id = obj["endpoint"] as? String, id.count == 64,
                  let expiry = obj["expires_at"] as? Double, expiry > Date().timeIntervalSince1970,
                  expiry <= Date().timeIntervalSince1970 + 300 else { return false }
            var temp = WorkspaceConfig.default
            temp.passphrase = secret
            let host = PeerDevice(device_id: id, hostname: obj["name"] as? String ?? "FastDesk",
                os: obj["os"] as? String ?? "", endpoint_id: id, direct_addrs: obj["direct_addrs"] as? [String] ?? [],
                relay_url: obj["relay_url"] as? String ?? "", media_port: 37989, sidecar_port: 27995,
                codec_summary: "", ssh_user: "", updated_at: 0, online: true, link_mode: "guest")
            stop()
            guestPeer = (host,temp)
            guest = host.hostname.isEmpty ? "FastDesk" : host.hostname
            presented = true
            return true
        }
        guard version == 2 else { return false }
        presented = true
        send("join", config, uri: text)
        return true
    }

    func send(_ action: String, _ cfg: WorkspaceConfig, uri: String = "", edit: [String: Any] = [:]) {
        if busy && action == "refresh" { return }
        stop()
        busy = true
        let id = generation
        waiting = Task {
            defer { if generation == id { busy = false } }
            do {
                _ = try WorkspaceCredentialStore.identity()
                var requestID = ""
                var verb = action
                let defaults = UserDefaults.standard
                while !Task.isCancelled {
                    let settings = ["passphrase": cfg.passphrase, "rendezvous_url": cfg.rendezvousURL,
                                    "relay_url": cfg.relayURL, "invite_code": cfg.inviteCode, "device_group_id": cfg.groupID]
                    var req: [String:Any] = ["action":verb, "settings":settings, "uri":uri, "edit":edit,
                        "request_id":requestID, "profile":["name": UIDevice.current.name, "platform":"ios"]]
                    if !cfg.groupID.isEmpty, let cached = defaults.data(forKey: "directory." + cfg.groupID) {
                        req["replica"] = try JSONSerialization.jsonObject(with: cached)
                    }
                    let raw = String(decoding: try JSONSerialization.data(withJSONObject: req), as: UTF8.self)
                    let reply = await RustCoreBridge.deviceGroupAction(raw)
                    guard !Task.isCancelled, generation == id else { return }
                    let obj = try JSONSerialization.jsonObject(with: Data(reply.utf8)) as? [String:Any] ?? [:]
                    guard obj["ok"] as? Bool == true else {
                        throw RustBridgeError.message(obj["error"] as? String ?? "Device sync failed")
                    }
                    error = ""
                    if let rid = obj["request_id"] as? String, obj["pending"] as? Bool == true {
                        code = String(rid.prefix(8))
                        requestID = rid
                        verb = "poll"
                        try await Task.sleep(nanoseconds: 2_000_000_000)
                        continue
                    }
                    guard let view = obj["view"], let rep = obj["replica"] else { return }
                    let next = try JSONDecoder().decode(PersonalDirectory.self, from: JSONSerialization.data(withJSONObject: view))
                    if let s = obj["settings"] as? [String:String], let pass = s["passphrase"], !pass.isEmpty {
                        let new = WorkspaceConfig(passphrase: pass, rendezvousURL: s["rendezvous_url"] ?? "",
                                                  relayURL: s["relay_url"] ?? "", inviteCode: s["invite_code"] ?? "",
                                                  trustToken: "", deviceGroupID: next.group_id)
                        try install?(new)
                    }
                    defaults.set(try JSONSerialization.data(withJSONObject: rep), forKey: "directory." + next.group_id)
                    data = next
                    if !next.offline { askAboutRequests(cfg) }
                    link = obj["link"] as? String ?? ""
                    code = ""
                    if action == "join" || action == "recover" { presented = false }
                    return
                }
            } catch {
                if !Task.isCancelled {
                    self.error = error.localizedDescription
                    code = ""
                    // The answer came from the alert, so show why it failed.
                    if action == "approve" || action == "reject" { presented = true }
                }
            }
        }
    }
}

struct MyDevicesSheet: View {
    @EnvironmentObject private var devices: MyDevices
    @Environment(\.dynamicTypeSize) private var dynamicTypeSize
    let config: WorkspaceConfig
    @State private var editing: SyncedDevice?
    @State private var removing: SyncedDevice?
    @State private var note = ""
    @State private var group = ""
    @State private var scanner = false
    @State private var confirmBackup = false
    @State private var restore = ""
    private func label(_ zh: String, _ en: String) -> String { mobileActionLabel(zh, en) }

    var body: some View {
        NavigationStack {
            List {
                if !devices.guest.isEmpty {
                    Section {
                        Button(label("连接 ", "Connect to ") + devices.guest) { devices.openGuest() }
                    } header: { Text(label("临时分享","Temporary share")) } footer: { Text(label("仅本次连接，不加入我的设备。","One session only. No devices are added.")) }
                }
                if !devices.code.isEmpty {
                    Section(label("请在已有设备上确认", "Approve on another device")) {
                        Text(devices.code).font(.title.monospaced())
                        Button(label("停止等待", "Stop waiting")) { devices.stop() }
                    }
                }
                if !devices.error.isEmpty { Text(devices.error).foregroundStyle(.red) }
                if devices.data?.offline == true { Text(label("离线 · 上次同步", "Offline · saved devices")) }
                if devices.data?.admitted == false { Text(label("已移除，请重新扫码", "Removed. Scan to join again.")) }
                ForEach(devices.data?.requests ?? []) { m in
                    Section(m.label + " · " + String(m.request_id.prefix(8))) {
                        HStack {
                            Button(label("允许加入", "Allow")) { decide(m, "approve") }
                            Spacer()
                            Button(label("拒绝", "Decline"), role: .destructive) { decide(m, "reject") }
                        }.buttonStyle(.borderless)
                    }
                }
                if !devices.recovery.isEmpty {
                    Section(label("恢复将移除其他所有设备", "Restoring removes all other devices")) {
                        Button(label("确认恢复", "Restore"), role: .destructive) {
                            devices.send("recover", config, uri: devices.recovery)
                        }
                    }
                }
                if !devices.link.isEmpty {
                    Section {
                        if devices.link.hasPrefix("fastdesk://"), let image = qr(devices.link) {
                            Image(uiImage: image)
                                .interpolation(.none)
                                .resizable()
                                .scaledToFit()
                                .frame(maxWidth: 240, maxHeight: 240)
                                .padding()
                                .background(.white, in: RoundedRectangle(cornerRadius: 12, style: .continuous))
                                .frame(maxWidth: .infinity)
                        }
                        Button(label("复制", "Copy")) {
                            UIPasteboard.general.setItems([["public.utf8-plain-text": devices.link]],
                                options: [.localOnly: true, .expirationDate: Date().addingTimeInterval(300)])
                        }
                    } footer: {
                        Text(devices.link.hasPrefix("FD-") ? label("离线保管，切勿分享。", "Keep offline. Never share.") :
                             label("五分钟内扫码，在已有设备上确认。", "Scan within five minutes, then approve."))
                    }
                }
                Section {
                    Button(label("扫码加入", "Scan to join")) { scanner = true }
                    if config.groupID.isEmpty {
                        Button(label("启用同步", "Enable sync")) { devices.send("create", config) }
                    } else if devices.data?.admitted == true {
                        Button(label("邀请新设备", "Invite device")) { devices.send("invite", config) }
                    }
                } footer: {
                    if config.groupID.isEmpty && !config.passphrase.isEmpty {
                        Text(label("启用后原有设备需要重新扫码。", "Pair existing devices again after enabling sync."))
                    }
                }
                ForEach(devices.data?.members ?? []) { m in
                    let infoButton = Button {
                        note = m.profile.note; group = m.profile.group; editing = m
                    } label: {
                        VStack(alignment: .leading) {
                            Text(m.label).lineLimit(dynamicTypeSize.isAccessibilitySize ? 3 : 1)
                            Text([m.profile.platform, m.profile.group].filter { !$0.isEmpty }.joined(separator: " · "))
                                .font(.caption).foregroundStyle(.secondary).lineLimit(dynamicTypeSize.isAccessibilitySize ? 2 : 1)
                        }
                    }
                    let actions = HStack(spacing: 4) {
                        Button { decide(m,"profile",["favorite":!m.profile.favorite]) } label: {
                            Image(systemName: m.profile.favorite ? "star.fill" : "star")
                                .frame(width: 44, height: 44)
                                .contentShape(Rectangle())
                        }
                        .accessibilityLabel(m.profile.favorite ? label("取消收藏", "Unfavorite") : label("收藏", "Favorite"))
                        if !m.is_self {
                            Button(role: .destructive) { removing = m } label: {
                                Image(systemName: "trash")
                                    .frame(width: 44, height: 44)
                                    .contentShape(Rectangle())
                            }
                            .accessibilityLabel(label("移除设备", "Remove device"))
                        }
                    }
                    Group {
                        if dynamicTypeSize.isAccessibilitySize {
                            VStack(alignment: .leading, spacing: 6) {
                                infoButton.frame(maxWidth: .infinity, alignment: .leading)
                                HStack { Spacer(); actions }
                            }
                        } else {
                            HStack(spacing: 4) {
                                infoButton
                                Spacer(minLength: 4)
                                actions
                            }
                        }
                    }.buttonStyle(.borderless)
                }
                Section {
                    DisclosureGroup(label("恢复密钥", "Recovery key")) {
                        if devices.data?.admitted == true {
                            Button(label("生成新密钥", "Generate new key")) { confirmBackup = true }
                        }
                        SecureField(label("粘贴恢复密钥", "Paste recovery key"), text: $restore)
                        Button(label("恢复", "Restore")) {
                            devices.recovery = restore
                            restore = ""
                        }.disabled(!restore.hasPrefix("FD-RECOVER-"))
                    }
                }
            }
            .navigationTitle(label("我的设备", "My devices"))
            .toolbar {
                ToolbarItem(placement: .confirmationAction) {
                    Button(label("完成", "Done")) { devices.presented = false }
                }
            }
            .alert(label("备注名和分组", "Name and group"), isPresented: Binding(get:{ editing != nil },set:{ if !$0 { editing = nil } }), presenting: editing) { m in
                TextField(label("备注名","Display name"), text: $note)
                TextField(label("分组","Group"), text: $group)
                Button(label("保存","Save")) { decide(m,"profile",["note":note,"group":group]) }
                Button(label("取消","Cancel"), role:.cancel) {}
            }
            .alert(label("移除后原恢复密钥失效", "Removal invalidates your recovery key"), isPresented: Binding(get:{ removing != nil },set:{ if !$0 { removing = nil } }), presenting: removing) { m in
                Button(label("移除","Remove"),role:.destructive) { decide(m,"remove") }
                Button(label("取消","Cancel"),role:.cancel) {}
            }
            .alert(label("替换原恢复密钥？", "Replace your recovery key?"), isPresented:$confirmBackup) {
                Button(label("生成","Generate")) { devices.send("backup",config) }
                Button(label("取消","Cancel"),role:.cancel) {}
            }
            .sheet(isPresented:$scanner) {
                QRScannerSheet { devices.accept($0, config:config) ? nil : label("请使用新版邀请", "Use a current invitation") }
            }
        }
    }

    private func decide(_ row:SyncedDevice, _ action:String, _ updates:[String:Any] = [:]) {
        var edit = updates
        edit["target"] = row.identity
        edit["request_id"] = row.request_id
        devices.send(action,config,edit:edit)
    }

    private func qr(_ text:String) -> UIImage? {
        let filter = CIFilter.qrCodeGenerator()
        filter.message = Data(text.utf8)
        guard let output = filter.outputImage?.transformed(by:CGAffineTransform(scaleX: 8, y: 8)),
              let image = CIContext().createCGImage(output, from:output.extent) else { return nil }
        return UIImage(cgImage:image)
    }
}
