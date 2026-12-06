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
    @AppStorage("fd_workspace_rendezvous") private var storedRendezvous: String = "https://rv.fastdesk.app"
    @AppStorage("fd_workspace_relay") private var storedRelay: String = "https://aps1-1.relay.n0.iroh.link."
    @AppStorage("fd_workspace_invite") private var storedInvite: String = ""
    @AppStorage("fd_workspace_trust_token") private var storedTrustToken: String = ""

    @State private var config = WorkspaceConfig.default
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
                        trustToken: config.trustToken,
                        onDisconnect: {
                            RustCoreBridge.disconnectPeer(sessionId: session.tunnel.session_id)
                            activeSession = nil
                        }
                    )
                } else if let nsId = activeNamespaceId {
                    DeviceListView(
                        config: config,
                        namespaceId: nsId,
                        themePreference: themePreference,
                        onEditWorkspace: {
                            activeNamespaceId = nil
                        },
                        onConnectPeer: { peer, tunnel in
                            activeSession = ActiveSession(peer: peer, tunnel: tunnel)
                        }
                    )
                } else {
                    WorkspaceOnboardingView(
                        config: $config,
                        themePreference: themePreference,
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
        config = WorkspaceConfig(
            passphrase: storedPassphrase,
            rendezvousURL: storedRendezvous,
            relayURL: storedRelay,
            inviteCode: storedInvite,
            trustToken: storedTrustToken
        )
        if !config.passphrase.isEmpty,
           let ns = try? RustCoreBridge.deriveNamespaceId(passphrase: config.passphrase)
        {
            activeNamespaceId = ns
        }
    }

    private func persistConfig() {
        storedPassphrase = config.passphrase
        storedRendezvous = config.rendezvousURL
        storedRelay = config.relayURL
        storedInvite = config.inviteCode
        storedTrustToken = config.trustToken
    }

    private func handleDeepLink(_ url: URL) {
        guard url.scheme == "fastdesk",
              let parsed = try? RustCoreBridge.parseQrURI(url.absoluteString)
        else { return }
        config.passphrase = parsed.passphrase
        if !parsed.rendezvous_url.isEmpty { config.rendezvousURL = parsed.rendezvous_url }
        if !parsed.relay_url.isEmpty { config.relayURL = parsed.relay_url }
        config.inviteCode = parsed.invite_code
        persistConfig()
        activeNamespaceId = try? RustCoreBridge.deriveNamespaceId(passphrase: config.passphrase)
    }
}
