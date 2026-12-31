import SwiftUI
import UIKit

final class AppOrientationDelegate: NSObject, UIApplicationDelegate {
    static var allowedOrientations: UIInterfaceOrientationMask = .allButUpsideDown

    func application(
        _ application: UIApplication,
        supportedInterfaceOrientationsFor window: UIWindow?
    ) -> UIInterfaceOrientationMask {
        UIDevice.current.userInterfaceIdiom == .pad ? .all : Self.allowedOrientations
    }

    @MainActor
    static func lockLandscape(_ locked: Bool, requestUpdate: Bool = true) {
        guard UIDevice.current.userInterfaceIdiom == .phone else { return }
        allowedOrientations = locked ? .landscape : .allButUpsideDown
        let scenes = UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }
        for scene in scenes {
            for window in scene.windows {
                window.rootViewController?.setNeedsUpdateOfSupportedInterfaceOrientations()
            }
        }
        if locked && requestUpdate, let scene = scenes.first(where: { $0.activationState == .foregroundActive }) ?? scenes.first {
            scene.requestGeometryUpdate(.iOS(interfaceOrientations: .landscape)) { _ in }
        }
    }

    @MainActor
    static func reapplyLandscapeIfLocked() {
        guard UIDevice.current.userInterfaceIdiom == .phone, allowedOrientations == .landscape else { return }
        let scenes = UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }
        guard let scene = scenes.first(where: { $0.activationState == .foregroundActive }) ?? scenes.first else { return }
        for window in scene.windows {
            window.rootViewController?.setNeedsUpdateOfSupportedInterfaceOrientations()
        }
        if !scene.interfaceOrientation.isLandscape {
            scene.requestGeometryUpdate(.iOS(interfaceOrientations: .landscape)) { _ in }
        }
    }

    @MainActor
    static func restorePortraitIfNeeded(forcedLandscape: Bool) {
        guard UIDevice.current.userInterfaceIdiom == .phone else { return }
        let scenes = UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }
        guard let scene = scenes.first(where: { $0.activationState == .foregroundActive }) ?? scenes.first else {
            allowedOrientations = .allButUpsideDown
            return
        }
        guard scene.interfaceOrientation.isLandscape else {
            allowedOrientations = .allButUpsideDown
            for window in scene.windows {
                window.rootViewController?.setNeedsUpdateOfSupportedInterfaceOrientations()
            }
            return
        }
        // Keep natural landscape Home when Rotation Lock is OFF and the user is holding the phone sideways.
        if !forcedLandscape && UIDevice.current.orientation.isLandscape {
            allowedOrientations = .allButUpsideDown
            for window in scene.windows {
                window.rootViewController?.setNeedsUpdateOfSupportedInterfaceOrientations()
            }
            return
        }
        allowedOrientations = .portrait
        for window in scene.windows {
            window.rootViewController?.setNeedsUpdateOfSupportedInterfaceOrientations()
        }
        scene.requestGeometryUpdate(.iOS(interfaceOrientations: .portrait)) { _ in }
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.35) {
            allowedOrientations = .allButUpsideDown
            for activeScene in UIApplication.shared.connectedScenes.compactMap({ $0 as? UIWindowScene }) {
                for window in activeScene.windows {
                    window.rootViewController?.setNeedsUpdateOfSupportedInterfaceOrientations()
                }
            }
        }
    }
}

private struct ActiveSession: Identifiable {
    let id = UUID()
    let peer: PeerDevice
    let tunnel: TunnelConnectionInfo
    let trace: ConnectionTrace
    var guestConfig: WorkspaceConfig? = nil
}

@main
struct FastDeskMobileApp: App {
    @UIApplicationDelegateAdaptor(AppOrientationDelegate.self) private var appDelegate
    @AppStorage("fd_theme_preference") private var themeRaw: String = ThemePreference.system.rawValue
    @AppStorage("fd_workspace_passphrase") private var storedPassphrase: String = ""
    @AppStorage("fd_workspace_rendezvous") private var storedRendezvous: String = ""
    @AppStorage("fd_workspace_relay") private var storedRelay: String = ""
    @AppStorage("fd_workspace_invite") private var storedInvite: String = ""
    @AppStorage("fd_workspace_trust_token") private var storedTrustToken: String = ""
    @AppStorage("fd_device_group_id") private var storedDeviceGroupID: String = ""
    @AppStorage("fd_known_peers_json") private var storedKnownPeersJSON: String = "[]"

    @Environment(\.scenePhase) private var scenePhase
    @StateObject private var devices = MyDevices()
    @StateObject private var updates = AppUpdateMonitor()
    @State private var config = WorkspaceConfig.default
    @State private var knownPeers: [PeerDevice] = []
    @State private var activeNamespaceId: String?
    @State private var workspaceDraft: WorkspaceConfig?
    @State private var activeSession: ActiveSession?
    @State private var credentialError: String?

    private var themePreference: Binding<ThemePreference> {
        Binding(
            get: { ThemePreference(rawValue: themeRaw) ?? .system },
            set: { themeRaw = $0.rawValue }
        )
    }

