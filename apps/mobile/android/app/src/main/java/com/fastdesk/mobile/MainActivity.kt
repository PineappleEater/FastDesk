package com.fastdesk.mobile

import android.content.Context
import android.content.Intent
import android.os.Build
import android.os.Bundle
import android.view.WindowManager
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.compose.foundation.background
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.layout.*
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.unit.dp
import androidx.core.view.WindowCompat
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import kotlinx.serialization.builtins.ListSerializer

private val FastDeskLightColors = lightColorScheme(
    primary = Color(0xFF1262D5),
    onPrimary = Color.White,
    secondary = Color(0xFF28558C),
    primaryContainer = Color(0xFFD9E9FF), onPrimaryContainer = Color(0xFF164A8F),
    secondaryContainer = Color(0xFFDDEAFD), onSecondaryContainer = Color(0xFF163D77),
    surfaceContainerHigh = Color(0xFFFFFFFF), outline = Color(0xFF7588A3),
    outlineVariant = Color(0x33294A76),
    background = Color(0xFFFAFAFC),
    surface = Color(0xFFFAFAFC),
    surfaceVariant = Color(0xFFE8E9EE),
    onBackground = Color(0xFF191A1F),
    onSurface = Color(0xFF191A1F),
    onSurfaceVariant = Color(0xFF626570)
)

private val FastDeskDarkColors = darkColorScheme(
    primary = Color(0xFF83B5FF),
    secondary = Color(0xFFBAD8FF),
    primaryContainer = Color(0xFF183D71), onPrimaryContainer = Color(0xFFDFECFF),
    secondaryContainer = Color(0xFF254266), onSecondaryContainer = Color(0xFFE5F0FE),
    surfaceContainerHigh = Color(0xFF25262B), outline = Color(0xFF869AB8),
    outlineVariant = Color(0x33B6C9E6),
    onPrimary = Color(0xFF092442),
    background = Color(0xFF17181B),
    surface = Color(0xFF17181B),
    surfaceVariant = Color(0xFF292A2F),
    onBackground = Color(0xFFF1F2F4),
    onSurface = Color(0xFFF1F2F4),
    onSurfaceVariant = Color(0xFFAFB0B8)
)

@Suppress("DEPRECATION")
private fun ComponentActivity.applySystemBars(dark: Boolean) {
    if (Build.VERSION.SDK_INT < 35) {
        // Android 15 always draws the app under the system bars. Do the same on earlier versions,
        // so that keyboard, camera and gesture bar are measured in one way.
        WindowCompat.setDecorFitsSystemWindows(window, false)
        window.statusBarColor = android.graphics.Color.TRANSPARENT
        window.navigationBarColor = android.graphics.Color.TRANSPARENT
        if (Build.VERSION.SDK_INT >= 28) window.attributes = window.attributes.apply {
            layoutInDisplayCutoutMode = if (Build.VERSION.SDK_INT >= 30) WindowManager.LayoutParams.LAYOUT_IN_DISPLAY_CUTOUT_MODE_ALWAYS
                else WindowManager.LayoutParams.LAYOUT_IN_DISPLAY_CUTOUT_MODE_SHORT_EDGES
        }
    }
    if (Build.VERSION.SDK_INT >= 29) window.isNavigationBarContrastEnforced = false
    WindowCompat.getInsetsController(window, window.decorView).apply {
        isAppearanceLightStatusBars = !dark
        isAppearanceLightNavigationBars = !dark
    }
}

class MainActivity : ComponentActivity() {
    private data class DeepLink(val uri: String, val kind: FastDeskUriKind)

    private var incomingDeepLink by mutableStateOf<DeepLink?>(null)

    override fun attachBaseContext(base: Context) = super.attachBaseContext(AppLanguage.wrap(base))

