package com.fastdesk.mobile

import android.content.Context
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.net.wifi.WifiManager
import android.provider.Settings
import android.util.Base64
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Image
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsHoveredAsState
import androidx.compose.foundation.interaction.collectIsPressedAsState
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.GridItemSpan
import androidx.compose.foundation.lazy.grid.LazyGridScope
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.items
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.*
import androidx.compose.material3.*
import androidx.compose.material3.pulltorefresh.PullToRefreshBox
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.blur
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.text.input.VisualTransformation
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Deferred
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.sync.Semaphore
import kotlinx.coroutines.sync.withPermit
import kotlinx.coroutines.ensureActive
import androidx.lifecycle.compose.LifecycleResumeEffect
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import kotlinx.coroutines.async
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import kotlinx.serialization.builtins.ListSerializer
import kotlinx.serialization.builtins.serializer

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun DeviceListScreen(
    personal: PersonalDevices,
    config: WorkspaceConfig,
    knownPeers: List<PeerDevice>,
    namespaceId: String,
    themePreference: ThemePreference,
    onThemeCycle: () -> Unit,
    onEditWorkspace: () -> Unit,
    onPeersDiscovered: (List<PeerDevice>) -> Unit,
    onConnectPeer: (PeerDevice, TunnelConnectResp) -> Unit,
    onOpenTerminal: (PeerDevice, TunnelConnectResp) -> Unit
) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val selfDeviceId = remember {
        Settings.Secure.getString(context.contentResolver, Settings.Secure.ANDROID_ID) ?: "android-mobile"
    }
    val latestKnownPeers by rememberUpdatedState(knownPeers)

    val discoveryKey = Triple(namespaceId, config.rendezvousUrl, config.inviteCode)
    val discoveryScope = remember(discoveryKey, config.passphrase) { DiscoveryRefreshState() }
    var discoveredPeers by remember(discoveryScope) {
        mutableStateOf(mergeDiscoveredPeers(emptyList(), emptyList(), knownPeers))
    }
    val peers = personal.hosts(discoveredPeers,config)
    var previews by remember(discoveryScope) { mutableStateOf<Map<String, Bitmap>>(emptyMap()) }
    var previewRequests by remember(discoveryScope) { mutableStateOf<Set<Pair<String, Int>>>(emptySet()) }
    var foreground by remember { mutableStateOf(false) }
    var previewEpoch by remember { mutableIntStateOf(0) }
    val slots = remember { Semaphore(2) }
    LifecycleResumeEffect(discoveryScope) {
        foreground = true
        onPauseOrDispose {
            foreground = false
            previewEpoch++
            previews = emptyMap()
        }
    }
    val refreshing = discoveryScope.refreshing
    var connectingId by remember { mutableStateOf<String?>(null) }
    var wakingIds by remember(discoveryScope) { mutableStateOf<Set<String>>(emptySet()) }
    var wakeMessages by remember(discoveryScope) { mutableStateOf<Map<String, String>>(emptyMap()) }
    var errorMsg by remember(discoveryScope) { mutableStateOf<String?>(null) }
    var discoveryError by remember(discoveryScope) { mutableStateOf<String?>(null) }
    var infoMsg by remember(discoveryScope) { mutableStateOf<String?>(null) }
    var showQrDialog by remember { mutableStateOf(false) }

    var utilityPeer by remember { mutableStateOf<PeerDevice?>(null) }
    var utilityTunnel by remember { mutableStateOf<TunnelConnectResp?>(null) }
    var showFilesSheet by remember { mutableStateOf(false) }
    var showClipboardSheet by remember { mutableStateOf(false) }
    var unlockTargetPeer by remember { mutableStateOf<PeerDevice?>(null) }
    var unlocking by remember { mutableStateOf(false) }

    fun cleanupUtilityTunnelIfIdle(filesOpen: Boolean, clipOpen: Boolean) {
        if (!filesOpen && !clipOpen) {
            val tun = utilityTunnel
            utilityTunnel = null
            utilityPeer = null
            if (tun != null) {
                scope.launch(Dispatchers.IO) {
                    NativeCore.disconnectPeer(tun.session_id)
                }
            }
        }
    }

    fun refreshPeers(): Deferred<Unit> {
        discoveryScope.task?.takeIf { !it.isCompleted }?.let { return it }
        val task = scope.async(start = CoroutineStart.LAZY) {
            try {
                val (lanResp, rvResp) = coroutineScope {
                    val lanDeferred = async(Dispatchers.IO) {
                        runCatching {
                            discoverLanWithMulticastLock(context, config.passphrase, selfDeviceId, 1600L)
                        }.getOrNull()
                    }
                    val rvDeferred = async(Dispatchers.IO) {
                        runCatching {
                            val raw = NativeCore.rendezvousPeers(
                                config.rendezvousUrl,
                                config.inviteCode,
                                config.passphrase,
                                selfDeviceId
                            )
                            NativeCore.json.decodeFromString(PeersResp.serializer(), raw)
                        }.getOrNull()
                    }
                    lanDeferred.await() to rvDeferred.await()
                }
                if (discoveryScope.disposed) return@async

                val lanOk = lanResp?.ok == true
                val rvOk = rvResp?.ok == true
                val lanPeers = lanResp?.takeIf { it.ok }?.peers.orEmpty()
                val rvPeers = rvResp?.takeIf { it.ok }?.peers.orEmpty()
                val advertisedOnline = (lanPeers + rvPeers)
                    .filter { it.online }
                    .mapTo(hashSetOf(), PeerDevice::discoveryId)
                discoveryError = when {
                    !lanOk && !rvOk -> "局域网和云端扫描均失败。检查网络连接后重试。"
                    advertisedOnline.isEmpty() && !rvOk ->
                        "云端扫描失败。检查网络连接或工作区设置后重试。"
                    advertisedOnline.isEmpty() && !lanOk ->
                        "局域网扫描失败。检查手机和桌面端的 Wi-Fi 连接后重试。"
                    else -> null
                }
                if (!lanOk && !rvOk) {
                    val retainedIds = discoveredPeers.mapTo(hashSetOf(), PeerDevice::discoveryId)
                    val newlyKnown = latestKnownPeers.filter { it.discoveryId !in retainedIds }
                    discoveredPeers = discoveredPeers + mergeDiscoveredPeers(emptyList(), emptyList(), newlyKnown)
                    return@async
                }

                val merged = mergeDiscoveredPeers(lanPeers, rvPeers, latestKnownPeers)
                discoveredPeers = merged
                val online = merged.filter { it.online }.mapTo(hashSetOf(), PeerDevice::discoveryId)
                previews = previews.filterKeys { it in online }
                wakeMessages = wakeMessages - advertisedOnline
                val freshlySeen = merged.filter { it.online && it.discoveryId in advertisedOnline }
                if (freshlySeen.isNotEmpty()) onPeersDiscovered(freshlySeen)
            } finally {
                discoveryScope.refreshing = false
            }
        }
        discoveryScope.task = task
        discoveryScope.refreshing = true
        task.start()
        return task
    }

    fun scheduleWakeCheck() {
        if (discoveryScope.disposed || discoveryScope.pendingWakeChecks.isEmpty()) return
        discoveryScope.wakeCheckJob?.cancel()
        val checkJob = scope.launch(start = CoroutineStart.LAZY) {
            try {
                delay(3500)
                if (discoveryScope.disposed) return@launch
                refreshPeers().await()
                if (discoveryScope.disposed) return@launch
                val checks = discoveryScope.pendingWakeChecks.toMap()
                discoveryScope.pendingWakeChecks.clear()
                if (checks.isEmpty()) return@launch
                val onlineIds = if (discoveryError == null) {
                    peers.filter { it.online }.mapTo(hashSetOf(), PeerDevice::discoveryId)
                } else {
                    emptySet()
                }
                val onlineHostnames = mutableListOf<String>()
                var nextWakeMessages = wakeMessages
                for ((key, check) in checks) {
                    if (key in onlineIds) {
                        onlineHostnames += check.hostname
                        nextWakeMessages = nextWakeMessages - key
                    } else {
                        nextWakeMessages = nextWakeMessages + (
                            key to "${check.sentSummary}。主机可能需要 10–30 秒启动，稍后下拉刷新。"
                        )
                    }
                }
                wakeMessages = nextWakeMessages
                wakingIds = wakingIds - checks.keys
                if (onlineHostnames.isNotEmpty()) {
                    infoMsg = "${onlineHostnames.joinToString("、")} 已上线。"
                }
            } finally {
                if (discoveryScope.wakeCheckJob === coroutineContext[Job]) {
                    discoveryScope.wakeCheckJob = null
                }
            }
        }
        discoveryScope.wakeCheckJob = checkJob
        checkJob.start()
    }

    suspend fun loadPreview(peer: PeerDevice, manual: Boolean, epoch: Int) {
        val id = peer.discoveryId
        val key = id to epoch
        if (!foreground || epoch != previewEpoch || key in previewRequests || connectingId != null) return
        previewRequests = previewRequests + key
        try {
            val image = slots.withPermit {
                if (!foreground || epoch != previewEpoch || connectingId != null) return@withPermit null
                withContext(Dispatchers.IO) {
                    val request = NativeCore.json.encodeToString(
                        ConnectPeerEnvelopeDto.serializer(), ConnectPeerEnvelopeDto.from(peer, config)
                    )
                    val raw = NativeCore.connectPeer(config.passphrase, request)
                    val session = NativeCore.json.decodeFromString(TunnelConnectResp.serializer(), raw)
                    if (!session.ok) return@withContext null
                    try {
                        ensureActive()
                        val payload = NativeCore.sidecarPreview(session.sidecarBaseUrl(), config.trustToken, manual, 960)
                        val response = NativeCore.json.decodeFromString(PreviewResp.serializer(), payload)
                        val text = response.data_base64?.takeIf { response.ok && it.isNotBlank() } ?: return@withContext null
                        val bytes = Base64.decode(text, Base64.DEFAULT)
                        BitmapFactory.decodeByteArray(bytes, 0, bytes.size)
                    } finally {
                        NativeCore.disconnectPeer(session.session_id)
                    }
                }
            }
            if (foreground && epoch == previewEpoch && peers.any { it.discoveryId == id && it.online }) {
                if (image != null) previews = previews + (id to image)
                else if (manual) errorMsg = context.getString(R.string.failed_image)
            }
        } catch (cancel: CancellationException) {
            throw cancel
        } catch (_: Exception) {
            if (manual && foreground && epoch == previewEpoch) errorMsg = context.getString(R.string.failed_image)
        } finally {
            previewRequests = previewRequests - key
        }
    }

    fun rescan() {
        scope.launch {
            refreshPeers().await()
            previewEpoch++
        }
    }

    DisposableEffect(Unit) {
        onDispose {
            val tun = utilityTunnel
            utilityTunnel = null
            utilityPeer = null
            if (tun != null) {
                CoroutineScope(Dispatchers.IO).launch {
                    NativeCore.disconnectPeer(tun.session_id)
                }
            }
        }
    }

    DisposableEffect(discoveryScope) {
        onDispose { discoveryScope.cancelAll() }
    }

    LaunchedEffect(discoveryScope) {
        refreshPeers().await()
    }

    val screen = LocalConfiguration.current
    val singleWide = peers.size == 1 && screen.screenWidthDp >= 720 && LocalDensity.current.fontScale < 1.5f
    val shortWide = singleWide && screen.screenHeightDp < 600
    Scaffold(
        containerColor = Color.Transparent,
        contentColor = MaterialTheme.colorScheme.onSurface,
        topBar = {
            val compact = screen.screenWidthDp < 600
            val themeIcon = when (themePreference) {
                ThemePreference.LIGHT -> Icons.Outlined.LightMode
                ThemePreference.DARK -> Icons.Outlined.DarkMode
                ThemePreference.SYSTEM -> Icons.Outlined.Brightness6
            }
            val actions = listOf(
                DeviceAction(R.string.mobile_share, Icons.Outlined.QrCode2) { personal.visible = true },
                DeviceAction(R.string.mobile_appearance, themeIcon, onThemeCycle),
                DeviceAction(R.string.mobile_settings, Icons.Outlined.Settings, onEditWorkspace)
            )
            TopAppBar(
                colors = TopAppBarDefaults.topAppBarColors(containerColor = Color.Transparent),
                navigationIcon = { Box(Modifier.padding(start = 16.dp, end = 8.dp)) { BrandTile(30.dp) } },
                title = {
                    Text(
                        "FastDesk",
                        style = if (compact) MaterialTheme.typography.titleMedium else MaterialTheme.typography.titleLarge,
                        fontWeight = FontWeight.SemiBold, maxLines = 1, overflow = TextOverflow.Ellipsis
                    )
                },
                actions = {
                    if (shortWide) {
                        LensButton(onClick = { if (!refreshing) rescan() }) {
                            if (refreshing) CircularProgressIndicator(Modifier.size(18.dp), strokeWidth = 2.dp)
                            else Icon(Icons.Outlined.Refresh, stringResource(R.string.mobile_scan))
                        }
                    }
                    UpdateAction()
                    if (compact) {
                        var open by remember { mutableStateOf(false) }
                        LensButton(onClick = { open = true }) {
                            Icon(Icons.Outlined.MoreVert, stringResource(R.string.mobile_shortcuts_more))
                        }
                        DropdownMenu(expanded = open, onDismissRequest = { open = false },
                            shape = RoundedCornerShape(10.dp), containerColor = MaterialTheme.colorScheme.surface) {
                            actions.forEach { action ->
                                DropdownMenuItem(
                                    text = { Text(stringResource(action.label)) },
                                    leadingIcon = { Icon(action.icon, null) },
                                    onClick = {
                                        open = false
                                        action.run()
                                    }
                                )
                            }
                        }
                    } else {
                        actions.forEach { action ->
                            LensButton(onClick = action.run) {
                                Icon(action.icon, stringResource(action.label))
                            }
                        }
                    }
                }
            )
        }
    ) { padding ->
        val listContent: LazyGridScope.() -> Unit = {
            if (!shortWide) item(span = { GridItemSpan(maxLineSpan) }) {
                Row(
                    modifier = Modifier.fillMaxWidth().padding(start = 4.dp),
                    verticalAlignment = Alignment.CenterVertically
                ) {
                    Column(Modifier.weight(1f)) {
                        Text(
                            stringResource(R.string.mobile_devices),
                            style = MaterialTheme.typography.titleLarge, fontWeight = FontWeight.SemiBold
                        )
                        Text(
                            stringResource(R.string.mobile_online_count, peers.count { it.online }),
                            style = MaterialTheme.typography.bodySmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant
                        )
                    }
                    LensButton(onClick = { if (!refreshing) rescan() }) {
                        if (refreshing) {
                            CircularProgressIndicator(modifier = Modifier.size(18.dp), strokeWidth = 2.dp)
                        } else {
                            Icon(Icons.Outlined.Refresh, contentDescription = stringResource(R.string.mobile_scan))
                        }
                    }
                }
            }

            if (infoMsg != null) {
                item(span = { GridItemSpan(maxLineSpan) }) {
                    Surface(
                        color = MaterialTheme.colorScheme.primaryContainer,
                        shape = RoundedCornerShape(12.dp),
                        modifier = Modifier.fillMaxWidth()
                    ) {
                        Row(
                            modifier = Modifier.padding(horizontal = 12.dp, vertical = 10.dp),
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.SpaceBetween
                        ) {
                            Text(
                                infoMsg ?: "",
                                color = MaterialTheme.colorScheme.onPrimaryContainer,
                                style = MaterialTheme.typography.bodySmall,
                                modifier = Modifier.weight(1f)
                            )
                            IconButton(
                                onClick = { infoMsg = null },
                                modifier = Modifier.size(48.dp)
                            ) {
                                Icon(Icons.Outlined.Close, contentDescription = "关闭", modifier = Modifier.size(16.dp))
                            }
                        }
                    }
                }
            }

            if (errorMsg != null) {
                item(span = { GridItemSpan(maxLineSpan) }) {
                    Surface(
                        color = MaterialTheme.colorScheme.errorContainer,
                        shape = RoundedCornerShape(12.dp),
                        modifier = Modifier.fillMaxWidth()
                    ) {
                        Row(
                            modifier = Modifier.padding(horizontal = 12.dp, vertical = 10.dp),
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.SpaceBetween
                        ) {
                            Text(
                                errorMsg ?: "",
                                color = MaterialTheme.colorScheme.onErrorContainer,
                                style = MaterialTheme.typography.bodySmall,
                                modifier = Modifier.weight(1f)
                            )
                            IconButton(
                                onClick = { errorMsg = null },
                                modifier = Modifier.size(48.dp)
                            ) {
                                Icon(Icons.Outlined.Close, contentDescription = "关闭", modifier = Modifier.size(16.dp))
                            }
                        }
                    }
                }
            }

            if (!refreshing && (peers.none { it.online } || discoveryError != null)) {
                item(span = { GridItemSpan(maxLineSpan) }) {
                    Surface(
                        color = Color.Transparent, contentColor = MaterialTheme.colorScheme.onSurface,
                        modifier = Modifier.fillMaxWidth()
                    ) {
                        Column(
                            modifier = Modifier.padding(if (peers.isEmpty()) 28.dp else 16.dp),
                            horizontalAlignment = Alignment.CenterHorizontally,
                            verticalArrangement = Arrangement.spacedBy(8.dp)
                        ) {
                            if (peers.isEmpty()) {
                                Icon(
                                    Icons.Outlined.DesktopWindows,
                                    contentDescription = null,
                                    modifier = Modifier.size(36.dp),
                                    tint = MaterialTheme.colorScheme.onSurfaceVariant
                                )
                            }
                            Text(
                                if (discoveryError != null) "设备扫描遇到问题" else "暂未发现在线桌面",
                                fontWeight = FontWeight.SemiBold
                            )
                            Text(
                                discoveryError ?: if (peers.isEmpty()) {
                                    "请打开桌面端并确认已加入同一工作区。同一 Wi-Fi 下可自动发现。"
                                } else {
                                    "可以唤醒支持网络唤醒的离线桌面，或重新扫描。"
                                },
                                style = MaterialTheme.typography.bodySmall,
                                color = MaterialTheme.colorScheme.onSurfaceVariant
                            )
                            FilledTonalButton(onClick = { refreshPeers() }) {
                                Text("重新扫描")
                            }
                        }
                    }
                }
            }

            items(peers.sortedByDescending { it.online }, key = { it.discoveryId }) { peer ->
                val peerKey = peer.discoveryId
                if (peer.online && foreground && !refreshing) {
                    val epoch = previewEpoch
                    LaunchedEffect(peerKey, epoch, discoveryScope) {
                        delay(250)
                        loadPreview(peer, false, epoch)
                    }
                }
                PeerCard(
                    peer = peer,
                    previewBitmap = previews[peerKey],
                    connecting = connectingId == peer.device_id,
                    waking = peerKey in wakingIds,
                    wakeMessage = wakeMessages[peerKey],
                    previewing = (peerKey to previewEpoch) in previewRequests,
                    busy = connectingId != null,
                    onConnect = {
                        if (connectingId != null) return@PeerCard
                        connectingId = peer.device_id
                        scope.launch {
                            errorMsg = null
                            val envJson = NativeCore.json.encodeToString(
                                ConnectPeerEnvelopeDto.serializer(),
                                ConnectPeerEnvelopeDto.from(peer, config)
                            )
                            val raw = withContext(Dispatchers.IO) {
                                NativeCore.connectPeer(config.passphrase, envJson)
                            }
                            val res = runCatching {
                                NativeCore.json.decodeFromString(TunnelConnectResp.serializer(), raw)
                            }.getOrNull()
                            if (res?.ok == true) {
                                val health = withContext(Dispatchers.IO) {
                                    val hRaw = NativeCore.sidecarHealth(res.sidecarBaseUrl(), config.trustToken)
                                    runCatching {
                                        NativeCore.json.decodeFromString(SidecarHealthResp.serializer(), hRaw)
                                    }.getOrNull()
                                }
                                if (health?.ok == true && health.media_engine.equals("paused", ignoreCase = true)) {
                                    withContext(Dispatchers.IO) {
                                        NativeCore.disconnectPeer(res.session_id)
                                    }
                                    connectingId = null
                                    errorMsg = "${peer.hostname} 已暂停远程桌面画面服务，当前可使用终端、文件传输与剪贴板。"
                                } else {
                                    connectingId = null
                                    onConnectPeer(peer, res)
                                }
                            } else {
                                connectingId = null
                                errorMsg = res?.error ?: "连接失败"
                            }
                        }
                    },
                    onOpenTerminal = {
                        scope.launch {
                            connectingId = peer.device_id
                            errorMsg = null
                            val envJson = NativeCore.json.encodeToString(
                                ConnectPeerEnvelopeDto.serializer(),
                                ConnectPeerEnvelopeDto.from(peer, config)
                            )
                            val raw = withContext(Dispatchers.IO) {
                                NativeCore.connectPeer(config.passphrase, envJson)
                            }
                            val res = runCatching {
                                NativeCore.json.decodeFromString(TunnelConnectResp.serializer(), raw)
                            }.getOrNull()
                            connectingId = null
                            if (res?.ok == true) {
                                onOpenTerminal(peer, res)
                            } else {
                                errorMsg = res?.error ?: "终端侧通道握手失败"
                            }
                        }
                    },
                    onOpenFiles = {
                        scope.launch {
                            connectingId = peer.device_id
                            val tun = ensureUtilityTunnel(config, peer, utilityPeer, utilityTunnel)
                            connectingId = null
                            if (tun != null) {
                                utilityPeer = peer
                                utilityTunnel = tun
                                showFilesSheet = true
                            } else {
                                errorMsg = "文件侧通道握手失败"
                            }
                        }
                    },
                    onOpenClipboard = {
                        scope.launch {
                            connectingId = peer.device_id
                            val tun = ensureUtilityTunnel(config, peer, utilityPeer, utilityTunnel)
                            connectingId = null
                            if (tun != null) {
                                utilityPeer = peer
                                utilityTunnel = tun
                                showClipboardSheet = true
                            } else {
                                errorMsg = "剪贴板侧通道握手失败"
                            }
                        }
                    },
                    onOpenUnlock = {
                        unlockTargetPeer = peer
                    },
                    onWakeWol = {
                        if (peerKey in wakingIds) return@PeerCard
                        wakingIds = wakingIds + peerKey
                        wakeMessages = wakeMessages - peerKey
                        discoveryScope.pendingWakeChecks.remove(peerKey)
                        discoveryScope.wakeCheckJob?.cancel()
                        discoveryScope.wakeCheckJob = null
                        discoveryScope.wakeSendJobs.remove(peerKey)?.cancel()
                        val activeConfig = config
                        val sendJob = scope.launch(start = CoroutineStart.LAZY) {
                            var scheduledFollowUp = false
                            try {
                                val macs = peer.macAddrs.filter { it.isNotBlank() }
                                var localOkCount = 0
                                withContext(Dispatchers.IO) {
                                    for (mac in macs) {
                                        val raw = NativeCore.sendWol(mac, "")
                                        val ok = runCatching {
                                            NativeCore.json.decodeFromString(WolResp.serializer(), raw).ok
                                        }.getOrDefault(false)
                                        if (ok) localOkCount++
                                    }
                                }
                                if (discoveryScope.disposed) return@launch

                                // Also relay WoL through an online peer in the workspace (works even over cellular!)
                                val onlineRelays = peers
                                    .filter { it.online && it.discoveryId != peerKey }
                                    .sortedByDescending { it.link_mode == "lan" }
                                var relayedBy: String? = null
                                if (onlineRelays.isNotEmpty() && macs.isNotEmpty()) {
                                    val macsJson = NativeCore.json.encodeToString(
                                        ListSerializer(String.serializer()),
                                        macs
                                    )
                                    val helper = onlineRelays.first()
                                    val helperOk = withContext(Dispatchers.IO) {
                                        val envJson = NativeCore.json.encodeToString(
                                            ConnectPeerEnvelopeDto.serializer(),
                                            ConnectPeerEnvelopeDto.from(helper, activeConfig)
                                        )
                                        val connRaw = NativeCore.connectPeer(activeConfig.passphrase, envJson)
                                        val tun = runCatching {
                                            NativeCore.json.decodeFromString(TunnelConnectResp.serializer(), connRaw)
                                        }.getOrNull()?.takeIf { it.ok } ?: return@withContext false
                                        try {
                                            val wolRaw = NativeCore.sidecarWol(
                                                tun.sidecarBaseUrl(),
                                                activeConfig.trustToken,
                                                macsJson
                                            )
                                            runCatching {
                                                NativeCore.json.decodeFromString(GenericOkResp.serializer(), wolRaw).ok
                                            }.getOrDefault(false)
                                        } finally {
                                            NativeCore.disconnectPeer(tun.session_id)
                                        }
                                    }
                                    if (helperOk) {
                                        relayedBy = helper.hostname
                                    }
                                }
                                if (discoveryScope.disposed) return@launch

                                if (localOkCount > 0 || relayedBy != null) {
                                    val parts = buildList {
                                        if (localOkCount > 0) add("本机局域网广播 ($localOkCount 个网卡)")
                                        if (relayedBy != null) add("经 $relayedBy 代理转发")
                                    }
                                    val sent = "已发送唤醒请求（${parts.joinToString(" + ")}）"
                                    wakeMessages = wakeMessages + (peerKey to "$sent，正在检查主机是否上线…")
                                    discoveryScope.pendingWakeChecks[peerKey] = PendingWakeCheck(
                                        hostname = peer.hostname,
                                        sentSummary = sent
                                    )
                                    scheduledFollowUp = true
                                    scheduleWakeCheck()
                                } else {
                                    wakeMessages = wakeMessages + (
                                        peerKey to "唤醒请求发送失败。检查 Wi-Fi 连接后再次唤醒。"
                                    )
                                }
                            } catch (cancelled: CancellationException) {
                                throw cancelled
                            } catch (_: Exception) {
                                if (!discoveryScope.disposed) {
                                    wakeMessages = wakeMessages + (peerKey to "唤醒请求发送失败，请重试。")
                                }
                            } finally {
                                if (discoveryScope.wakeSendJobs[peerKey] === coroutineContext[Job]) {
                                    discoveryScope.wakeSendJobs.remove(peerKey)
                                }
                                if (!discoveryScope.disposed) {
                                    if (!scheduledFollowUp) {
                                        wakingIds = wakingIds - peerKey
                                    }
                                    if (discoveryScope.pendingWakeChecks.isNotEmpty() && discoveryScope.wakeCheckJob == null) {
                                        scheduleWakeCheck()
                                    }
                                }
                            }
                        }
                        discoveryScope.wakeSendJobs[peerKey] = sendJob
                        sendJob.start()
                    },
                    onRefreshPreview = { scope.launch { loadPreview(peer, true, previewEpoch) } }
                )
            }
            item(span = { GridItemSpan(if (singleWide) 1 else maxLineSpan) }) {
                Column(Modifier.fillMaxWidth().padding(vertical = 4.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
                    if (!singleWide) {
                        HorizontalDivider()
                        Spacer(Modifier.height(2.dp))
                    }
                    Text(stringResource(R.string.quick_settings), Modifier.padding(start = 4.dp),
                        style = MaterialTheme.typography.titleMedium, fontWeight = FontWeight.SemiBold)
                    HomePreferences()
                }
            }
        }
        PullToRefreshBox(
            isRefreshing = refreshing,
            onRefresh = { rescan() },
            modifier = Modifier.padding(padding).fillMaxSize()
        ) {
            LazyVerticalGrid(
                columns = if (singleWide) GridCells.Fixed(2) else GridCells.Adaptive(if (LocalDensity.current.fontScale >= 1.5f) 480.dp else 332.dp),
                modifier = Modifier.align(Alignment.TopCenter).widthIn(max = 1440.dp)
                    .fillMaxSize().padding(horizontal = 16.dp),
                horizontalArrangement = Arrangement.spacedBy(12.dp),
                contentPadding = PaddingValues(vertical = if (shortWide) 2.dp else 12.dp),
                verticalArrangement = Arrangement.spacedBy(12.dp),
                content = listContent
            )
        }
    }

    if (showQrDialog) {
        QrGeneratorDialog(config = config, onDismiss = { showQrDialog = false })
    }

    unlockTargetPeer?.let { target ->
        UnlockDesktopDialog(
            hostName = target.hostname,
            peerKey = target.endpoint_id.ifBlank { target.device_id },
            unlocking = unlocking,
            onDismiss = { if (!unlocking) unlockTargetPeer = null },
            onUnlock = { password, rememberLocally ->
                scope.launch {
                    unlocking = true
                    errorMsg = null
                    val peerKey = target.endpoint_id.ifBlank { target.device_id }
                    if (rememberLocally) {
                        SecurePasswordStore.savePassword(context, peerKey, password)
                    }
                    val reused = if (utilityPeer?.device_id == target.device_id) utilityTunnel else null
                    val envJson = NativeCore.json.encodeToString(
                        ConnectPeerEnvelopeDto.serializer(),
                        ConnectPeerEnvelopeDto.from(target, config)
                    )
                    val res = withContext(Dispatchers.IO) {
                        val tun = reused ?: run {
                            val connRaw = NativeCore.connectPeer(config.passphrase, envJson)
                            runCatching {
                                NativeCore.json.decodeFromString(TunnelConnectResp.serializer(), connRaw)
                            }.getOrNull()?.takeIf { it.ok }
                        } ?: return@withContext UnlockDesktopResp(ok = false, error = "侧通道连接失败")
                        try {
                            val raw = NativeCore.sidecarUnlockDesktop(
                                tun.sidecarBaseUrl(),
                                config.trustToken,
                                password
                            )
                            runCatching {
                                NativeCore.json.decodeFromString(UnlockDesktopResp.serializer(), raw)
                            }.getOrElse { UnlockDesktopResp(ok = false, error = "解锁响应解析失败") }
                        } finally {
                            if (reused == null) {
                                NativeCore.disconnectPeer(tun.session_id)
                            }
                        }
                    }
                    unlocking = false
                    if (res.ok) {
                        unlockTargetPeer = null
                        infoMsg = "${target.hostname}：${res.message?.ifBlank { "已发送解锁指令" } ?: "已发送解锁指令"}"
                    } else {
                        errorMsg = res.error ?: res.message ?: "解锁失败"
                    }
                }
            }
        )
    }

    if (showFilesSheet && utilityPeer != null && utilityTunnel != null) {
        FileTransferSheet(
            hostName = utilityPeer!!.hostname,
            baseUrl = utilityTunnel!!.sidecarBaseUrl(),
            trustToken = config.trustToken,
            onDismiss = {
                showFilesSheet = false
                cleanupUtilityTunnelIfIdle(filesOpen = false, clipOpen = showClipboardSheet)
            }
        )
    }

    if (showClipboardSheet && utilityPeer != null && utilityTunnel != null) {
        ClipboardSyncSheet(
            hostName = utilityPeer!!.hostname,
            baseUrl = utilityTunnel!!.sidecarBaseUrl(),
            trustToken = config.trustToken,
            onDismiss = {
                showClipboardSheet = false
                cleanupUtilityTunnelIfIdle(filesOpen = showFilesSheet, clipOpen = false)
            }
        )
    }
}

