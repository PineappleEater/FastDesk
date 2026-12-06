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
            var themePref by remember {
                val saved = prefs.getString("theme", ThemePreference.SYSTEM.name)
                mutableStateOf(
                    runCatching { ThemePreference.valueOf(saved ?: "") }
                        .getOrDefault(ThemePreference.SYSTEM)
                )
            }
            var config by remember {
                mutableStateOf(
                    WorkspaceConfig(
                        passphrase = prefs.getString("passphrase", "").orEmpty(),
                        rendezvousUrl = prefs.getString("rendezvous_url", "https://rv.fastdesk.app").orEmpty(),
                        relayUrl = prefs.getString("relay_url", "https://aps1-1.relay.n0.iroh.link.").orEmpty(),
                        inviteCode = prefs.getString("invite_code", "").orEmpty(),
                        trustToken = prefs.getString("trust_token", "").orEmpty()
                    )
                )
            }
            var namespaceId by remember {
                mutableStateOf(
                    if (config.passphrase.isNotEmpty()) {
                        runCatching {
                            NativeCore.json.decodeFromString(
                                DeriveWorkspaceResp.serializer(),
                                NativeCore.deriveWorkspaceJson(config.passphrase)
                            ).namespace_id
                        }.getOrNull()
                    } else null
                )
            }
            var activePeer by remember { mutableStateOf<PeerDevice?>(null) }
            var activeTunnel by remember { mutableStateOf<TunnelConnectResp?>(null) }

            LaunchedEffect(incomingDeepLinkUri) {
                val uri = incomingDeepLinkUri ?: return@LaunchedEffect
                val raw = NativeCore.parseQrUri(uri)
                val parsed = runCatching {
                    NativeCore.json.decodeFromString(ParseQrResp.serializer(), raw)
                }.getOrNull()
                if (parsed?.ok == true && parsed.passphrase != null) {
                    val next = config.copy(
                        passphrase = parsed.passphrase,
                        rendezvousUrl = parsed.rendezvous_url?.ifBlank { null } ?: config.rendezvousUrl,
                        relayUrl = parsed.relay_url?.ifBlank { null } ?: config.relayUrl,
                        inviteCode = parsed.invite_code ?: config.inviteCode
                    )
                    config = next
                    saveConfig(prefs, next)
                    namespaceId = runCatching {
                        NativeCore.json.decodeFromString(
                            DeriveWorkspaceResp.serializer(),
                            NativeCore.deriveWorkspaceJson(next.passphrase)
                        ).namespace_id
                    }.getOrNull()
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
                            NativeCore.disconnectPeer(activeTunnel!!.session_id)
                            activePeer = null
                            activeTunnel = null
                        }
                    )
                } else if (namespaceId != null) {
                    DeviceListScreen(
                        config = config,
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