    override fun onConfigurationChanged(newConfig: android.content.res.Configuration) {
        super.onConfigurationChanged(newConfig)
        val language = AppLanguage.current(this)
        val locale = if (language == AppLanguage.SYSTEM) newConfig.locales[0]
            else java.util.Locale.forLanguageTag(language.tag)
        java.util.Locale.setDefault(locale)
        if (language != AppLanguage.SYSTEM) {
            val fixed = android.content.res.Configuration(newConfig).apply { setLocale(locale) }
            @Suppress("DEPRECATION")
            resources.updateConfiguration(fixed, resources.displayMetrics)
        }
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        handleIntent(intent)

        setContent {
            val prefs = remember { getSharedPreferences("fastdesk_mobile", Context.MODE_PRIVATE) }
            val scope = rememberCoroutineScope()
            val personal = remember { PersonalDevices(prefs,scope) }
            val stored = remember { runCatching { WorkspaceVault(prefs).load() } }
            if (stored.isFailure) {
                androidx.compose.material3.Text("无法读取安全凭据 / Device credentials unavailable")
                return@setContent
            }
            val secure = stored.getOrThrow()
            var themePref by remember {
                val saved = prefs.getString("theme", ThemePreference.SYSTEM.name)
                mutableStateOf(
                    runCatching { ThemePreference.valueOf(saved ?: "") }
                        .getOrDefault(ThemePreference.SYSTEM)
                )
            }
            var config by remember {
                val rawRv = secure.optString("rendezvous_url", prefs.getString("rendezvous_url", "").orEmpty()).trim()
                val migratedRv = if (
                    rawRv == "https://rv.fastdesk.app" ||
                    rawRv == "https://rv.alex-liang.com" ||
                    rawRv == "https://rv.alex-liang.com/"
                ) "" else rawRv
                val rawRelay = secure.optString("relay_url", prefs.getString("relay_url", "").orEmpty()).trim()
                val migratedRelay = if (
                    rawRelay == "https://relay.alex-liang.com" ||
                    rawRelay == "https://relay.alex-liang.com/"
                ) "" else rawRelay
                mutableStateOf(
                    WorkspaceConfig(
                        passphrase = secure.optString("passphrase", prefs.getString("passphrase", "").orEmpty()),
                        rendezvousUrl = migratedRv,
                        relayUrl = migratedRelay,
                        inviteCode = secure.optString("invite_code", prefs.getString("invite_code", "").orEmpty()),
                        trustToken = secure.optString("trust_token", prefs.getString("trust_token", "").orEmpty()),
                        groupId = secure.optString("device_group_id")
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
            var workspaceDraft by remember { mutableStateOf<WorkspaceConfig?>(null) }
            var namespaceId by remember { mutableStateOf<String?>(null) }
            var activePeer by remember { mutableStateOf<PeerDevice?>(null) }
            var activeTrace by remember { mutableStateOf<ConnectionTrace?>(null) }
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

            var temporaryConfig by remember { mutableStateOf<WorkspaceConfig?>(null) }
            personal.connectGuest = { peer, guest ->
                if (activePeer == null && activeTerminalPeer == null) {
                    temporaryConfig = guest
                    activePeer = peer
                    activeTrace = ConnectionTrace(peer.hostname)
                    activeTunnel = TunnelConnectResp(true,peer_endpoint_id = peer.endpoint_id,link_mode = "guest")
                }
            }
            personal.install = { next, ns ->
                saveConfig(prefs,next)
                workspaceDraft = null
                if (next.groupId != config.groupId) {
                    knownPeers = emptyList()
                    prefs.edit().remove("known_peers_json").apply()
                }
                config = next
                namespaceId = ns
            }
            LaunchedEffect(config.groupId, activePeer, activeTerminalPeer) {
                if (config.groupId.isBlank() || activePeer != null || activeTerminalPeer != null) return@LaunchedEffect
                while (true) {
                    personal.send("refresh",config)
                    kotlinx.coroutines.delay(7000)
                }
            }
            LaunchedEffect(Unit) {
                if (config.passphrase.isNotBlank() && !secure.has("passphrase")) {
                    runCatching { saveConfig(prefs,config) }.onFailure { personal.issue = "Device credentials unavailable" }
                }
            }

            // Offload initial 100k PBKDF2 key derivation off the main UI thread
            LaunchedEffect(Unit) {
                if (incomingDeepLink == null && config.passphrase.isNotBlank() && namespaceId == null) {
                    val pass = config.passphrase
                    val derived = withContext(Dispatchers.IO) {
                        runCatching {
                            NativeCore.json.decodeFromString(
                                DeriveWorkspaceResp.serializer(),
                                NativeCore.deriveWorkspaceJson(pass)
                            ).namespace_id
                        }.getOrNull()
                    }
                    if (config.passphrase == pass && incomingDeepLink == null) {
                        namespaceId = derived
                    }
                }
            }

            LaunchedEffect(incomingDeepLink) {
                val (uri, kind) = incomingDeepLink ?: return@LaunchedEffect
                if (activePeer != null || activeTerminalPeer != null || personal.accept(uri,config) || config.groupId.isNotBlank()) {
                    incomingDeepLink = null
                    return@LaunchedEffect
                }
                if (kind == FastDeskUriKind.RELAY) {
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
                        workspaceDraft = null
                        config = next
                        saveConfig(prefs, next)
                    }
                    incomingDeepLink = null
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
                    workspaceDraft = null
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

            val appUpdates = rememberAppUpdateState(this@MainActivity)
            val colors = if (darkTheme) FastDeskDarkColors else FastDeskLightColors
            val remoteCanvas = activePeer != null || activeTerminalPeer != null
            var streamDarkBars by remember { mutableStateOf(false) }
            SideEffect {
                applySystemBars(darkTheme || activeTerminalPeer != null || (activePeer != null && streamDarkBars))
            }
            CompositionLocalProvider(LocalAppUpdates provides appUpdates) {
            MaterialTheme(colorScheme = colors, shapes = androidx.compose.material3.Shapes(
                small = Corner.small, medium = Corner.medium, large = Corner.medium, extraLarge = Corner.large
            )) {
                if (!remoteCanvas) Box(Modifier.fillMaxSize().background(colors.background))
                if (!remoteCanvas && personal.visible) MyDevicesDialog(personal,config)
                if (!remoteCanvas) personal.asking?.let { row ->
                    key(row.getString("request_id")) { JoinRequestDialog(personal,config,row) }
                }
                if (activePeer != null && activeTunnel != null) {
                    StreamScreen(
                        config = temporaryConfig ?: config,
                        peer = activePeer!!,
                        tunnel = activeTunnel!!,
                        trace = checkNotNull(activeTrace),
                        onDarkBarsChanged = { streamDarkBars = it },
                        onDisconnect = {
                            val sid = activeTunnel!!.session_id
                            temporaryConfig = null
                            activePeer = null
                            activeTunnel = null
                            activeTrace = null
                            streamDarkBars = false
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
                // In landscape, camera cutout or 3-button nav bar can sit on either side of the page.
                } else Box(
                    Modifier
                        .windowInsetsPadding(WindowInsets.displayCutout.only(WindowInsetsSides.Horizontal))
                        .windowInsetsPadding(WindowInsets.navigationBars.only(WindowInsetsSides.Horizontal))
                ) {
                    if (namespaceId != null && workspaceDraft == null) {
                        HomeScreen(
                            personal = personal,
                            config = config,
                            knownPeers = knownPeers,
                            namespaceId = namespaceId!!,
                            themePreference = themePref,
                            onThemeCycle = { cycleTheme() },
                            onEditWorkspace = { if (config.groupId.isBlank()) workspaceDraft = config else personal.visible = true },
                            onPeersDiscovered = { discovered -> mergeKnownPeers(discovered) },
                            onConnectPeer = { peer, tunnel, trace ->
                                activeTrace = trace
                                activePeer = peer
                                activeTunnel = tunnel
                            },
                            onOpenTerminal = { peer, tunnel ->
                                activeTerminalPeer = peer
                                activeTerminalTunnel = tunnel
                            }
                        )
                    } else {
                        OnboardingScreen(
                            personal = personal,
                            config = workspaceDraft ?: config,
                            onConfigChange = { if (workspaceDraft != null) workspaceDraft = it else config = it },
                            onCancel = if (workspaceDraft != null) ({ workspaceDraft = null }) else null,
                            onAddKnownPeer = { peer -> mergeKnownPeer(peer) },
                            themePreference = themePref,
                            onThemeCycle = { cycleTheme() },
                            onJoinWorkspace = { ns ->
                                workspaceDraft?.let { config = it }
                                workspaceDraft = null
                                saveConfig(prefs, config)
                                namespaceId = ns
                            }
                        )
                    }
                }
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
        WorkspaceVault(prefs).save(cfg)
    }
}
