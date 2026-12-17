package com.fastdesk.mobile

import android.content.Context
import android.content.Intent
import android.os.Bundle
import android.view.KeyEvent
import android.view.MotionEvent
import android.widget.Toast
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.*
import androidx.compose.ui.graphics.Color
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import kotlinx.serialization.builtins.ListSerializer

private val FastDeskLightColors = lightColorScheme(
    primary = Color(0xFF2563EB),
    background = Color(0xFFFFFFFF),
    surface = Color(0xFFF5F6F8),
    surfaceVariant = Color(0xFFF0F2F6),
    onBackground = Color(0xFF16181D),
    onSurface = Color(0xFF16181D),
    onSurfaceVariant = Color(0xFF595E69)
)

private val FastDeskDarkColors = darkColorScheme(
    primary = Color(0xFF3B82F6),
    background = Color(0xFF18191D),
    surface = Color(0xFF23262D),
    surfaceVariant = Color(0xFF282B33),
    onBackground = Color(0xFFEEF0F4),
    onSurface = Color(0xFFEEF0F4),
    onSurfaceVariant = Color(0xFFA0A6B3)
)

class MainActivity : ComponentActivity() {
    private class DeepLink(val uri: String, val kind: FastDeskUriKind)

    private var incomingDeepLink by mutableStateOf<DeepLink?>(null)

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        handleIntent(intent)

