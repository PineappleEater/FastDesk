package com.fastdesk.mobile

import android.content.Context
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.net.wifi.WifiManager
import android.provider.Settings
import android.util.Base64
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.*
import androidx.compose.material3.*
import androidx.compose.material3.pulltorefresh.PullToRefreshBox
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.text.input.VisualTransformation
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Deferred
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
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
    config: WorkspaceConfig,
    knownPeers: List<PeerDevice>,
    namespaceId: String,
    legacyNamespaceId: String?,
    workspaceRevision: Int,
    themePreference: ThemePreference,
    onThemeCycle: () -> Unit,
    onEditWorkspace: () -> Unit,
    onPeersDiscovered: (List<PeerDevice>) -> Unit,
    onConnectPeer: (PeerDevice, TunnelConnectResp, StreamConnectionMode) -> Unit,
    onOpenTerminal: (PeerDevice, TunnelConnectResp) -> Unit
) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val selfDeviceId = remember {
        Settings.Secure.getString(context.contentResolver, Settings.Secure.ANDROID_ID) ?: "android-mobile"
    }
    val latestKnownPeers by rememberUpdatedState(knownPeers)

    val discoveryScope = remember(namespaceId, workspaceRevision) { DiscoveryRefreshState() }
    var lanPeers by remember(discoveryScope) { mutableStateOf(emptyList<PeerDevice>()) }
    var rendezvousPeers by remember(discoveryScope) { mutableStateOf(emptyList<PeerDevice>()) }
    val peers = remember(lanPeers, rendezvousPeers, knownPeers) {
        mergeDiscoveredPeers(lanPeers, rendezvousPeers, knownPeers)
    }
    var previews by remember(discoveryScope) { mutableStateOf<Map<String, Bitmap>>(emptyMap()) }
    var previewingIds by remember(discoveryScope) { mutableStateOf<Set<String>>(emptySet()) }
    val refreshing = discoveryScope.refreshing
    var connectingId by remember(discoveryScope) { mutableStateOf<String?>(null) }
    var wakingIds by remember(discoveryScope) { mutableStateOf<Set<String>>(emptySet()) }
    var wakeMessages by remember(discoveryScope) { mutableStateOf<Map<String, String>>(emptyMap()) }
    var lanFoundCount by remember(discoveryScope) { mutableIntStateOf(0) }
    var errorMsg by remember(discoveryScope) { mutableStateOf<String?>(null) }
    var discoveryError by remember(discoveryScope) { mutableStateOf<String?>(null) }
    var infoMsg by remember(discoveryScope) { mutableStateOf<String?>(null) }
    var showQrDialog by remember { mutableStateOf(false) }
    var physicalScreenPeer by remember(discoveryScope) { mutableStateOf<PeerDevice?>(null) }

    var utilityPeer by remember(discoveryScope) { mutableStateOf<PeerDevice?>(null) }
    var utilityTunnel by remember(discoveryScope) { mutableStateOf<TunnelConnectResp?>(null) }
    var showFilesSheet by remember(discoveryScope) { mutableStateOf(false) }
    var showClipboardSheet by remember(discoveryScope) { mutableStateOf(false) }
    var unlockTargetPeer by remember(discoveryScope) { mutableStateOf<PeerDevice?>(null) }
    var unlocking by remember(discoveryScope) { mutableStateOf(false) }

    fun connect(peer: PeerDevice, mode: StreamConnectionMode) {
        scope.launch {
            connectingId = peer.device_id
            errorMsg = null
            val envJson = NativeCore.json.encodeToString(
                ConnectPeerEnvelopeDto.serializer(),
                ConnectPeerEnvelopeDto.from(peer, config)
            )
            val raw = withContext(Dispatchers.IO) {
                NativeCore.connectPeerWithKdf(config.passphrase, envJson, config.kdfVersion)
            }
            val res = runCatching {
                NativeCore.json.decodeFromString(TunnelConnectResp.serializer(), raw)
            }.getOrNull()
            if (res?.ok == true && discoveryScope.disposed) {
                withContext(Dispatchers.IO) { NativeCore.disconnectPeer(res.session_id) }
            } else if (res?.ok == true) {
                val health = withContext(Dispatchers.IO) {
                    val hRaw = NativeCore.sidecarHealth(res.sidecarBaseUrl(), config.trustToken)
                    runCatching {
                        NativeCore.json.decodeFromString(SidecarHealthResp.serializer(), hRaw)
                    }.getOrNull()
                }
                if (health?.ok == true && health.media_engine.equals("paused", ignoreCase = true)) {
                    withContext(Dispatchers.IO) { NativeCore.disconnectPeer(res.session_id) }
                    connectingId = null
                    errorMsg = "${peer.hostname} 已暂停远程桌面画面服务，当前可使用终端、文件传输与剪贴板。"
                } else {
                    connectingId = null
                    onConnectPeer(peer, res, mode)
                }
            } else {
                connectingId = null
                errorMsg = res?.error ?: "连接失败"
            }
        }
    }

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
                            discoverLanWithMulticastLock(context, config, selfDeviceId, 1600L)
                        }.getOrNull()
                    }
                    val rvDeferred = async(Dispatchers.IO) {
                        runCatching {
                            val raw = NativeCore.rendezvousPeersWithKdf(
                                config.rendezvousUrl,
                                config.inviteCode,
                                config.passphrase,
                                selfDeviceId,
                                config.kdfVersion
                            )
                            NativeCore.json.decodeFromString(PeersResp.serializer(), raw)
                        }.getOrNull()
                    }
                    lanDeferred.await() to rvDeferred.await()
                }
                if (discoveryScope.disposed) return@async

                val lanOk = lanResp?.ok == true
                val rvOk = rvResp?.ok == true
                lanPeers = lanResp?.takeIf { it.ok }?.peers.orEmpty()
                rendezvousPeers = rvResp?.takeIf { it.ok }?.peers.orEmpty()
                val advertisedOnline = (lanPeers + rendezvousPeers)
                    .filter { it.online }
                    .mapTo(hashSetOf(), PeerDevice::discoveryId)
                lanFoundCount = lanPeers.size
                discoveryError = when {
                    !lanOk && !rvOk -> "局域网和云端扫描均失败。检查网络连接后重试。"
                    advertisedOnline.isEmpty() && !rvOk ->
                        "云端扫描失败。检查网络连接或工作区设置后重试。"
                    advertisedOnline.isEmpty() && !lanOk ->
                        "局域网扫描失败。检查手机和桌面端的 Wi-Fi 连接后重试。"
                    else -> null
                }
                val merged = mergeDiscoveredPeers(lanPeers, rendezvousPeers, latestKnownPeers)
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

    DisposableEffect(discoveryScope) {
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

    Scaffold(
        topBar = {
            TopAppBar(
                title = { Text("我的桌面", fontWeight = FontWeight.SemiBold) },
                actions = {
                    IconButton(onClick = { showQrDialog = true }) {
                        Icon(Icons.Outlined.QrCode2, contentDescription = "分享二维码")
                    }
                    IconButton(onClick = onThemeCycle) {
                        Icon(
                            imageVector = when (themePreference) {
                                ThemePreference.LIGHT -> Icons.Outlined.LightMode
                                ThemePreference.DARK -> Icons.Outlined.DarkMode
                                ThemePreference.SYSTEM -> Icons.Outlined.Brightness6
                            },
                            contentDescription = "切换主题"
                        )
                    }
                    IconButton(onClick = { refreshPeers() }, enabled = !refreshing) {
                        Icon(Icons.Outlined.Refresh, contentDescription = "扫描设备")
                    }
                    IconButton(onClick = onEditWorkspace) {
                        Icon(Icons.Outlined.Settings, contentDescription = "工作区设置")
                    }
                }
            )
        }
    ) { padding ->
        val listContent: LazyListScope.() -> Unit = {
            item {
                Surface(
                    shape = RoundedCornerShape(14.dp),
                    tonalElevation = 1.dp,
                    modifier = Modifier.fillMaxWidth()
                ) {
                    Row(
                        modifier = Modifier.padding(horizontal = 14.dp, vertical = 10.dp),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(10.dp)
                    ) {
                        Box(
                            modifier = Modifier
                                .size(8.dp)
                                .clip(CircleShape)
                                .background(Color(0xFF16A34A))
                        )
                        Column(modifier = Modifier.weight(1f)) {
                            Text(
                                "端到端空间 ${namespaceId.take(8)}…${namespaceId.takeLast(6)}",
                                fontFamily = FontFamily.Monospace,
                                fontWeight = FontWeight.SemiBold,
                                fontSize = 13.sp
                            )
                            val discoveryHint = buildString {
                                append("局域网发现")
                                if (lanFoundCount > 0) append(" ($lanFoundCount)")
                                if (config.rendezvousUrl.isNotBlank()) append(" · 自定义发现服务")
                            }
                            Text(
                                discoveryHint,
                                style = MaterialTheme.typography.bodySmall,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                                maxLines = 1
                            )
                        }
                        if (refreshing) {
                            CircularProgressIndicator(modifier = Modifier.size(18.dp), strokeWidth = 2.dp)
                        }
                    }
                }
            }

            if (infoMsg != null) {
                item {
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
                                modifier = Modifier.size(24.dp)
                            ) {
                                Icon(Icons.Outlined.Close, contentDescription = "关闭", modifier = Modifier.size(16.dp))
                            }
                        }
                    }
                }
            }

            if (errorMsg != null) {
                item {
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
                                modifier = Modifier.size(24.dp)
                            ) {
                                Icon(Icons.Outlined.Close, contentDescription = "关闭", modifier = Modifier.size(16.dp))
                            }
                        }
                    }
                }
            }

            if (!refreshing && (peers.none { it.online } || discoveryError != null)) {
                item {
                    Surface(
                        shape = RoundedCornerShape(16.dp),
                        tonalElevation = 1.dp,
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

            items(peers, key = { it.discoveryId }) { peer ->
                val peerKey = peer.discoveryId
                PeerCard(
                    peer = peer,
                    previewBitmap = previews[peer.device_id],
                    connecting = connectingId == peer.device_id,
                    waking = peerKey in wakingIds,
                    wakeMessage = wakeMessages[peerKey],
                    previewing = peer.device_id in previewingIds,
                    busy = connectingId != null,
                    onConnect = { connect(peer, StreamConnectionMode.DEFAULT) },
                    onConnectPhysical = { physicalScreenPeer = peer },
                    onOpenTerminal = {
                        scope.launch {
                            connectingId = peer.device_id
                            errorMsg = null
                            val envJson = NativeCore.json.encodeToString(
                                ConnectPeerEnvelopeDto.serializer(),
                                ConnectPeerEnvelopeDto.from(peer, config)
                            )
                            val raw = withContext(Dispatchers.IO) {
                                NativeCore.connectPeerWithKdf(config.passphrase, envJson, config.kdfVersion)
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
                                        val connRaw = NativeCore.connectPeerWithKdf(activeConfig.passphrase, envJson, activeConfig.kdfVersion)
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
                    onRefreshPreview = {
                        if (peer.device_id in previewingIds) return@PeerCard
                        scope.launch {
                            previewingIds = previewingIds + peer.device_id
                            try {
                                val reused = if (utilityPeer?.device_id == peer.device_id) utilityTunnel else null
                                val envJson = NativeCore.json.encodeToString(
                                    ConnectPeerEnvelopeDto.serializer(),
                                    ConnectPeerEnvelopeDto.from(peer, config)
                                )
                                val bmp = withContext(Dispatchers.IO) {
                                    val tun = reused ?: run {
                                        val connRaw = NativeCore.connectPeerWithKdf(config.passphrase, envJson, config.kdfVersion)
                                        runCatching {
                                            NativeCore.json.decodeFromString(TunnelConnectResp.serializer(), connRaw)
                                        }.getOrNull()?.takeIf { it.ok }
                                    } ?: return@withContext null
                                    try {
                                        val prevRaw = NativeCore.sidecarPreview(
                                            tun.sidecarBaseUrl(),
                                            config.trustToken,
                                            true,
                                            640
                                        )
                                        val prev = runCatching {
                                            NativeCore.json.decodeFromString(PreviewResp.serializer(), prevRaw)
                                        }.getOrNull()
                                        val b64 = prev?.data_base64 ?: return@withContext null
                                        runCatching {
                                            val bytes = Base64.decode(b64, Base64.DEFAULT)
                                            BitmapFactory.decodeByteArray(bytes, 0, bytes.size)
                                        }.getOrNull()
                                    } finally {
                                        if (reused == null) {
                                            NativeCore.disconnectPeer(tun.session_id)
                                        }
                                    }
                                }
                                if (bmp != null) {
                                    previews = previews + (peer.device_id to bmp)
                                }
                            } finally {
                                previewingIds = previewingIds - peer.device_id
                            }
                        }
                    }
                )
            }
        }
        PullToRefreshBox(
            isRefreshing = refreshing,
            onRefresh = { refreshPeers() },
            modifier = Modifier.padding(padding).fillMaxSize()
        ) {
            LazyColumn(
                modifier = Modifier.fillMaxSize().padding(horizontal = 16.dp),
                contentPadding = PaddingValues(vertical = 12.dp),
                verticalArrangement = Arrangement.spacedBy(12.dp),
                content = listContent
            )
        }
    }

    if (showQrDialog) {
        QrGeneratorDialog(config = config, onDismiss = { showQrDialog = false })
    }

    unlockTargetPeer?.let { target ->
        val peerKey = workspaceUnlockKey(namespaceId, legacyNamespaceId, target)
        UnlockDesktopDialog(
            hostName = target.hostname,
            peerKey = peerKey,
            unlocking = unlocking,
            onDismiss = { if (!unlocking) unlockTargetPeer = null },
            onUnlock = { password, rememberLocally ->
                scope.launch {
                    unlocking = true
                    errorMsg = null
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
                            val connRaw = NativeCore.connectPeerWithKdf(config.passphrase, envJson, config.kdfVersion)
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

    physicalScreenPeer?.let { peer ->
        AlertDialog(
            onDismissRequest = { physicalScreenPeer = null },
            title = { Text(stringResource(R.string.mobile_device_connect_physical)) },
            text = { Text(stringResource(R.string.mobile_device_connect_physical_notice, peer.hostname)) },
            confirmButton = {
                TextButton(enabled = connectingId == null, onClick = {
                    physicalScreenPeer = null
                    connect(peer, StreamConnectionMode.PHYSICAL_SCREEN)
                }) { Text(stringResource(R.string.mobile_device_connect_physical_confirm)) }
            },
            dismissButton = {
                TextButton(onClick = { physicalScreenPeer = null }) {
                    Text(stringResource(R.string.mobile_action_cancel))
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

private fun discoverLanWithMulticastLock(
    context: Context,
    config: WorkspaceConfig,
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
        val raw = NativeCore.discoverLanPeersWithKdf(config.passphrase, selfDeviceId, timeoutMs, config.kdfVersion)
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
            prev?.isPaired == true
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
                    "向 Windows 11 / 宿主机发送加密凭据以快速解锁锁屏（约 0.7s 完成）。",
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
                        "仅在本机加密保存（用于一键解锁）",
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
        NativeCore.connectPeerWithKdf(config.passphrase, envJson, config.kdfVersion)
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
    onConnectPhysical: () -> Unit,
    onOpenTerminal: () -> Unit,
    onOpenFiles: () -> Unit,
    onOpenClipboard: () -> Unit,
    onOpenUnlock: () -> Unit,
    onWakeWol: () -> Unit,
    onRefreshPreview: () -> Unit
) {
    Surface(
        shape = RoundedCornerShape(20.dp),
        tonalElevation = 2.dp,
        border = BorderStroke(0.75.dp, MaterialTheme.colorScheme.outlineVariant.copy(alpha = 0.65f)),
        modifier = Modifier.fillMaxWidth()
    ) {
        Column(
            modifier = Modifier.padding(14.dp),
            verticalArrangement = Arrangement.spacedBy(10.dp)
        ) {
            Box(
                modifier = Modifier
                    .fillMaxWidth()
                    .aspectRatio(16f / 10f)
                    .clip(RoundedCornerShape(14.dp))
                    .background(Color(0xFF14161B))
            ) {
                if (previewBitmap != null) {
                    Image(
                        bitmap = previewBitmap.asImageBitmap(),
                        contentDescription = peer.hostname,
                        contentScale = ContentScale.Crop,
                        modifier = Modifier.fillMaxSize()
                    )
                } else {
                    Icon(
                        Icons.Outlined.Computer,
                        contentDescription = null,
                        tint = Color.White.copy(alpha = 0.5f),
                        modifier = Modifier.align(Alignment.Center).size(30.dp)
                    )
                }
            }

            FlowRow(
                horizontalArrangement = Arrangement.spacedBy(6.dp),
                verticalArrangement = Arrangement.spacedBy(4.dp)
            ) {
                val presence = when {
                    !peer.online -> R.string.mobile_device_offline
                    peer.isPaired -> R.string.mobile_device_paired
                    else -> R.string.mobile_device_online
                }
                PeerStatusBadge(
                    label = stringResource(presence),
                    dotColor = if (peer.online) Color(0xFF22C55E) else Color(0xFF6B7280)
                )
            }

            Column {
                Text(
                    peer.hostname,
                    fontWeight = FontWeight.SemiBold,
                    fontSize = 16.sp,
                    maxLines = 2,
                    overflow = TextOverflow.Ellipsis
                )
                Text(
                    "${peer.os} · ${peer.codec_summary.ifBlank { "FastDesk Core / HEVC" }}",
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

            if (peer.online) {
                Button(
                    onClick = onConnect,
                    enabled = !busy,
                    modifier = Modifier.fillMaxWidth().heightIn(min = 48.dp)
                ) {
                    if (connecting) {
                        CircularProgressIndicator(modifier = Modifier.size(16.dp), strokeWidth = 2.dp)
                        Spacer(Modifier.width(8.dp))
                    }
                    Text(stringResource(if (connecting) R.string.mobile_device_connecting else R.string.mobile_device_connect))
                }
                TextButton(
                    onClick = onConnectPhysical,
                    enabled = !busy,
                    modifier = Modifier.fillMaxWidth().heightIn(min = 48.dp)
                ) { Text(stringResource(R.string.mobile_device_connect_physical)) }
            } else if (peer.macAddrs.isNotEmpty()) {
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
                FlowRow(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                    verticalArrangement = Arrangement.spacedBy(4.dp),
                    maxItemsInEachRow = 3
                ) {
                    PeerCardAction(
                        label = stringResource(R.string.mobile_action_terminal),
                        icon = Icons.Outlined.Terminal,
                        enabled = !busy,
                        onClick = onOpenTerminal,
                        emphasized = true
                    )
                    PeerCardAction(
                        label = stringResource(R.string.mobile_action_files),
                        icon = Icons.Outlined.Folder,
                        enabled = !busy,
                        onClick = onOpenFiles
                    )
                    PeerCardAction(
                        label = stringResource(R.string.mobile_action_clipboard),
                        icon = Icons.Outlined.ContentPaste,
                        enabled = !busy,
                        onClick = onOpenClipboard
                    )
                    PeerCardAction(
                        label = stringResource(R.string.mobile_device_unlock),
                        icon = Icons.Outlined.LockOpen,
                        enabled = !busy,
                        onClick = onOpenUnlock
                    )
                    PeerCardAction(
                        label = stringResource(if (previewing) R.string.mobile_device_previewing else R.string.mobile_device_preview),
                        icon = Icons.Outlined.Photo,
                        enabled = !busy && !previewing,
                        onClick = onRefreshPreview,
                        inProgress = previewing
                    )
                }
            }
        }
    }
}

@Composable
private fun PeerStatusBadge(label: String, dotColor: Color) {
    Surface(color = MaterialTheme.colorScheme.surfaceVariant, shape = RoundedCornerShape(999.dp)) {
        Row(
            modifier = Modifier.padding(horizontal = 9.dp, vertical = 4.dp),
            horizontalArrangement = Arrangement.spacedBy(5.dp),
            verticalAlignment = Alignment.CenterVertically
        ) {
            Box(Modifier.size(7.dp).clip(CircleShape).background(dotColor))
            Text(label, fontWeight = FontWeight.SemiBold, style = MaterialTheme.typography.labelSmall)
        }
    }
}

@Composable
private fun PeerCardAction(
    label: String,
    icon: ImageVector,
    enabled: Boolean,
    onClick: () -> Unit,
    emphasized: Boolean = false,
    inProgress: Boolean = false
) {
    val target = Modifier.sizeIn(minWidth = 48.dp, minHeight = 48.dp)
    val padding = PaddingValues(horizontal = 10.dp, vertical = 6.dp)
    val content: @Composable RowScope.() -> Unit = {
        if (inProgress) {
            CircularProgressIndicator(modifier = Modifier.size(16.dp), strokeWidth = 2.dp)
        } else {
            Icon(icon, contentDescription = null, modifier = Modifier.size(16.dp))
        }
        Spacer(Modifier.width(4.dp))
        Text(label, style = MaterialTheme.typography.labelMedium)
    }
    if (emphasized) {
        FilledTonalButton(onClick, target, enabled, contentPadding = padding, content = content)
    } else {
        OutlinedButton(onClick, target, enabled, contentPadding = padding, content = content)
    }
}
