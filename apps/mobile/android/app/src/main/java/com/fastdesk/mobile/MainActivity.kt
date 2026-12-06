package com.fastdesk.mobile

import android.content.Context
import android.content.Intent
import android.os.Bundle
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
    private var incomingDeepLinkUri by mutableStateOf<String?>(null)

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
                val rawRv = prefs.getString("rendezvous_url", "").orEmpty()
                val migratedRv = if (rawRv == "https://rv.fastdesk.app") "" else rawRv
                mutableStateOf(
                    WorkspaceConfig(
                        passphrase = prefs.getString("passphrase", "").orEmpty(),
                        rendezvousUrl = migratedRv,
                        relayUrl = prefs.getString("relay_url", "").orEmpty(),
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

            fun mergeKnownPeer(peer: PeerDevice) {
                val next = listOf(peer) + knownPeers.filter { it.endpoint_id != peer.endpoint_id }
                knownPeers = next
                runCatching {
                    val raw = NativeCore.json.encodeToString(ListSerializer(PeerDevice.serializer()), next)
                    prefs.edit().putString("known_peers_json", raw).apply()
                }
            }

            // Offload initial 100k PBKDF2 key derivation off the main UI thread
            LaunchedEffect(Unit) {
                if (incomingDeepLinkUri == null && config.passphrase.isNotBlank() && namespaceId == null) {
                    val pass = config.passphrase
                    val derived = withContext(Dispatchers.IO) {
                        runCatching {
                            NativeCore.json.decodeFromString(
                                DeriveWorkspaceResp.serializer(),
                                NativeCore.deriveWorkspaceJson(pass)
                            ).namespace_id
                        }.getOrNull()
                    }
                    if (config.passphrase == pass && incomingDeepLinkUri == null) {
                        namespaceId = derived
                    }
                }
            }

            LaunchedEffect(incomingDeepLinkUri) {
                val uri = incomingDeepLinkUri ?: return@LaunchedEffect
                if (uri.startsWith("fastdesk://relay")) {
                    val raw = withContext(Dispatchers.IO) { NativeCore.parseRelayUri(uri) }
                    val parsed = runCatching {
                        NativeCore.json.decodeFromString(ParseRelayResp.serializer(), raw)
                    }.getOrNull()
                    if (parsed?.ok == true) {
                        val next = config.copy(
                            relayUrl = parsed.relay_url?.ifBlank { null } ?: config.relayUrl,
                            rendezvousUrl = parsed.rendezvous_url?.ifBlank { null } ?: config.rendezvousUrl,
                            inviteCode = parsed.access_token?.ifBlank { null } ?: config.inviteCode
                        )
                        config = next
                        saveConfig(prefs, next)
                    }
                    incomingDeepLinkUri = null
                    return@LaunchedEffect
                }
                val raw = withContext(Dispatchers.IO) { NativeCore.parseQrUri(uri) }
                val parsed = runCatching {
                    NativeCore.json.decodeFromString(ParseQrResp.serializer(), raw)
                }.getOrNull()
                if (parsed?.ok == true && parsed.passphrase != null) {
                    val next = config.copy(
                        passphrase = parsed.passphrase,
                        rendezvousUrl = parsed.rendezvous_url?.ifBlank { null } ?: config.rendezvousUrl,
                        relayUrl = parsed.relay_url?.ifBlank { null } ?: config.relayUrl,
                        inviteCode = parsed.invite_code?.ifBlank { null } ?: config.inviteCode
                    )
                    config = next
                    saveConfig(prefs, next)
                    PeerDevice.fromQrResp(parsed)?.let { mergeKnownPeer(it) }
                    namespaceId = withContext(Dispatchers.IO) {
                        runCatching {
                            NativeCore.json.decodeFromString(
                                DeriveWorkspaceResp.serializer(),
                                NativeCore.deriveWorkspaceJson(next.passphrase)
                            ).namespace_id
                        }.getOrNull()
                    }
                }
                incomingDeepLinkUri = null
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
                        peer = activePeer!!,
                        tunnel = activeTunnel!!,
                        trustToken = config.trustToken,
                        onDisconnect = {
                            val sid = activeTunnel!!.session_id
                            activePeer = null
                            activeTunnel = null
                            scope.launch(Dispatchers.IO) {
                                NativeCore.disconnectPeer(sid)
                            }
                        }
                    )
                } else if (namespaceId != null) {
                    DeviceListScreen(
                        config = config,
                        knownPeers = knownPeers,
                        namespaceId = namespaceId!!,
                        themePreference = themePref,
                        onThemeCycle = { cycleTheme() },
                        onEditWorkspace = { namespaceId = null },
                        onConnectPeer = { peer, tunnel ->
                            activePeer = peer
                            activeTunnel = tunnel
                        }
                    )
                } else {
                    OnboardingScreen(
                        config = config,
                        onConfigChange = { config = it },
                        onAddKnownPeer = { peer -> mergeKnownPeer(peer) },
                        themePreference = themePref,
                        onThemeCycle = { cycleTheme() },
                        onJoinWorkspace = { ns ->
                            saveConfig(prefs, config)
                            namespaceId = ns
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
        val data = intent?.dataString
        if (!data.isNullOrBlank() && data.startsWith("fastdesk://")) {
            incomingDeepLinkUri = data
        }
    }

    private fun saveConfig(prefs: android.content.SharedPreferences, cfg: WorkspaceConfig) {
        prefs.edit()
            .putString("passphrase", cfg.passphrase)
            .putString("rendezvous_url", cfg.rendezvousUrl)
            .putString("relay_url", cfg.relayUrl)
            .putString("invite_code", cfg.inviteCode)
            .putString("trust_token", cfg.trustToken)
            .apply()
    }
}