    var body: some Scene {
        WindowGroup {
            Group {
                if let session = activeSession {
                    StreamView(
                        peer: session.peer,
                        tunnel: session.tunnel,
                        trace: session.trace,
                        config: session.guestConfig ?? config,
                        onDisconnect: {
                            RustCoreBridge.disconnectPeer(sessionId: session.tunnel.session_id)
                            activeSession = nil
                        }
                    )
                } else if let nsId = activeNamespaceId, workspaceDraft == nil {
                    HomeView(
                        config: config,
                        knownPeers: knownPeers,
                        namespaceId: nsId,
                        themePreference: themePreference,
                        onEditWorkspace: { workspaceDraft = config },
                        onMergeKnownPeers: { discovered in
                            mergeKnownPeers(discovered)
                        },
                        onConnectPeer: { peer, tunnel, trace in
                            activeSession = ActiveSession(peer: peer, tunnel: tunnel, trace: trace)
                        }
                    )
                } else {
                    WorkspaceOnboardingView(
                        config: Binding(get: { workspaceDraft ?? config }, set: { updated in
                            if workspaceDraft != nil { workspaceDraft = updated } else { config = updated }
                        }),
                        themePreference: themePreference,
                        onCancel: workspaceDraft == nil ? nil : { workspaceDraft = nil },
                        onAddKnownPeer: { peer in
                            mergeKnownPeer(peer)
                        },
                        onJoinWorkspace: { nsId in
                            let previous = config
                            if let workspaceDraft { config = workspaceDraft }
                            if persistConfig() {
                                workspaceDraft = nil
                                activeNamespaceId = nsId
                            } else {
                                config = previous
                            }
                        }
                    )
                }
            }
            .environmentObject(devices)
            .environmentObject(updates)
            .task {
                await updates.checkIfNeeded()
            }
            .onChange(of: scenePhase) { phase in
                if phase == .active {
                    Task { await updates.checkIfNeeded() }
                }
            }
            .sheet(isPresented: $devices.presented, onDismiss: { devices.stop() }) {
                MyDevicesSheet(config: config).environmentObject(devices)
            }
            .task(id: config.groupID + String(activeSession != nil)) {
                guard !config.groupID.isEmpty, activeSession == nil else { return }
                while !Task.isCancelled {
                    if !devices.presented || (devices.guest.isEmpty && devices.link.isEmpty && devices.recovery.isEmpty && devices.error.isEmpty) {
                        devices.send("refresh", config)
                    }
                    try? await Task.sleep(nanoseconds: 7_000_000_000)
                }
            }
            .preferredColorScheme(themePreference.wrappedValue.colorScheme)
            .onAppear {
                UIDevice.current.beginGeneratingDeviceOrientationNotifications()
                devices.connectGuest = { peer, guest in
                    guard activeSession == nil else { return }
                    let tunnel = TunnelConnectionInfo(session_id: 0, peer_endpoint_id: peer.endpoint_id, link_mode: "guest",
                        rtt_ms: 0, local_sidecar_port: 0, local_media_http_port: 0, local_media_https_port: 0,
                        local_rtsp_port: 0, local_video_udp_port: 0, local_control_udp_port: 0, local_audio_udp_port: 0)
                    activeSession = ActiveSession(peer: peer, tunnel: tunnel, trace: ConnectionTrace(peer.hostname), guestConfig: guest)
                }
                devices.install = { next in
                    let old = config
                    config = next
                    if !persistConfig() { config = old; throw RustBridgeError.message("Unable to save credentials") }
                    workspaceDraft = nil
                    if old.groupID != next.groupID { knownPeers = []; persistKnownPeers() }
                    Task { @MainActor in
                        if let ns = try? await RustCoreBridge.deriveNamespaceIdAsync(passphrase: next.passphrase),
                           config == next { activeNamespaceId = ns }
                    }
                }
                loadPersistedConfig()
            }
            .onOpenURL { url in
                handleDeepLink(url)
            }
            .alert(mobileActionLabel("设备凭据", "Device credentials"), isPresented: Binding(
                get: { credentialError != nil }, set: { if !$0 { credentialError = nil } }
            )) {
                Button(mobileActionLabel("好", "OK"), role: .cancel) { credentialError = nil }
            } message: { Text(credentialError ?? "") }
        }
    }