private data class PendingWakeCheck(
    val hostname: String,
    val sentSummary: String
)

private class DiscoveryRefreshState {
    var disposed: Boolean = false
    var task: Deferred<Unit>? = null
    var refreshing by mutableStateOf(false)
    val wakeSendJobs: MutableMap<String, Job> = mutableMapOf()
    val pendingWakeChecks: LinkedHashMap<String, PendingWakeCheck> = linkedMapOf()
    var wakeCheckJob: Job? = null

    fun cancelAll() {
        disposed = true
        task?.cancel()
        task = null
        wakeCheckJob?.cancel()
        wakeCheckJob = null
        wakeSendJobs.values.forEach { it.cancel() }
        wakeSendJobs.clear()
        pendingWakeChecks.clear()
    }
}

private val PeerDevice.discoveryId: String
    get() = endpoint_id.ifBlank { device_id }

private fun discoverLanWithMulticastLock(
    context: Context,
    passphrase: String,
    selfDeviceId: String,
    timeoutMs: Long
): PeersResp? {
    val wifiManager = context.applicationContext.getSystemService(Context.WIFI_SERVICE) as? WifiManager
    val multicastLock = runCatching {
        wifiManager?.createMulticastLock("fastdesk-mdns")?.apply {
            setReferenceCounted(true)
            acquire()
        }
    }.getOrNull()
    return try {
        val raw = NativeCore.discoverLanPeers(passphrase, selfDeviceId, timeoutMs)
        runCatching {
            NativeCore.json.decodeFromString(PeersResp.serializer(), raw)
        }.getOrNull()
    } finally {
        runCatching {
            if (multicastLock?.isHeld == true) {
                multicastLock.release()
            }
        }
    }
}

