import SwiftUI

private struct ActiveSession: Identifiable {
    let id = UUID()
    let peer: PeerDevice
    let tunnel: TunnelConnectionInfo
}

@main
struct FastDeskMobileApp: App {
    @AppStorage("fd_theme_preference") private var themeRaw: String = ThemePreference.system.rawValue
    @AppStorage("fd_workspace_passphrase") private var storedPassphrase: String = ""
    @AppStorage("fd_workspace_rendezvous") private var storedRendezvous: String = ""
    @AppStorage("fd_workspace_relay") private var storedRelay: String = ""
    @AppStorage("fd_workspace_invite") private var storedInvite: String = ""
    @AppStorage("fd_workspace_trust_token") private var storedTrustToken: String = ""
    @AppStorage("fd_known_peers_json") private var storedKnownPeersJSON: String = "[]"

    @State private var config = WorkspaceConfig.default
    @State private var knownPeers: [PeerDevice] = []
    @State private var activeNamespaceId: String?
    @State private var activeSession: ActiveSession?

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
                        config: config,
                        onDisconnect: {
                            RustCoreBridge.disconnectPeer(sessionId: session.tunnel.session_id)
                            activeSession = nil
                        }
                    )
                } else if let nsId = activeNamespaceId {
                    DeviceListView(
                        config: config,
                        knownPeers: knownPeers,
                        namespaceId: nsId,
                        themePreference: themePreference,
                        onEditWorkspace: {
                            activeNamespaceId = nil
                        },
                        onMergeKnownPeers: { discovered in
                            mergeKnownPeers(discovered)
                        },
                        onConnectPeer: { peer, tunnel in
                            activeSession = ActiveSession(peer: peer, tunnel: tunnel)
                        }
                    )
                } else {
                    WorkspaceOnboardingView(
                        config: $config,
                        themePreference: themePreference,
                        onAddKnownPeer: { peer in
                            mergeKnownPeer(peer)
                        },
                        onJoinWorkspace: { nsId in
                            persistConfig()
                            activeNamespaceId = nsId
                        }
                    )
                }
            }
            .preferredColorScheme(themePreference.wrappedValue.colorScheme)
            .onAppear {
                loadPersistedConfig()
            }
            .onOpenURL { url in
                handleDeepLink(url)
            }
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
        config = WorkspaceConfig(
            passphrase: storedPassphrase,
            rendezvousURL: storedRendezvous,
            relayURL: storedRelay,
            inviteCode: storedInvite,
            trustToken: storedTrustToken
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

    private func persistConfig() {
        storedPassphrase = config.passphrase
        storedRendezvous = config.rendezvousURL
        storedRelay = config.relayURL
        storedInvite = config.inviteCode
        storedTrustToken = config.trustToken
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
        let raw = url.absoluteString
        guard let kind = FastDeskURIKind.classify(raw) else { return }
        if kind == .relay {
            guard let relay = try? RustCoreBridge.parseRelayURI(raw) else { return }
            if !relay.relay_url.isEmpty { config.relayURL = relay.relay_url }
            if !relay.rendezvous_url.isEmpty { config.rendezvousURL = relay.rendezvous_url }
            if !relay.access_token.isEmpty { config.inviteCode = relay.access_token }
            persistConfig()
            return
        }
        guard let parsed = try? RustCoreBridge.parseQrURI(raw) else { return }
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