    private func loadPersistedConfig() {
        // Migrate away from retired default URLs if present from earlier builds
        if storedRendezvous == "https://rv.fastdesk.app"
            || storedRendezvous == "https://rv.alex-liang.com"
            || storedRendezvous == "https://rv.alex-liang.com/"
        {
            storedRendezvous = ""
        }
        if storedRelay == "https://relay.alex-liang.com"
            || storedRelay == "https://relay.alex-liang.com/"
        {
            storedRelay = ""
        }
        let secrets: WorkspaceSecrets
        do {
            secrets = try WorkspaceCredentialStore.secrets() ?? WorkspaceSecrets(
                passphrase: storedPassphrase, invite: storedInvite, trustToken: storedTrustToken
            )
            if !secrets.passphrase.isEmpty {
                try WorkspaceCredentialStore.saveSecrets(secrets)
                storedPassphrase = ""; storedTrustToken = ""; storedInvite = ""
            }
            _ = try WorkspaceCredentialStore.identity()
        } catch {
            credentialError = error.localizedDescription
            return
        }
        config = WorkspaceConfig(
            passphrase: secrets.passphrase,
            rendezvousURL: storedRendezvous,
            relayURL: storedRelay,
            inviteCode: secrets.invite,
            trustToken: secrets.trustToken,
            deviceGroupID: storedDeviceGroupID
        )
        if let data = storedKnownPeersJSON.data(using: .utf8),
           let decoded = try? JSONDecoder().decode([PeerDevice].self, from: data)
        {
            knownPeers = decoded
        }
        if !config.passphrase.isEmpty {
            let pass = config.passphrase
            Task { @MainActor in
                if let ns = try? await RustCoreBridge.deriveNamespaceIdAsync(passphrase: pass),
                   config.passphrase == pass
                {
                    activeNamespaceId = ns
                }
            }
        }
    }

    @discardableResult
    private func persistConfig() -> Bool {
        do {
            try WorkspaceCredentialStore.saveSecrets(WorkspaceSecrets(
                passphrase: config.passphrase, invite: config.inviteCode, trustToken: config.trustToken
            ))
        } catch {
            credentialError = error.localizedDescription
            return false
        }
        storedPassphrase = ""; storedTrustToken = ""; storedInvite = ""
        storedRendezvous = config.rendezvousURL
        storedRelay = config.relayURL
        storedDeviceGroupID = config.groupID
        return true
    }

    private func persistKnownPeers() {
        if let data = try? JSONEncoder().encode(knownPeers),
           let raw = String(data: data, encoding: .utf8)
        {
            storedKnownPeersJSON = raw
        }
    }

    private func mergeKnownPeer(_ peer: PeerDevice) {
        mergeKnownPeers([peer])
    }

    private func mergeKnownPeers(_ incoming: [PeerDevice]) {
        guard !incoming.isEmpty else { return }
        var updated = knownPeers
        var changed = false

        for fresh in incoming {
            let key = fresh.endpoint_id.isEmpty ? fresh.device_id : fresh.endpoint_id
            if let idx = updated.firstIndex(where: { ($0.endpoint_id.isEmpty ? $0.device_id : $0.endpoint_id) == key }) {
                var merged = fresh
                var macs = fresh.effectiveMacAddrs
                for oldMac in updated[idx].effectiveMacAddrs where !macs.contains(where: { $0.caseInsensitiveCompare(oldMac) == .orderedSame }) {
                    macs.append(oldMac)
                }
                merged.mac_addrs = macs
                if merged.direct_addrs.isEmpty {
                    merged.direct_addrs = updated[idx].direct_addrs
                }
                if merged.relay_url.isEmpty {
                    merged.relay_url = updated[idx].relay_url
                }
                merged.lastSeenOnline = fresh.online || (updated[idx].lastSeenOnline ?? false)
                if updated[idx] != merged {
                    updated[idx] = merged
                    changed = true
                }
            } else {
                var copy = fresh
                copy.mac_addrs = fresh.effectiveMacAddrs
                copy.lastSeenOnline = fresh.online
                updated.insert(copy, at: 0)
                changed = true
            }
        }

        if changed {
            knownPeers = updated
            persistKnownPeers()
        }
    }

    private func handleDeepLink(_ url: URL) {
        guard activeSession == nil else { return }
        let raw = url.absoluteString
        if devices.accept(raw, config: config) || !config.groupID.isEmpty { return }
        guard let kind = FastDeskURIKind.classify(raw) else { return }
        if kind == .relay {
            guard let relay = try? RustCoreBridge.parseRelayURI(raw) else { return }
            workspaceDraft = nil
            if !relay.relay_url.isEmpty { config.relayURL = relay.relay_url }
            if !relay.rendezvous_url.isEmpty { config.rendezvousURL = relay.rendezvous_url }
            if !relay.access_token.isEmpty { config.inviteCode = relay.access_token }
            persistConfig()
            return
        }
        guard let parsed = try? RustCoreBridge.parseQrURI(raw) else { return }
        workspaceDraft = nil
        config.passphrase = parsed.passphrase
        if !parsed.rendezvous_url.isEmpty { config.rendezvousURL = parsed.rendezvous_url }
        if !parsed.relay_url.isEmpty { config.relayURL = parsed.relay_url }
        if !parsed.invite_code.isEmpty { config.inviteCode = parsed.invite_code }
        if let directPeer = PeerDevice.fromQrPayload(parsed) {
            mergeKnownPeer(directPeer)
        }
        persistConfig()
        let pass = config.passphrase
        Task { @MainActor in
            if let ns = try? await RustCoreBridge.deriveNamespaceIdAsync(passphrase: pass),
               config.passphrase == pass
            {
                activeNamespaceId = ns
            }
        }
    }
}