        setContent {
            val prefs = remember { getSharedPreferences("fastdesk_mobile", Context.MODE_PRIVATE) }
            val scope = rememberCoroutineScope()
            val launchLink = remember { incomingDeepLink }
            var themePref by remember {
                val saved = prefs.getString("theme", ThemePreference.SYSTEM.name)
                mutableStateOf(
                    runCatching { ThemePreference.valueOf(saved ?: "") }
                        .getOrDefault(ThemePreference.SYSTEM)
                )
            }
            var savedConfig by remember {
                val rawRv = prefs.getString("rendezvous_url", "").orEmpty().trim()
                val migratedRv = if (
                    rawRv == "https://rv.fastdesk.app" ||
                    rawRv == "https://rv.alex-liang.com" ||
                    rawRv == "https://rv.alex-liang.com/"
                ) "" else rawRv
                val rawRelay = prefs.getString("relay_url", "").orEmpty().trim()
                val migratedRelay = if (
                    rawRelay == "https://relay.alex-liang.com" ||
                    rawRelay == "https://relay.alex-liang.com/"
                ) "" else rawRelay
                mutableStateOf(
                    WorkspaceConfig(
                        kdfVersion = prefs.getInt("kdf_version", 1),
                        passphrase = prefs.getString("passphrase", "").orEmpty(),
                        rendezvousUrl = migratedRv,
                        relayUrl = migratedRelay,
                        inviteCode = prefs.getString("invite_code", "").orEmpty(),
                        trustToken = prefs.getString("trust_token", "").orEmpty()
                    )
                )
            }
            var config by remember { mutableStateOf(savedConfig) }
            var workspaceLoaded by remember { mutableStateOf(false) }
            var legacyNamespaceId by remember {
                mutableStateOf(prefs.getString("legacy_workspace_namespace", null))
            }
            var workspaceRevision by remember { mutableIntStateOf(0) }
            var knownPeers by remember { mutableStateOf(emptyList<PeerDevice>()) }
            var pendingPairing by remember { mutableStateOf<Pair<WorkspaceConfig, PeerDevice>?>(null) }
            var namespaceId by remember { mutableStateOf<String?>(null) }
            var savedNamespaceId by remember { mutableStateOf<String?>(null) }
            var activePeer by remember { mutableStateOf<PeerDevice?>(null) }
            var activeTunnel by remember { mutableStateOf<TunnelConnectResp?>(null) }
            var streamConnectionMode by remember { mutableStateOf(StreamConnectionMode.DEFAULT) }
            var activeTerminalPeer by remember { mutableStateOf<PeerDevice?>(null) }
            var activeTerminalTunnel by remember { mutableStateOf<TunnelConnectResp?>(null) }

            fun peerPreference(workspaceId: String): String = "known_peers_json/$workspaceId"

            fun loadKnownPeers(workspaceId: String): List<PeerDevice> {
                val saved = prefs.getString(peerPreference(workspaceId), null)
                    ?: prefs.getString("known_peers_json", "[]").takeIf { workspaceId == legacyNamespaceId }
                    ?: "[]"
                return runCatching {
                    NativeCore.json.decodeFromString(ListSerializer(PeerDevice.serializer()), saved)
                }.getOrDefault(emptyList())
            }

            fun mergeKnownPeers(workspaceId: String, incoming: List<PeerDevice>) {
                if (incoming.isEmpty() || namespaceId != workspaceId) return
                val next = mergeWorkspacePeers(knownPeers, incoming)
                if (next == knownPeers) return
                knownPeers = next
                runCatching {
                    val raw = NativeCore.json.encodeToString(ListSerializer(PeerDevice.serializer()), next)
                    prefs.edit().putString(peerPreference(workspaceId), raw).apply()
                }
            }

            fun openWorkspace(next: WorkspaceConfig, workspaceId: String, peer: PeerDevice? = null) {
                val savedPeers = loadKnownPeers(workspaceId)
                knownPeers = if (peer == null) savedPeers
                    else mergeWorkspacePeers(savedPeers, listOf(peer), paired = true)
                config = next
                savedConfig = next
                namespaceId = workspaceId
                savedNamespaceId = workspaceId
                workspaceRevision++
                pendingPairing = null
                saveConfig(prefs, next, workspaceId, knownPeers)
            }

            suspend fun deriveNamespace(workspace: WorkspaceConfig): String? = withContext(Dispatchers.IO) {
                runCatching {
                    NativeCore.json.decodeFromString(
                        DeriveWorkspaceResp.serializer(),
                        NativeCore.deriveWorkspaceJsonWithKdf(workspace.passphrase, workspace.kdfVersion)
                    ).namespace_id
                }.getOrNull()
            }

            fun canImport(link: DeepLink, original: WorkspaceConfig): Boolean {
                if (incomingDeepLink !== link) return false
                if (activeTunnel != null || activeTerminalTunnel != null) {
                    Toast.makeText(this@MainActivity, "请先断开当前会话，再打开配对链接。", Toast.LENGTH_SHORT).show()
                    incomingDeepLink = null
                    return false
                }
                if (config != original) {
                    incomingDeepLink = null
                    return false
                }
                return true
            }

            // Associate unscoped records with the saved workspace before importing a launch link.
            LaunchedEffect(Unit) {
                if (savedConfig.passphrase.isNotBlank()) {
                    deriveNamespace(savedConfig)?.let { workspaceId ->
                        if (legacyNamespaceId == null && !prefs.contains("workspace_scoped_peers")) {
                            legacyNamespaceId = workspaceId
                            prefs.edit()
                                .putString("legacy_workspace_namespace", workspaceId)
                                .putString("trust_token/$workspaceId", savedConfig.trustToken)
                                .apply()
                        }
                        namespaceId = workspaceId
                        savedNamespaceId = workspaceId
                        knownPeers = loadKnownPeers(workspaceId)
                    }
                }
                workspaceLoaded = true
            }

            LaunchedEffect(incomingDeepLink, workspaceLoaded) {
                if (!workspaceLoaded) return@LaunchedEffect
                val link = incomingDeepLink ?: return@LaunchedEffect
                val original = config
                val originalRevision = workspaceRevision
                if (!canImport(link, original)) return@LaunchedEffect
                if (link.kind == FastDeskUriKind.RELAY) {
                    val raw = withContext(Dispatchers.IO) { NativeCore.parseRelayUri(link.uri) }
                    if (!canImport(link, original)) return@LaunchedEffect
                    val parsed = runCatching {
                        NativeCore.json.decodeFromString(ParseRelayResp.serializer(), raw)
                    }.getOrNull()
                    if (parsed?.ok == true) {
                        val next = original.importRelay(parsed)
                        config = next
                        workspaceRevision++
                        if (original.sameWorkspace(savedConfig)) {
                            savedConfig = savedConfig.importRelay(parsed)
                            saveConfig(prefs, savedConfig)
                        }
                    }
                    incomingDeepLink = null
                    return@LaunchedEffect
                }
                val raw = withContext(Dispatchers.IO) { NativeCore.parseQrUri(link.uri) }
                if (!canImport(link, original)) return@LaunchedEffect
                val parsed = runCatching {
                    NativeCore.json.decodeFromString(ParseQrResp.serializer(), raw)
                }.getOrNull()
                if (parsed?.ok == true && parsed.passphrase != null) {
                    val next = original.importPairing(parsed)
                    val derived = deriveNamespace(next)
                    if (!canImport(link, original)) return@LaunchedEffect
                    if (derived != null && workspaceRevision == originalRevision) {
                        val trustToken = if (derived == savedNamespaceId) savedConfig.trustToken
                            else prefs.getString("trust_token/$derived", "").orEmpty()
                        openWorkspace(next.copy(trustToken = trustToken), derived, PeerDevice.fromQrResp(parsed))
                    }
                }
                incomingDeepLink = null
            }

            val darkTheme = when (themePref) {
                ThemePreference.LIGHT -> false
                ThemePreference.DARK -> true
                ThemePreference.SYSTEM -> isSystemInDarkTheme()
            }

            fun cycleTheme() {
                val all = ThemePreference.entries
                val next = all[(all.indexOf(themePref) + 1) % all.size]
                themePref = next
                prefs.edit().putString("theme", next.name).apply()
            }

            MaterialTheme(colorScheme = if (darkTheme) FastDeskDarkColors else FastDeskLightColors) {
                if (!workspaceLoaded || (launchLink != null && incomingDeepLink === launchLink)) {
                    CircularProgressIndicator()
                } else if (activePeer != null && activeTunnel != null) {
                    StreamScreen(
                        config = config,
                        peer = activePeer!!,
                        tunnel = activeTunnel!!,
                        connectionMode = streamConnectionMode,
                        unlockKey = workspaceUnlockKey(namespaceId!!, legacyNamespaceId, activePeer!!),
                        onDisconnect = {
                            val sid = activeTunnel!!.session_id
                            activePeer = null
                            activeTunnel = null
                            streamConnectionMode = StreamConnectionMode.DEFAULT
                            scope.launch(Dispatchers.IO) {
                                NativeCore.disconnectPeer(sid)
                            }
                        }
                    )
                } else if (activeTerminalPeer != null && activeTerminalTunnel != null) {
                    // Lightweight Sidecar-only terminal route (no video stream started!)
                    TerminalScreen(
                        peer = activeTerminalPeer!!,
                        baseUrl = activeTerminalTunnel!!.sidecarBaseUrl(),
                        trustToken = config.trustToken,
                        linkBadge = mobileRouteLabel(
                            activeTerminalTunnel!!.link_mode,
                            activeTerminalTunnel!!.rtt_ms.takeIf { it > 0 }
                        ),
                        onBack = {
                            val sid = activeTerminalTunnel!!.session_id
                            activeTerminalPeer = null
                            activeTerminalTunnel = null
                            scope.launch(Dispatchers.IO) {
                                NativeCore.disconnectPeer(sid)
                            }
                        }
                    )
                } else if (namespaceId != null) {
                    val workspace = config
                    val workspaceId = namespaceId!!
                    val revision = workspaceRevision
                    fun acceptTunnel(tunnel: TunnelConnectResp): Boolean {
                        if (config == workspace && namespaceId == workspaceId && workspaceRevision == revision &&
                            activeTunnel == null && activeTerminalTunnel == null && incomingDeepLink == null
                        ) return true
                        scope.launch(Dispatchers.IO) { NativeCore.disconnectPeer(tunnel.session_id) }
                        return false
                    }
                    DeviceListScreen(
                        config = workspace,
                        knownPeers = knownPeers,
                        namespaceId = workspaceId,
                        legacyNamespaceId = legacyNamespaceId,
                        workspaceRevision = revision,
                        themePreference = themePref,
                        onThemeCycle = { cycleTheme() },
                        onEditWorkspace = { namespaceId = null },
                        onPeersDiscovered = { discovered ->
                            if (workspaceRevision == revision) mergeKnownPeers(workspaceId, discovered)
                        },
                        onConnectPeer = { peer, tunnel, mode ->
                            if (acceptTunnel(tunnel)) {
                                streamConnectionMode = mode
                                activePeer = peer
                                activeTunnel = tunnel
                            }
                        },
                        onOpenTerminal = { peer, tunnel ->
                            if (acceptTunnel(tunnel)) {
                                activeTerminalPeer = peer
                                activeTerminalTunnel = tunnel
                            }
                        }
                    )
                } else {
                    OnboardingScreen(
                        config = config,
                        onConfigChange = { next ->
                            if (!config.sameWorkspace(next)) pendingPairing = null
                            config = config.editingWorkspace(next, savedConfig)
                        },
                        onImportPairing = { pairing ->
                            val draft = config
                            val imported = draft.importPairing(pairing, savedConfig)
                            val tokenEnteredBeforeWorkspace = draft.passphrase.isBlank() &&
                                draft.trustToken != savedConfig.trustToken
                            val trustToken = draft.trustToken.takeIf {
                                draft.sameWorkspace(imported) || tokenEnteredBeforeWorkspace
                            }.orEmpty()
                            config = imported.copy(trustToken = trustToken)
                            pendingPairing = PeerDevice.fromQrResp(pairing)?.let { config to it }
                        },
                        onImportRelay = { relay -> config = config.importRelay(relay) },
                        themePreference = themePref,
                        onThemeCycle = { cycleTheme() },
                        onJoinWorkspace = { ns, requested ->
                            if (namespaceId == null && config.passphrase == requested.passphrase &&
                                config.kdfVersion == requested.kdfVersion
                            ) {
                                val peer = pendingPairing?.takeIf { it.first.sameWorkspace(config) }?.second
                                openWorkspace(config, ns, peer)
                            }
                        }
                    )
                }
            }
        }
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        handleIntent(intent)
    }

    override fun dispatchKeyEvent(event: KeyEvent): Boolean {
        if (CoreGamepadEventBus.dispatchKey(event)) return true
        return super.dispatchKeyEvent(event)
    }

    override fun dispatchGenericMotionEvent(ev: MotionEvent): Boolean {
        if (CoreGamepadEventBus.dispatchMotion(ev)) return true
        return super.dispatchGenericMotionEvent(ev)
    }

    private fun handleIntent(intent: Intent?) {
        if (intent?.action != Intent.ACTION_VIEW) return
        val uri = intent.dataString ?: return
        val kind = classifyFastDeskUri(uri) ?: return
        incomingDeepLink = DeepLink(uri, kind)
    }

    private fun saveConfig(
        prefs: android.content.SharedPreferences,
        cfg: WorkspaceConfig,
        workspaceId: String? = null,
        peers: List<PeerDevice> = emptyList()
    ) {
        val edit = prefs.edit()
            .putInt("kdf_version", cfg.kdfVersion)
            .putString("passphrase", cfg.passphrase)
            .putString("rendezvous_url", cfg.rendezvousUrl)
            .putString("relay_url", cfg.relayUrl)
            .putString("invite_code", cfg.inviteCode)
            .putString("trust_token", cfg.trustToken)
        if (workspaceId != null) {
            val encoded = NativeCore.json.encodeToString(ListSerializer(PeerDevice.serializer()), peers)
            edit.putBoolean("workspace_scoped_peers", true)
                .putString("known_peers_json/$workspaceId", encoded)
                .putString("trust_token/$workspaceId", cfg.trustToken)
        }
        edit.apply()
    }
}
