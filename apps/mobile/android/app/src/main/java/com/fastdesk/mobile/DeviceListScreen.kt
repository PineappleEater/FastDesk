package com.fastdesk.mobile

import android.content.Context
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.net.wifi.WifiManager
import android.provider.Settings
import android.util.Base64
import androidx.compose.animation.Crossfade
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Image
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsHoveredAsState
import androidx.compose.foundation.interaction.collectIsPressedAsState
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.GridItemSpan
import androidx.compose.foundation.lazy.grid.LazyGridScope
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.items
import androidx.compose.foundation.shape.CircleShape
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
    onConnecting: (Boolean) -> Unit,
    onPeersDiscovered: (List<PeerDevice>) -> Unit,
    onConnectPeer: (PeerDevice, TunnelConnectResp, ConnectionTrace) -> Unit,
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
    var pendingConnection by remember(discoveryScope) { mutableStateOf<ConnectionTrace?>(null) }
    LifecycleResumeEffect(discoveryScope) {
        foreground = true
        onPauseOrDispose {
            foreground = false
            pendingConnection?.backdrop = null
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

    var utilityPeer by remember { mutableStateOf<PeerDevice?>(null) }
    var utilityTunnel by remember { mutableStateOf<TunnelConnectResp?>(null) }
    var showFilesSheet by remember { mutableStateOf(false) }
    var showClipboardSheet by remember { mutableStateOf(false) }
    var unlockTargetPeer by remember { mutableStateOf<PeerDevice?>(null) }
    var toolsFor by remember { mutableStateOf<String?>(null) }
    var unlocking by remember { mutableStateOf(false) }
    var unlockError by remember { mutableStateOf<String?>(null) }

    fun openPeer(peer: PeerDevice, target: PeerTarget) {
        if (connectingId != null || unlocking || !peer.online) return
        connectingId = peer.discoveryId
        val trace = if (target == PeerTarget.DESKTOP) ConnectionTrace(peer.hostname, previews[peer.discoveryId]) else null
        pendingConnection = trace
        errorMsg = null
        scope.launch {
            var pending: TunnelConnectResp? = null
            try {
                val request = NativeCore.json.encodeToString(
                    ConnectPeerEnvelopeDto.serializer(), ConnectPeerEnvelopeDto.from(peer, config)
                )
                val tunnel = withContext(Dispatchers.IO) {
                    val raw = NativeCore.connectPeer(config.passphrase, request)
                    NativeCore.json.decodeFromString(TunnelConnectResp.serializer(), raw)
                        .also { if (it.ok) pending = it }
                }
                if (!tunnel.ok) {
                    errorMsg = tunnel.error ?: context.getString(R.string.open_failed)
                    return@launch
                }
                if (target == PeerTarget.DESKTOP) {
                    trace?.selected(tunnel)
                    val health = withContext(Dispatchers.IO) {
                        val raw = NativeCore.sidecarHealth(tunnel.sidecarBaseUrl(), config.trustToken)
                        runCatching { NativeCore.json.decodeFromString(SidecarHealthResp.serializer(), raw) }.getOrNull()
                    }
                    if (health?.ok == true && health.media_engine.equals("paused", ignoreCase = true)) {
                        errorMsg = context.getString(R.string.mobile_device_video_paused)
                        return@launch
                    }
                }
                if (!foreground || discoveryScope.disposed) return@launch
                when (target) {
                    PeerTarget.DESKTOP -> onConnectPeer(peer, tunnel, checkNotNull(trace))
                    PeerTarget.TERMINAL -> onOpenTerminal(peer, tunnel)
                    PeerTarget.FILES, PeerTarget.CLIPBOARD -> {
                        utilityPeer = peer
                        utilityTunnel = tunnel
                        showFilesSheet = target == PeerTarget.FILES
                        showClipboardSheet = target == PeerTarget.CLIPBOARD
                    }
                }
                pending = null // Ownership transferred to the destination.
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (_: Exception) {
                errorMsg = context.getString(R.string.open_failed)
            } finally {
                connectingId = null
                pendingConnection = null
                pending?.let { unclaimed ->
                    withContext(kotlinx.coroutines.NonCancellable + Dispatchers.IO) {
                        runCatching { NativeCore.disconnectPeer(unclaimed.session_id) }
                    }
                }
            }
        }
    }

    /** Locks, sleeps or restarts a computer without opening its desktop. */
    fun systemAction(peer: PeerDevice, action: String, done: String) {
        if (connectingId != null || unlocking || !peer.online) return
        connectingId = peer.discoveryId
        errorMsg = null
        infoMsg = null
        scope.launch {
            try {
                val result = withContext(Dispatchers.IO) {
                    runCatching {
                        val request = NativeCore.json.encodeToString(
                            ConnectPeerEnvelopeDto.serializer(), ConnectPeerEnvelopeDto.from(peer, config))
                        val tunnel = NativeCore.json.decodeFromString(TunnelConnectResp.serializer(),
                            NativeCore.connectPeer(config.passphrase, request))
                        if (!tunnel.ok) return@runCatching GenericOkResp(ok = false, error = tunnel.error)
                        try {
                            NativeCore.json.decodeFromString(GenericOkResp.serializer(),
                                NativeCore.sidecarSystemAction(tunnel.sidecarBaseUrl(), config.trustToken, action, -1))
                        } finally {
                            NativeCore.disconnectPeer(tunnel.session_id)
                        }
                    }.getOrNull()
                }
                if (result?.ok == true) infoMsg = "${peer.hostname}: $done"
                else errorMsg = result?.error ?: words("没有成功，请重试", "That did not work. Try again.")
            } finally {
                connectingId = null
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
                    !lanOk && !rvOk -> words("局域网和云端扫描均失败。检查网络连接后重试。", "Could not search the local network or online. Check the network and try again.")
                    advertisedOnline.isEmpty() && !rvOk ->
                        words("云端扫描失败。检查网络连接或工作区设置后重试。", "Could not search online. Check the network or workspace settings and try again.")
                    advertisedOnline.isEmpty() && !lanOk ->
                        words("没有完成搜索。检查手机和电脑的 Wi-Fi 后重试。", "Could not search the local network. Check Wi-Fi on both devices and try again.")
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
                            key to words("${check.sentSummary}。电脑可能需要 10–30 秒启动，稍后下拉刷新。", "${check.sentSummary}. It may take 10–30 seconds to start. Pull down to refresh.")
                        )
                    }
                }
                wakeMessages = nextWakeMessages
                wakingIds = wakingIds - checks.keys
                if (onlineHostnames.isNotEmpty()) {
                    infoMsg = words("${onlineHostnames.joinToString("、")} 已上线。", "${onlineHostnames.joinToString(", ")} is online.")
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
    Scaffold(
        containerColor = Color.Transparent,
        contentColor = MaterialTheme.colorScheme.onSurface,
        topBar = {
            val compact = screen.screenWidthDp < 600
            TopAppBar(
                colors = TopAppBarDefaults.topAppBarColors(containerColor = Color.Transparent),
                navigationIcon = { Box(Modifier.padding(start = 16.dp, end = 8.dp)) { BrandTile(30.dp) } },
                title = {
                    Column {
                        Text(stringResource(R.string.home_devices), style = MaterialTheme.typography.titleLarge,
                            fontWeight = FontWeight.SemiBold, maxLines = 1, overflow = TextOverflow.Ellipsis)
                        if (LocalDensity.current.fontScale < 1.5f) {
                            Text(if (refreshing && peers.isEmpty()) stringResource(R.string.device_searching)
                                else stringResource(R.string.mobile_online_count, peers.count { it.online }),
                                style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                        }
                    }
                },
                actions = {
                    if (!compact) {
                        LensButton(onClick = { if (!refreshing) rescan() }) {
                            Icon(Icons.Outlined.Refresh, stringResource(R.string.mobile_scan))
                        }
                    }
                    UpdateAction()
                    LensButton(onClick = { personal.visible = true }) {
                        Icon(Icons.Outlined.Add, stringResource(R.string.home_add_device))
                    }
                }
            )
        }
    ) { padding ->
        BoxWithConstraints(Modifier.padding(padding).fillMaxSize()) {
            val layout = MobileLayout(maxWidth.value.toInt(), maxHeight.value.toInt(),
                peers.singleOrNull()?.online == true, LocalDensity.current.fontScale >= 1.5f)
            val listContent: LazyGridScope.() -> Unit = {
                if (refreshing && peers.isEmpty()) {
                    item(span = { GridItemSpan(maxLineSpan) }) {
                        Spacer(Modifier.height(156.dp))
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
                                    if (discoveryError != null) words("设备扫描遇到问题", "Could not search for devices") else words("没有在线的电脑", "No computers online"),
                                    fontWeight = FontWeight.SemiBold
                                )
                                Text(
                                    discoveryError ?: if (peers.isEmpty()) {
                                        words("在电脑上打开 FastDesk，并加入同一工作区。同一 Wi-Fi 下会自动出现。", "Open FastDesk on your computer and join the same workspace. Computers on the same Wi-Fi are found automatically.")
                                    } else {
                                        words("可以唤醒离线的电脑，或重新扫描。", "Wake an offline computer that supports it, or search again.")
                                    },
                                    style = MaterialTheme.typography.bodySmall,
                                    color = MaterialTheme.colorScheme.onSurfaceVariant
                                )
                                FilledTonalButton(onClick = { refreshPeers() }) {
                                    Text(words("重新扫描", "Search again"))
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
                        peer = peer, maxPreviewHeight = layout.previewHeight, 
                        previewBitmap = previews[peerKey],
                        connecting = connectingId == peer.discoveryId,
                        waking = peerKey in wakingIds,
                        wakeMessage = wakeMessages[peerKey],
                        previewing = (peerKey to previewEpoch) in previewRequests,
                        busy = connectingId != null,
                        onConnect = { openPeer(peer, PeerTarget.DESKTOP) },
                        onOpenTerminal = { openPeer(peer, PeerTarget.TERMINAL) },
                        onOpenFiles = { openPeer(peer, PeerTarget.FILES) },
                        onOpenClipboard = { openPeer(peer, PeerTarget.CLIPBOARD) },
                        onOpenUnlock = {
                            unlockTargetPeer = peer
                        },
                        onMore = { toolsFor = peerKey },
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
                                        val sent = context.getString(R.string.wake_sent)
                                        wakeMessages = wakeMessages + (peerKey to sent)
                                        discoveryScope.pendingWakeChecks[peerKey] = PendingWakeCheck(
                                            hostname = peer.hostname,
                                            sentSummary = sent
                                        )
                                        scheduledFollowUp = true
                                        scheduleWakeCheck()
                                    } else {
                                        wakeMessages = wakeMessages + (
                                            peerKey to words("唤醒请求发送失败。检查 Wi-Fi 连接后再次唤醒。", "Could not send the wake request. Check Wi-Fi and try again.")
                                        )
                                    }
                                } catch (cancelled: CancellationException) {
                                    throw cancelled
                                } catch (_: Exception) {
                                    if (!discoveryScope.disposed) {
                                        wakeMessages = wakeMessages + (peerKey to words("唤醒请求发送失败，请重试。", "Could not send the wake request. Try again."))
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
            }
            PullToRefreshBox(
                isRefreshing = refreshing,
                onRefresh = { rescan() },
                modifier = Modifier.fillMaxSize()
            ) {
                LazyVerticalGrid(
                    columns = GridCells.Fixed(layout.columns),
                    modifier = Modifier.align(Alignment.TopCenter).widthIn(max = layout.contentWidth.dp)
                        .fillMaxSize().padding(horizontal = 16.dp),
                    horizontalArrangement = Arrangement.spacedBy(12.dp),
                    contentPadding = PaddingValues(top = if (layout.short) 2.dp else 12.dp, bottom = HOME_BAR_SPACE),
                    verticalArrangement = Arrangement.spacedBy(12.dp),
                    content = listContent
                )
            }
        }
    }

    toolsFor?.let { id -> peers.firstOrNull { it.discoveryId == id } }?.let { peer ->
        fun leave(action: () -> Unit): () -> Unit = { toolsFor = null; action() }
        PeerTools(peer, previews[peer.discoveryId], onDismiss = { toolsFor = null },
            terminal = leave { openPeer(peer, PeerTarget.TERMINAL) },
            files = leave { openPeer(peer, PeerTarget.FILES) },
            clipboard = leave { openPeer(peer, PeerTarget.CLIPBOARD) },
            unlock = leave { unlockTargetPeer = peer },
            send = { action, done -> leave { systemAction(peer, action, done) }() })
    }

    unlockTargetPeer?.let { target ->
        UnlockDesktopDialog(
            hostName = target.hostname,
            peerKey = target.endpoint_id.ifBlank { target.device_id },
            unlocking = unlocking, error = unlockError,
            onDismiss = { if (!unlocking) { unlockTargetPeer = null; unlockError = null } },
            onUnlock = { password, rememberLocally ->
                if (unlocking) return@UnlockDesktopDialog
                unlocking = true
                unlockError = null
                scope.launch {
                    try {
                        val peerKey = target.endpoint_id.ifBlank { target.device_id }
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
                            } ?: return@withContext UnlockDesktopResp(ok = false, error = words("侧通道连接失败", "Could not connect"))
                            try {
                                val raw = NativeCore.sidecarUnlockDesktop(
                                    tun.sidecarBaseUrl(),
                                    config.trustToken,
                                    password
                                )
                                runCatching {
                                    NativeCore.json.decodeFromString(UnlockDesktopResp.serializer(), raw)
                                }.getOrElse { UnlockDesktopResp(ok = false, error = words("解锁响应解析失败", "Unexpected answer")) }
                            } finally {
                                if (reused == null) {
                                    NativeCore.disconnectPeer(tun.session_id)
                                }
                            }
                        }
                        if (res.ok) {
                            if (rememberLocally) SecurePasswordStore.savePassword(context, peerKey, password)
                            unlockTargetPeer = null
                            infoMsg = "${target.hostname}: " + (res.message?.ifBlank { null } ?: words("正在解锁", "Unlocking"))
                        } else {
                            unlockError = res.error ?: res.message ?: words("解锁失败", "Could not unlock")
                        }
                    } catch (cancelled: kotlinx.coroutines.CancellationException) {
                        throw cancelled
                    } catch (_: Exception) {
                        unlockError = context.getString(R.string.unlock_failed)
                    } finally {
                        unlocking = false
                    }
                }
            }
        )
    }

    val connecting = pendingConnection != null
    LaunchedEffect(connecting) { onConnecting(connecting) }
    pendingConnection?.let { trace ->
        // Shield the device list without introducing a modal window or changing activity focus.
        val entering = remember(trace) {
            androidx.compose.animation.core.MutableTransitionState(false).apply { targetState = true }
        }
        androidx.compose.animation.AnimatedVisibility(
            visibleState = entering, enter = androidx.compose.animation.fadeIn(tween(220))
        ) {
            androidx.compose.material3.Surface(Modifier.fillMaxSize(), color = Color.Transparent) {
                ConnectionTimeline(trace)
            }
        }
    }

    val notice = errorMsg ?: infoMsg
    if (pendingConnection == null && notice != null) {
        val isError = errorMsg != null
        val dismiss = { if (isError) errorMsg = null else infoMsg = null }
        androidx.compose.ui.window.Dialog(
            onDismissRequest = dismiss,
            properties = androidx.compose.ui.window.DialogProperties(
                usePlatformDefaultWidth = false,
                decorFitsSystemWindows = false
            )
        ) {
            Box(
                modifier = Modifier
                    .fillMaxSize()
                    .background(Color.Black.copy(alpha = 0.28f))
                    .clickable(
                        interactionSource = remember { MutableInteractionSource() },
                        indication = null,
                        onClick = dismiss
                    )
                                .statusBarsPadding()
                                .navigationBarsPadding(),
                            contentAlignment = Alignment.Center
                        ) {
                            Column(
                                modifier = Modifier
                                    .displayCutoutPadding()
                                    .padding(horizontal = 32.dp, vertical = 12.dp)
                                    .widthIn(max = 380.dp)
                                    .remoteSurface(Corner.large)
                                    .clickable(
                                        interactionSource = remember { MutableInteractionSource() },
                                        indication = null
                                    ) {}
                                    .verticalScroll(rememberScrollState())
                                    .padding(horizontal = 24.dp, vertical = 20.dp),
                                horizontalAlignment = Alignment.CenterHorizontally,
                                verticalArrangement = Arrangement.spacedBy(12.dp)
                            ) {
                                Icon(
                                    if (isError) Icons.Outlined.WarningAmber else Icons.Outlined.CheckCircle,
                                    contentDescription = null,
                                    tint = if (isError) Color(0xFFF59E0B) else Color(0xFF22C55E),
                                    modifier = Modifier.size(28.dp)
                                )
                                Text(
                                    if (isError) localizeStreamError(notice) else notice,
                                    color = MaterialTheme.colorScheme.onSurface,
                                    style = MaterialTheme.typography.bodyMedium,
                                    textAlign = TextAlign.Center
                                )
                    Button(onClick = dismiss) {
                        Text(words("知道了", "OK"))
                    }
                }
            }
        }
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
    error: String? = null,
    onDismiss: () -> Unit,
    onUnlock: (password: String, rememberLocally: Boolean) -> Unit
) {
    val context = LocalContext.current
    val saved = remember(peerKey) { SecurePasswordStore.getPassword(context, peerKey).orEmpty() }
    var password by remember(peerKey) { mutableStateOf(saved) }
    var rememberPw by remember(peerKey) { mutableStateOf(true) }
    var reveal by remember { mutableStateOf(false) }

    AlertDialog(
        onDismissRequest = onDismiss,
        title = {
            Row(
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(8.dp)
            ) {
                Icon(Icons.Outlined.LockOpen, contentDescription = null)
                Text(words("解锁 $hostName", "Unlock $hostName"))
            }
        },
        text = {
            Column(Modifier.verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(10.dp)) {
                Text(
                    words("通过加密连接发送 Windows 登录密码，解锁电脑。", "Sends the Windows password over the encrypted connection."),
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant
                )
                OutlinedTextField(
                    value = password,
                    onValueChange = { password = it },
                    label = { Text(words("密码或 PIN", "Password or PIN")) },
                    singleLine = true,
                    visualTransformation = if (reveal) VisualTransformation.None else PasswordVisualTransformation(),
                    trailingIcon = {
                        IconButton(onClick = { reveal = !reveal }) {
                            Icon(
                                if (reveal) Icons.Outlined.VisibilityOff else Icons.Outlined.Visibility,
                                contentDescription = words("显示密码", "Show password")
                            )
                        }
                    },
                    modifier = Modifier.fillMaxWidth()
                )
                if (error != null) Text(error, color = MaterialTheme.colorScheme.error,
                    modifier = Modifier.semantics { liveRegion = LiveRegionMode.Polite })
                Row(
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(6.dp)
                ) {
                    Checkbox(
                        checked = rememberPw,
                        onCheckedChange = { rememberPw = it }
                    )
                    Text(
                        words("加密保存在这台设备上，下次自动解锁", "Save encrypted on this device and unlock automatically"),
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
                        Text(words("清除保存的密码", "Remove saved password"), fontSize = 12.sp, color = MaterialTheme.colorScheme.error)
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
                    Text(words("解锁", "Unlock"))
                }
            }
        },
        dismissButton = {
            TextButton(onClick = onDismiss, enabled = !unlocking) {
                Text(words("取消", "Cancel"))
            }
        }
    )
}

private enum class PeerTarget { DESKTOP, TERMINAL, FILES, CLIPBOARD }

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
    onMore: () -> Unit,
    onWakeWol: () -> Unit,
    onRefreshPreview: () -> Unit,
    maxPreviewHeight: Int = 640
) {
    Surface(
        color = Color.Transparent, contentColor = MaterialTheme.colorScheme.onSurface,
        modifier = Modifier.fillMaxWidth()
    ) {
        Column(
            modifier = Modifier.padding(horizontal = 4.dp, vertical = 6.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp)
        ) {
            val routeText = if (peer.online) mobileRouteLabel(peer.link_mode, peer.rtt_ms) else stringResource(R.string.mobile_device_offline)
            BoxWithConstraints(Modifier.fillMaxWidth()) {
                val stackRoute = maxWidth < 340.dp || LocalDensity.current.fontScale >= 1.3f
                Row(horizontalArrangement = Arrangement.spacedBy(10.dp), verticalAlignment = Alignment.CenterVertically) {
                    Icon(if (peer.isMacOs()) Icons.Outlined.LaptopMac else Icons.Outlined.DesktopWindows,
                        null, tint = MaterialTheme.colorScheme.primary, modifier = Modifier.size(24.dp))
                    Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                            OnlineDot(peer.online)
                            Text(peer.hostname, fontWeight = FontWeight.SemiBold, fontSize = 19.sp,
                                maxLines = 2, overflow = TextOverflow.Ellipsis)
                        }
                        Text(if (peer.device_id.startsWith("qr-")) peer.os + " · " + stringResource(R.string.mobile_device_paired) else peer.os,
                            style = MaterialTheme.typography.bodySmall, maxLines = 1,
                            overflow = TextOverflow.Ellipsis, color = MaterialTheme.colorScheme.onSurfaceVariant)
                        if (stackRoute) {
                            Text(routeText, style = MaterialTheme.typography.bodySmall, maxLines = 1,
                                overflow = TextOverflow.Ellipsis, color = MaterialTheme.colorScheme.onSurfaceVariant)
                        }
                    }
                    Column(horizontalAlignment = Alignment.End) {
                        IconButton(onClick = onMore, modifier = Modifier.size(48.dp, 36.dp)) {
                            Icon(Icons.Outlined.MoreHoriz, words("${peer.hostname} 的更多工具", "More tools for ${peer.hostname}"))
                        }
                        if (!stackRoute) {
                            Text(routeText, style = MaterialTheme.typography.bodySmall,
                                color = MaterialTheme.colorScheme.onSurfaceVariant)
                        }
                    }
                }
            }
            if (!peer.online && peer.macAddrs.isNotEmpty()) {
                Text(stringResource(R.string.mobile_device_wake_supported, peer.macAddrs.first()),
                    style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
            } else if (peer.online && peer.media_engine.equals("paused", ignoreCase = true)) {
                Text(stringResource(R.string.mobile_device_video_paused),
                    style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
            }
            if (peer.online) {
                var enlarged by remember { mutableStateOf(false) }
                if (previewBitmap == null) LaunchedEffect(Unit) { enlarged = false }
                if (enlarged && previewBitmap != null) {
                    ScreenshotViewer(previewBitmap, peer.hostname, previewing, onRefreshPreview) { enlarged = false }
                }
                // The last shape is kept, so the card does not jump when the picture arrives.
                val prefs = LocalContext.current.getSharedPreferences("fastdesk_mobile", Context.MODE_PRIVATE)
                val ratioKey = "preview.ratio." + peer.discoveryId
                val aspect = previewBitmap?.let {
                    (it.width.toFloat() / it.height).coerceIn(0.65f, 2.4f)
                } ?: remember(ratioKey) { prefs.getFloat(ratioKey, 16f / 10f).coerceIn(0.65f, 2.4f) }
                LaunchedEffect(previewBitmap) {
                    if (previewBitmap != null) prefs.edit().putFloat(ratioKey, aspect).apply()
                }
                val fit = Modifier.widthIn(max = maxPreviewHeight.dp * aspect)
                Box(
                    modifier = fit.align(Alignment.CenterHorizontally).fillMaxWidth().aspectRatio(aspect)
                        .clip(Corner.medium).background(MaterialTheme.colorScheme.surfaceVariant)
                ) {
                    PreviewTarget(peer, previewBitmap, busy, connecting, previewing, onConnect)
                    if (previewBitmap != null) {
                        IconButton(onClick = { enlarged = true }, modifier = Modifier.align(Alignment.BottomStart)
                            .padding(8.dp).size(48.dp).remoteSurface(CircleShape)) {
                            Icon(Icons.Outlined.OpenInFull, stringResource(R.string.see_image), tint = MaterialTheme.colorScheme.onSurface)
                        }
                    }
                    IconButton(
                        onClick = onRefreshPreview,
                        modifier = Modifier.align(Alignment.BottomEnd).padding(8.dp).size(48.dp)
                            .remoteSurface(CircleShape),
                        enabled = !busy && !previewing
                    ) {
                        if (previewing) {
                            val progressLabel = stringResource(R.string.mobile_device_previewing)
                            CircularProgressIndicator(
                                modifier = Modifier.size(18.dp).semantics {
                                    contentDescription = progressLabel
                                    liveRegion = LiveRegionMode.Polite
                                },
                                strokeWidth = 2.dp
                            )
                        } else {
                            Icon(Icons.Outlined.Refresh, stringResource(R.string.refresh_image), tint = MaterialTheme.colorScheme.onSurface)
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
                PeerActions(peer, busy, onOpenFiles, onOpenTerminal, onOpenClipboard, onOpenUnlock)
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
    previewing: Boolean,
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
            Crossfade(bitmap, animationSpec = tween(300), label = "Preview") { image ->
                Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
                    if (image != null) Image(image.asImageBitmap(), null, Modifier.fillMaxSize(), contentScale = ContentScale.Crop)
                    else Column(Modifier.padding(horizontal = 52.dp), horizontalAlignment = Alignment.CenterHorizontally,
                        verticalArrangement = Arrangement.spacedBy(8.dp)) {
                        Icon(Icons.Outlined.Computer, null, tint = MaterialTheme.colorScheme.onSurfaceVariant)
                        Text(stringResource(if (previewing) R.string.loading_preview else R.string.no_preview),
                            textAlign = TextAlign.Center, maxLines = 2, overflow = TextOverflow.Ellipsis,
                            style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                    }
                }
            }
        }
        if (active) {
            Box(Modifier.fillMaxSize().background(Color.Black.copy(alpha = if (connecting) 0.48f else 0.12f)))
        }
        if (connecting) {
            CircularProgressIndicator(modifier = Modifier.size(24.dp), strokeWidth = 2.dp)
        }
    }
}

@Composable
private fun PeerActions(
    peer: PeerDevice, busy: Boolean,
    onOpenFiles: () -> Unit, onOpenTerminal: () -> Unit,
    onOpenClipboard: () -> Unit, onOpenUnlock: () -> Unit
) {
    val actions = listOfNotNull(
        DeviceAction(R.string.mobile_action_files, Icons.Outlined.Folder, onOpenFiles),
        DeviceAction(R.string.mobile_action_terminal, Icons.Outlined.Terminal, onOpenTerminal),
        DeviceAction(R.string.mobile_action_clipboard, Icons.Outlined.ContentPaste, onOpenClipboard),
        if (peer.isWindows() && !peer.isMacOs()) {
            DeviceAction(R.string.mobile_unlock_short, Icons.Outlined.LockOpen, onOpenUnlock)
        } else null
    )
    BoxWithConstraints(Modifier.fillMaxWidth()) {
        val fs = LocalDensity.current.fontScale
        val stacked = fs >= 1.5f
        val effW = maxWidth.value / fs.coerceAtLeast(1f)
        val columns = when {
            stacked && maxWidth < 270.dp -> 1
            stacked -> 2
            (effW < 260f || maxWidth < 300.dp) && actions.size == 4 -> 2
            fs >= 1.3f && maxWidth < 340.dp && actions.size >= 3 -> 2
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
                            shape = Corner.small,
                            colors = ButtonDefaults.textButtonColors(contentColor = MaterialTheme.colorScheme.onSurface)
                        ) {
                            val label = stringResource(action.label)
                            if (stacked) {
                                Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
                                    Icon(action.icon, null, modifier = Modifier.size(20.dp))
                                    Spacer(Modifier.width(8.dp))
                                    Text(label)
                                }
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