private fun mergeDiscoveredPeers(
    lanPeers: List<PeerDevice>,
    rvPeers: List<PeerDevice>,
    knownPeers: List<PeerDevice>
): List<PeerDevice> {
    val knownByEp = knownPeers.associateBy { it.discoveryId }
    val rvByEp = rvPeers.associateBy { it.discoveryId }
    val lanByEp = lanPeers.associateBy { it.discoveryId }

    val allKeys = linkedSetOf<String>()
    allKeys.addAll(lanByEp.keys)
    allKeys.addAll(rvByEp.keys)
    allKeys.addAll(knownByEp.keys)

    val merged = allKeys.mapNotNull { key ->
        val lan = lanByEp[key]
        val rv = rvByEp[key]
        val prev = knownByEp[key]
        val base = lan ?: rv ?: prev ?: return@mapNotNull null

        val combinedMacs = linkedSetOf<String>().apply {
            lan?.macAddrs?.filter { it.isNotBlank() }?.let(::addAll)
            rv?.macAddrs?.filter { it.isNotBlank() }?.let(::addAll)
            prev?.macAddrs?.filter { it.isNotBlank() }?.let(::addAll)
        }.toList()

        val combinedAddrs = linkedSetOf<String>().apply {
            lan?.direct_addrs?.filter { it.isNotBlank() }?.let(::addAll)
            rv?.direct_addrs?.filter { it.isNotBlank() }?.let(::addAll)
            if (lan == null && rv == null) {
                prev?.direct_addrs?.filter { it.isNotBlank() }?.let(::addAll)
            }
        }.toList()

        val qrOnlyReachable = lan == null && rv == null &&
            prev != null && prev.device_id.startsWith("qr-")
        val isOnline = (lan?.online == true) || (rv?.online == true) || qrOnlyReachable
        val linkMode = when {
            lan != null && lan.online -> "lan"
            rv != null && rv.online -> rv.link_mode
            qrOnlyReachable -> prev?.link_mode?.ifBlank { "direct" } ?: "direct"
            else -> "offline"
        }

        base.copy(
            direct_addrs = combinedAddrs,
            relay_url = rv?.relay_url?.ifBlank { null }
                ?: lan?.relay_url?.ifBlank { null }
                ?: prev?.relay_url.orEmpty(),
            macAddrs = combinedMacs,
            online = isOnline,
            link_mode = linkMode,
            rtt_ms = lan?.rtt_ms ?: rv?.rtt_ms,
            updated_at = maxOf(lan?.updated_at ?: 0L, rv?.updated_at ?: 0L, prev?.updated_at ?: 0L)
        )
    }

    return merged.sortedWith(
        compareByDescending<PeerDevice> { it.online }
            .thenByDescending { it.link_mode == "lan" }
            .thenBy { it.hostname.lowercase() }
    )
}

