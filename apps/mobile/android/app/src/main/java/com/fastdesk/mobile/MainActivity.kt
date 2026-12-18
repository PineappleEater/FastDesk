package com.fastdesk.mobile

import android.content.Context
import android.content.Intent
import android.os.Bundle
import android.widget.Toast
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.compose.foundation.isSystemInDarkTheme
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
            var themePref by remember {
                val saved = prefs.getString("theme", ThemePreference.SYSTEM.name)
                mutableStateOf(
                    runCatching { ThemePreference.valueOf(saved ?: "") }
                        .getOrDefault(ThemePreference.SYSTEM)
                )
            }
            var config by remember {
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
            var knownPeers by remember {
                val saved = prefs.getString("known_peers_json", "[]").orEmpty()
                val decoded = runCatching {
                    NativeCore.json.decodeFromString(ListSerializer(PeerDevice.serializer()), saved)
                }.getOrDefault(emptyList())
                mutableStateOf(decoded)
            }
            var namespaceId by remember { mutableStateOf<String?>(null) }
            var activePeer by remember { mutableStateOf<PeerDevice?>(null) }
            var activeTunnel by remember { mutableStateOf<TunnelConnectResp?>(null) }
            var activeTerminalPeer by remember { mutableStateOf<PeerDevice?>(null) }
            var activeTerminalTunnel by remember { mutableStateOf<TunnelConnectResp?>(null) }

            fun mergeKnownPeers(incoming: List<PeerDevice>) {
                if (incoming.isEmpty()) return
                val byKey = LinkedHashMap<String, PeerDevice>()
                for (existing in knownPeers) {
                    val key = existing.endpoint_id.ifBlank { existing.device_id }
                    byKey[key] = existing
                }
                for (peer in incoming) {
                    val key = peer.endpoint_id.ifBlank { peer.device_id }
                    val prev = byKey[key]
                    val mergedMacs = linkedSetOf<String>().apply {
                        peer.macAddrs.filter { it.isNotBlank() }.let(::addAll)
                        prev?.macAddrs?.filter { it.isNotBlank() }?.let(::addAll)
                    }.toList()
                    val mergedAddrs = linkedSetOf<String>().apply {
                        peer.direct_addrs.filter { it.isNotBlank() }.let(::addAll)
                        if (peer.direct_addrs.isEmpty()) {
                            prev?.direct_addrs?.filter { it.isNotBlank() }?.let(::addAll)
                        }
                    }.toList()
                    byKey[key] = peer.copy(
                        macAddrs = mergedMacs,
                        direct_addrs = mergedAddrs,
                        relay_url = peer.relay_url.ifBlank { prev?.relay_url.orEmpty() }
                    )
                }
                val next = byKey.values.toList().take(32)
                knownPeers = next
                runCatching {
                    val raw = NativeCore.json.encodeToString(ListSerializer(PeerDevice.serializer()), next)
                    prefs.edit().putString("known_peers_json", raw).apply()
                }
            }

            fun mergeKnownPeer(peer: PeerDevice) {
                mergeKnownPeers(listOf(peer))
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

            // Offload initial workspace key derivation off the main UI thread
            LaunchedEffect(Unit) {
                if (config.passphrase.isNotBlank() && namespaceId == null) {
                    val version = config.kdfVersion
                    val pass = config.passphrase
                    val derived = withContext(Dispatchers.IO) {
                        runCatching {
                            NativeCore.json.decodeFromString(
                                DeriveWorkspaceResp.serializer(),
                                NativeCore.deriveWorkspaceJsonWithKdf(pass, version)
                            ).namespace_id
                        }.getOrNull()
                    }
                    if (config.passphrase == pass && config.kdfVersion == version && namespaceId == null) {
                        namespaceId = derived
                    }
                }
            }

            LaunchedEffect(incomingDeepLink) {
                val link = incomingDeepLink ?: return@LaunchedEffect
                val original = config
                if (!canImport(link, original)) return@LaunchedEffect
                if (link.kind == FastDeskUriKind.RELAY) {
                    val raw = withContext(Dispatchers.IO) { NativeCore.parseRelayUri(link.uri) }
                    if (!canImport(link, original)) return@LaunchedEffect
                    val parsed = runCatching {
                        NativeCore.json.decodeFromString(ParseRelayResp.serializer(), raw)
                    }.getOrNull()
                    if (parsed?.ok == true) {
                        val next = original.copy(
                            relayUrl = parsed.relay_url?.ifBlank { null } ?: original.relayUrl,
                            rendezvousUrl = parsed.rendezvous_url?.ifBlank { null } ?: original.rendezvousUrl,
                            inviteCode = parsed.access_token?.ifBlank { null } ?: original.inviteCode
                        )
                        config = next
                        saveConfig(prefs, next)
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
                    val next = original.copy(
                        kdfVersion = parsed.v ?: 1,
                        passphrase = parsed.passphrase,
                        rendezvousUrl = parsed.rendezvous_url?.ifBlank { null } ?: original.rendezvousUrl,
                        relayUrl = parsed.relay_url?.ifBlank { null } ?: original.relayUrl,
                        inviteCode = parsed.invite_code?.ifBlank { null } ?: original.inviteCode
                    )
                    val derived = withContext(Dispatchers.IO) {
                        runCatching {
                            NativeCore.json.decodeFromString(
                                DeriveWorkspaceResp.serializer(),
                                NativeCore.deriveWorkspaceJsonWithKdf(next.passphrase, next.kdfVersion)
                            ).namespace_id
                        }.getOrNull()
                    }
                    if (!canImport(link, original)) return@LaunchedEffect
                    if (derived != null) {
                        config = next
                        namespaceId = derived
                        saveConfig(prefs, next)
                        PeerDevice.fromQrResp(parsed)?.let { mergeKnownPeer(it) }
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
                if (activePeer != null && activeTunnel != null) {
                    StreamScreen(
                        config = config,
                        peer = activePeer!!,
                        tunnel = activeTunnel!!,
                        onDisconnect = {
                            val sid = activeTunnel!!.session_id
                            activePeer = null
                            activeTunnel = null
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
                        linkBadge = activeTerminalPeer!!.linkBadgeText(),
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
                    fun acceptTunnel(tunnel: TunnelConnectResp): Boolean {
                        if (config == workspace && namespaceId == workspaceId &&
                            activeTunnel == null && activeTerminalTunnel == null
                        ) return true
                        scope.launch(Dispatchers.IO) { NativeCore.disconnectPeer(tunnel.session_id) }
                        return false
                    }
                    DeviceListScreen(
                        config = workspace,
                        knownPeers = knownPeers,
                        namespaceId = workspaceId,
                        themePreference = themePref,
                        onThemeCycle = { cycleTheme() },
                        onEditWorkspace = { namespaceId = null },
                        onPeersDiscovered = { discovered -> mergeKnownPeers(discovered) },
                        onConnectPeer = { peer, tunnel ->
                            if (acceptTunnel(tunnel)) {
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
                        onConfigChange = { config = it },
                        onAddKnownPeer = { peer -> mergeKnownPeer(peer) },
                        themePreference = themePref,
                        onThemeCycle = { cycleTheme() },
                        onJoinWorkspace = { ns, requested ->
                            if (namespaceId == null && config.passphrase == requested.passphrase &&
                                config.kdfVersion == requested.kdfVersion
                            ) {
                                saveConfig(prefs, config)
                                namespaceId = ns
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

    private fun handleIntent(intent: Intent?) {
        if (intent?.action != Intent.ACTION_VIEW) return
        val uri = intent.dataString ?: return
        val kind = classifyFastDeskUri(uri) ?: return
        incomingDeepLink = DeepLink(uri, kind)
    }

    private fun saveConfig(prefs: android.content.SharedPreferences, cfg: WorkspaceConfig) {
        prefs.edit()
            .putInt("kdf_version", cfg.kdfVersion)
            .putString("passphrase", cfg.passphrase)
            .putString("rendezvous_url", cfg.rendezvousUrl)
            .putString("relay_url", cfg.relayUrl)
            .putString("invite_code", cfg.inviteCode)
            .putString("trust_token", cfg.trustToken)
            .apply()
    }
}