@Composable
fun UnlockDesktopDialog(
    hostName: String,
    peerKey: String,
    unlocking: Boolean,
    onDismiss: () -> Unit,
    onUnlock: (password: String, rememberLocally: Boolean) -> Unit
) {
    val context = LocalContext.current
    val saved = remember(peerKey) { SecurePasswordStore.getPassword(context, peerKey).orEmpty() }
    var password by remember(peerKey) { mutableStateOf(saved) }
    var rememberPw by remember(peerKey) { mutableStateOf(saved.isNotEmpty()) }
    var reveal by remember { mutableStateOf(false) }

    AlertDialog(
        onDismissRequest = onDismiss,
        title = {
            Row(
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(8.dp)
            ) {
                Icon(Icons.Outlined.LockOpen, contentDescription = null)
                Text("解锁 $hostName")
            }
        },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
                Text(
                    "通过加密连接发送 Windows 登录密码并解锁桌面。",
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant
                )
                OutlinedTextField(
                    value = password,
                    onValueChange = { password = it },
                    label = { Text("系统登录密码 / PIN") },
                    singleLine = true,
                    visualTransformation = if (reveal) VisualTransformation.None else PasswordVisualTransformation(),
                    trailingIcon = {
                        IconButton(onClick = { reveal = !reveal }) {
                            Icon(
                                if (reveal) Icons.Outlined.VisibilityOff else Icons.Outlined.Visibility,
                                contentDescription = "显示密码"
                            )
                        }
                    },
                    modifier = Modifier.fillMaxWidth()
                )
                Row(
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(6.dp)
                ) {
                    Checkbox(
                        checked = rememberPw,
                        onCheckedChange = { rememberPw = it }
                    )
                    Text(
                        "仅在本机加密保存，用于解锁",
                        style = MaterialTheme.typography.bodySmall
                    )
                }
                if (saved.isNotEmpty()) {
                    TextButton(
                        onClick = {
                            SecurePasswordStore.clearPassword(context, peerKey)
                            password = ""
                            rememberPw = false
                        },
                        contentPadding = PaddingValues(horizontal = 4.dp, vertical = 0.dp)
                    ) {
                        Text("清除已保存的本机密码", fontSize = 12.sp, color = MaterialTheme.colorScheme.error)
                    }
                }
            }
        },
        confirmButton = {
            Button(
                onClick = { onUnlock(password, rememberPw) },
                enabled = password.isNotEmpty() && !unlocking
            ) {
                if (unlocking) {
                    CircularProgressIndicator(
                        modifier = Modifier.size(16.dp),
                        strokeWidth = 2.dp,
                        color = MaterialTheme.colorScheme.onPrimary
                    )
                } else {
                    Text("立即解锁")
                }
            }
        },
        dismissButton = {
            TextButton(onClick = onDismiss, enabled = !unlocking) {
                Text("取消")
            }
        }
    )
}

private suspend fun ensureUtilityTunnel(
    config: WorkspaceConfig,
    peer: PeerDevice,
    currentPeer: PeerDevice?,
    currentTunnel: TunnelConnectResp?
): TunnelConnectResp? {
    if (currentTunnel != null && currentPeer?.device_id == peer.device_id) {
        return currentTunnel
    }
    if (currentTunnel != null) {
        withContext(Dispatchers.IO) {
            NativeCore.disconnectPeer(currentTunnel.session_id)
        }
    }
    val envJson = NativeCore.json.encodeToString(
        ConnectPeerEnvelopeDto.serializer(),
        ConnectPeerEnvelopeDto.from(peer, config)
    )
    val raw = withContext(Dispatchers.IO) {
        NativeCore.connectPeer(config.passphrase, envJson)
    }
    return runCatching {
        NativeCore.json.decodeFromString(TunnelConnectResp.serializer(), raw)
    }.getOrNull()?.takeIf { it.ok }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun PeerCard(
    peer: PeerDevice,
    previewBitmap: Bitmap?,
    connecting: Boolean,
    waking: Boolean,
    wakeMessage: String?,
    previewing: Boolean,
    busy: Boolean,
    onConnect: () -> Unit,
    onOpenTerminal: () -> Unit,
    onOpenFiles: () -> Unit,
    onOpenClipboard: () -> Unit,
    onOpenUnlock: () -> Unit,
    onWakeWol: () -> Unit,
    onRefreshPreview: () -> Unit
) {
    Surface(
        color = Color.Transparent, contentColor = MaterialTheme.colorScheme.onSurface,
        modifier = Modifier.fillMaxWidth()
    ) {
        Column(
            modifier = Modifier.padding(horizontal = 4.dp, vertical = 6.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp)
        ) {
            Row(horizontalArrangement = Arrangement.spacedBy(12.dp),
                verticalAlignment = Alignment.CenterVertically) {
                Box(Modifier.size(28.dp),
                    contentAlignment = Alignment.Center) {
                    Icon(if (peer.isMacOs()) Icons.Outlined.LaptopMac else Icons.Outlined.DesktopWindows,
                        null, tint = MaterialTheme.colorScheme.primary)
                }
                Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
                    Text(
                        peer.hostname,
                        fontWeight = FontWeight.SemiBold,
                        fontSize = 16.sp,
                        maxLines = 2,
                        overflow = TextOverflow.Ellipsis
                    )
                    Text(
                        peer.os,
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant
                    )
                    if (!peer.online && peer.macAddrs.isNotEmpty()) {
                        Text(
                            stringResource(R.string.mobile_device_wake_supported, peer.macAddrs.first()),
                            style = MaterialTheme.typography.labelSmall,
                            fontFamily = FontFamily.Monospace,
                            color = MaterialTheme.colorScheme.primary
                        )
                    } else if (peer.online && peer.media_engine.equals("paused", ignoreCase = true)) {
                        Text(
                            stringResource(R.string.mobile_device_video_paused),
                            style = MaterialTheme.typography.labelSmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant
                        )
                    }
                }
                Column(horizontalAlignment = Alignment.End, verticalArrangement = Arrangement.spacedBy(2.dp)) {
                    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                        Box(Modifier.size(7.dp).clip(CircleShape).background(
                            if (peer.online) Color(0xFF19B365) else MaterialTheme.colorScheme.onSurfaceVariant))
                        Text(stringResource(when {
                            !peer.online -> R.string.mobile_device_offline
                            peer.device_id.startsWith("qr-") -> R.string.mobile_device_paired
                            else -> R.string.mobile_device_online
                        }), style = MaterialTheme.typography.bodySmall)
                    }
                    if (peer.online) Text(mobileRouteLabel(peer.link_mode, peer.rtt_ms),
                        style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                }
            }
            if (peer.online) {
                var enlarged by remember { mutableStateOf(false) }
                if (enlarged && previewBitmap != null) {
                    Dialog(onDismissRequest = { enlarged = false },
                        properties = DialogProperties(usePlatformDefaultWidth = false)) {
                        Box(Modifier.fillMaxSize().background(Color.Black), contentAlignment = Alignment.Center) {
                            Image(previewBitmap.asImageBitmap(), peer.hostname, Modifier.fillMaxSize(), contentScale = ContentScale.Fit)
                            IconButton(onClick = { enlarged = false }, modifier = Modifier.align(Alignment.TopEnd)
                                .systemBarsPadding().padding(12.dp).glass(CircleShape, overVideo = true)) {
                                Icon(Icons.Outlined.Close, stringResource(android.R.string.cancel), tint = Color.White)
                            }
                        }
                    }
                }
                val previewLens = rememberVideoLens(previewBitmap != null)
                val aspect = previewBitmap?.let {
                    (it.width.toFloat() / it.height).coerceIn(0.65f, 2.4f)
                } ?: (16f / 10f)
                val height = LocalConfiguration.current.screenHeightDp
                val fit = if (height < 600) Modifier.widthIn(max = (height - 250).coerceAtLeast(134).dp * aspect)
                    else Modifier
                Box(
                    modifier = fit.align(Alignment.CenterHorizontally).fillMaxWidth().aspectRatio(aspect)
                        .clip(RoundedCornerShape(10.dp)).background(MaterialTheme.colorScheme.surfaceVariant)
                ) {
                    Box(Modifier.fillMaxSize().videoSource(previewLens)) {
                        PreviewTarget(peer, previewBitmap, busy, connecting, onConnect)
                    }
                    if (previewBitmap == null) {
                        Text(stringResource(if (previewing) R.string.loading_preview else R.string.no_preview),
                            modifier = Modifier.align(Alignment.Center).padding(top = 72.dp),
                            style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                    } else {
                        IconButton(onClick = { enlarged = true }, modifier = Modifier.align(Alignment.BottomStart)
                            .padding(8.dp).size(48.dp).videoGlass(previewLens, CircleShape)) {
                            Icon(Icons.Outlined.OpenInFull, stringResource(R.string.see_image), tint = Color.White)
                        }
                    }
                    IconButton(
                        onClick = onRefreshPreview,
                        modifier = Modifier.align(Alignment.BottomEnd).padding(8.dp).size(48.dp)
                            .videoGlass(previewLens, CircleShape),
                        enabled = !busy && !previewing
                    ) {
                        if (previewing) {
                            val progressLabel = stringResource(R.string.mobile_device_previewing)
                            CircularProgressIndicator(
                                modifier = Modifier.size(18.dp).semantics {
                                    contentDescription = progressLabel
                                    liveRegion = LiveRegionMode.Polite
                                },
                                color = Color.White, strokeWidth = 2.dp
                            )
                        } else {
                            Icon(Icons.Outlined.Refresh, stringResource(R.string.refresh_image), tint = Color.White)
                        }
                    }
                }
            }

            if (!peer.online && peer.macAddrs.isNotEmpty()) {
                FilledTonalButton(
                    onClick = onWakeWol,
                    enabled = !waking && !busy,
                    modifier = Modifier.fillMaxWidth().heightIn(min = 48.dp)
                ) {
                    if (waking) {
                        CircularProgressIndicator(modifier = Modifier.size(15.dp), strokeWidth = 2.dp)
                    } else {
                        Icon(Icons.Outlined.PowerSettingsNew, contentDescription = null, modifier = Modifier.size(16.dp))
                    }
                    Spacer(Modifier.width(8.dp))
                    Text(stringResource(if (waking) R.string.mobile_device_waking else R.string.mobile_device_wake))
                }
                if (wakeMessage != null) {
                    Text(
                        wakeMessage,
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                        modifier = Modifier.semantics { liveRegion = LiveRegionMode.Polite }
                    )
                }
            }

            if (peer.online) {
                val actions = listOfNotNull(
                    DeviceAction(R.string.mobile_action_files, Icons.Outlined.Folder, onOpenFiles),
                    DeviceAction(R.string.mobile_action_terminal, Icons.Outlined.Terminal, onOpenTerminal),
                    DeviceAction(R.string.mobile_action_clipboard, Icons.Outlined.ContentPaste, onOpenClipboard),
                    if (peer.isWindows() && !peer.isMacOs()) {
                        DeviceAction(R.string.mobile_unlock_short, Icons.Outlined.LockOpen, onOpenUnlock)
                    } else null
                )
                BoxWithConstraints(Modifier.fillMaxWidth()) {
                    val stacked = LocalDensity.current.fontScale >= 1.5f
                    val columns = when {
                        stacked -> 1
                        maxWidth < 300.dp && actions.size == 4 -> 2
                        else -> actions.size
                    }
                    Column {
                        actions.chunked(columns).forEach { group ->
                            Row(Modifier.fillMaxWidth().padding(vertical = 3.dp),
                                horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                                group.forEach { action ->
                                    TextButton(
                                        onClick = action.run,
                                        enabled = !busy,
                                        modifier = Modifier.weight(1f).sizeIn(minWidth = 48.dp, minHeight = 52.dp),
                                        contentPadding = PaddingValues(4.dp),
                                        shape = RoundedCornerShape(8.dp),
                                        colors = ButtonDefaults.textButtonColors(contentColor = MaterialTheme.colorScheme.onSurface)
                                    ) {
                                        val label = stringResource(action.label)
                                        if (stacked) {
                                            Icon(action.icon, null, modifier = Modifier.size(20.dp))
                                            Spacer(Modifier.width(8.dp))
                                            Text(label)
                                        } else {
                                            Column(
                                                verticalArrangement = Arrangement.spacedBy(4.dp),
                                                horizontalAlignment = Alignment.CenterHorizontally
                                            ) {
                                                Icon(action.icon, null, modifier = Modifier.size(20.dp))
                                                Text(label, style = MaterialTheme.typography.bodySmall, textAlign = TextAlign.Center)
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

private data class DeviceAction(val label: Int, val icon: ImageVector, val run: () -> Unit)

@Composable
private fun PreviewTarget(
    peer: PeerDevice,
    bitmap: Bitmap?,
    busy: Boolean,
    connecting: Boolean,
    onConnect: () -> Unit
) {
    val interaction = remember { MutableInteractionSource() }
    val hovered by interaction.collectIsHoveredAsState()
    val pressed by interaction.collectIsPressedAsState()
    val active = connecting || (!busy && (hovered || pressed))
    val motion = android.animation.ValueAnimator.areAnimatorsEnabled()
    val amount by animateFloatAsState(
        targetValue = if (active && motion) 1f else 0f,
        animationSpec = tween(160),
        label = "Desktop preview"
    )
    val description = stringResource(
        if (connecting) R.string.mobile_device_connecting else R.string.mobile_device_connect
    ) + " " + peer.hostname
    Box(
        modifier = Modifier.fillMaxSize()
            .semantics { contentDescription = description }
            .clickable(
                interactionSource = interaction, indication = null, role = Role.Button,
                enabled = !busy, onClick = onConnect
            ),
        contentAlignment = Alignment.Center
    ) {
        Box(
            modifier = Modifier.fillMaxSize()
                .graphicsLayer { scaleX = 1f + 0.05f * amount; scaleY = scaleX }
                .blur(2.dp * amount),
            contentAlignment = Alignment.Center
        ) {
            if (bitmap != null) {
                Image(
                    bitmap = bitmap.asImageBitmap(), contentDescription = null,
                    contentScale = ContentScale.Crop, modifier = Modifier.fillMaxSize()
                )
            } else {
                Icon(
                    Icons.Outlined.Computer, contentDescription = null,
                    tint = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.size(34.dp)
                )
            }
        }
        if (active) {
            Box(Modifier.fillMaxSize().background(Color.Black.copy(alpha = if (connecting) 0.48f else 0.12f)))
        }
        if (connecting) {
            CircularProgressIndicator(modifier = Modifier.size(24.dp), color = Color.White, strokeWidth = 2.dp)
        }
    }
}
