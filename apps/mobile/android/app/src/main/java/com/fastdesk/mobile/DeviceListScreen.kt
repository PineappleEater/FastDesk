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
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.text.input.VisualTransformation
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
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

    var peers by remember { mutableStateOf<List<PeerDevice>>(knownPeers) }
    var previews by remember { mutableStateOf<Map<String, Bitmap>>(emptyMap()) }
    var previewingIds by remember { mutableStateOf<Set<String>>(emptySet()) }
    var refreshing by remember { mutableStateOf(false) }
    var connectingId by remember { mutableStateOf<String?>(null) }
    var wakingIds by remember { mutableStateOf<Set<String>>(emptySet()) }
    var lanFoundCount by remember { mutableIntStateOf(0) }
    var errorMsg by remember { mutableStateOf<String?>(null) }
    var infoMsg by remember { mutableStateOf<String?>(null) }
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

    fun refreshPeers() {
        scope.launch {
            refreshing = true
            val (lanResp, rvResp) = coroutineScope {
                val lanDeferred = async(Dispatchers.IO) {
                    discoverLanWithMulticastLock(context, config.passphrase, selfDeviceId, 1600L)
                }
                val rvDeferred = async(Dispatchers.IO) {
                    if (config.rendezvousUrl.isBlank()) {
                        null
                    } else {
                        val raw = NativeCore.rendezvousPeers(
                            config.rendezvousUrl,
                            config.inviteCode,
                            config.passphrase,
                            selfDeviceId
                        )
                        runCatching {
                            NativeCore.json.decodeFromString(PeersResp.serializer(), raw)
                        }.getOrNull()
                    }
                }
                lanDeferred.await() to rvDeferred.await()
            }

            val lanPeers = if (lanResp?.ok == true) lanResp.peers else emptyList()
            val rvPeers = if (rvResp?.ok == true) rvResp.peers else emptyList()
            lanFoundCount = lanPeers.size

            val merged = mergeDiscoveredPeers(
                lanPeers = lanPeers,
                rvPeers = rvPeers,
                knownPeers = latestKnownPeers,
                hasRendezvous = config.rendezvousUrl.isNotBlank() && rvResp?.ok == true
            )
            peers = merged

            val freshlySeen = merged.filter { it.online }
            if (freshlySeen.isNotEmpty()) {
                onPeersDiscovered(freshlySeen)
            }

            errorMsg = when {
                merged.any { it.online } -> null
                config.rendezvousUrl.isNotBlank() && rvResp != null && !rvResp.ok -> {
                    rvResp.error ?: "云端发现失败（已同时扫描局域网 mDNS）"
                }
                else -> null
            }
            refreshing = false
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

    LaunchedEffect(namespaceId, config.rendezvousUrl, config.passphrase) {
        refreshPeers()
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
                    IconButton(onClick = { refreshPeers() }) {
                        Icon(Icons.Outlined.Refresh, contentDescription = "刷新")
                    }
                    IconButton(onClick = onEditWorkspace) {
                        Icon(Icons.Outlined.Settings, contentDescription = "工作区设置")
                    }
                }
            )
        }
    ) { padding ->
        LazyColumn(
            modifier = Modifier
                .padding(padding)
                .fillMaxSize()
                .padding(horizontal = 16.dp),
            contentPadding = PaddingValues(vertical = 12.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp)
        ) {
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
                                append("局域网 mDNS")
                                if (lanFoundCount > 0) append(" ($lanFoundCount)")
                                append(" · ")
                                append(config.relayUrl.ifBlank { "无中继 / 默认直连" })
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

            if (peers.isEmpty() && !refreshing) {
                item {
                    Surface(
                        shape = RoundedCornerShape(16.dp),
                        tonalElevation = 1.dp,
                        modifier = Modifier.fillMaxWidth()
                    ) {
                        Column(
                            modifier = Modifier.padding(28.dp),
                            horizontalAlignment = Alignment.CenterHorizontally,
                            verticalArrangement = Arrangement.spacedBy(8.dp)
                        ) {
                            Icon(
                                Icons.Outlined.DesktopWindows,
                                contentDescription = null,
                                modifier = Modifier.size(36.dp),
                                tint = MaterialTheme.colorScheme.onSurfaceVariant
                            )
                            Text("暂未发现同工作区在线桌面", fontWeight = FontWeight.SemiBold)
                            Text(
                                "同局域网 Wi-Fi 设备将通过 mDNS 自动发现，跨网设备需使用相同密语连接同一房间。",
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

            items(peers, key = { it.endpoint_id.ifBlank { it.device_id } }) { peer ->
                PeerCard(
                    peer = peer,
                    previewBitmap = previews[peer.device_id],
                    connecting = connectingId == peer.device_id,
                    waking = peer.device_id in wakingIds,
                    previewing = peer.device_id in previewingIds,
                    busy = connectingId != null,
                    onConnect = {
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
                        if (peer.device_id in wakingIds) return@PeerCard
                        scope.launch {
                            wakingIds = wakingIds + peer.device_id
                            errorMsg = null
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

                                // Also relay WoL through an online peer in the workspace (works even over cellular!)
                                val onlineRelays = peers
                                    .filter { it.online && it.endpoint_id != peer.endpoint_id }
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
                                            ConnectPeerEnvelopeDto.from(helper, config)
                                        )
                                        val connRaw = NativeCore.connectPeer(config.passphrase, envJson)
                                        val tun = runCatching {
                                            NativeCore.json.decodeFromString(TunnelConnectResp.serializer(), connRaw)
                                        }.getOrNull()?.takeIf { it.ok } ?: return@withContext false
                                        try {
                                            val wolRaw = NativeCore.sidecarWol(
                                                tun.sidecarBaseUrl(),
                                                config.trustToken,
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

                                if (localOkCount > 0 || relayedBy != null) {
                                    val parts = buildList {
                                        if (localOkCount > 0) add("本机局域网广播 ($localOkCount 个网卡)")
                                        if (relayedBy != null) add("经 $relayedBy 代理转发")
                                    }
                                    infoMsg = "已向 ${peer.hostname} 发送唤醒魔术包（${parts.joinToString(" + ")}），正在等待主机上线..."
                                    delay(3500)
                                    refreshPeers()
                                } else {
                                    errorMsg = "发送唤醒魔术包失败，请检查 Wi-Fi 连接或网卡 MAC 地址"
                                }
                            } finally {
                                wakingIds = wakingIds - peer.device_id
                            }
                        }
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
                                        val connRaw = NativeCore.connectPeer(config.passphrase, envJson)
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
    knownPeers: List<PeerDevice>,
    hasRendezvous: Boolean
): List<PeerDevice> {
    val knownByEp = knownPeers.associateBy { it.endpoint_id.ifBlank { it.device_id } }
    val rvByEp = rvPeers.associateBy { it.endpoint_id.ifBlank { it.device_id } }
    val lanByEp = lanPeers.associateBy { it.endpoint_id.ifBlank { it.device_id } }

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

        val qrOnlyReachable = !hasRendezvous && lan == null && rv == null &&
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
        NativeCore.connectPeer(config.passphrase, envJson)
    }
    return runCatching {
        NativeCore.json.decodeFromString(TunnelConnectResp.serializer(), raw)
    }.getOrNull()?.takeIf { it.ok }
}

@Composable
private fun PeerCard(
    peer: PeerDevice,
    previewBitmap: Bitmap?,
    connecting: Boolean,
    waking: Boolean,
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
    val badgeColor = when {
        !peer.online -> Color(0xFF6B7280)
        peer.link_mode == "lan" || peer.link_mode == "campus" -> Color(0xFF16A34A)
        peer.link_mode == "relay" -> Color(0xFFD97706)
        else -> Color(0xFF2563EB)
    }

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
                    Column(
                        modifier = Modifier.align(Alignment.Center),
                        horizontalAlignment = Alignment.CenterHorizontally,
                        verticalArrangement = Arrangement.spacedBy(6.dp)
                    ) {
                        Icon(
                            Icons.Outlined.Computer,
                            contentDescription = null,
                            tint = Color.White.copy(alpha = 0.5f),
                            modifier = Modifier.size(30.dp)
                        )
                        Text(
                            if (peer.online) peer.codec_summary.ifBlank { "FastDesk Core · HEVC 10-bit 4:4:4" } else "主机离线",
                            color = Color.White.copy(alpha = 0.55f),
                            fontSize = 11.sp
                        )
                    }
                }

                Row(
                    modifier = Modifier
                        .fillMaxWidth()
                        .padding(10.dp),
                    horizontalArrangement = Arrangement.SpaceBetween
                ) {
                    Surface(
                        color = Color.Black.copy(alpha = 0.55f),
                        shape = RoundedCornerShape(999.dp)
                    ) {
                        Row(
                            modifier = Modifier.padding(horizontal = 9.dp, vertical = 4.dp),
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.spacedBy(5.dp)
                        ) {
                            Box(
                                modifier = Modifier
                                    .size(7.dp)
                                    .clip(CircleShape)
                                    .background(if (peer.online) Color(0xFF22C55E) else Color.Gray)
                            )
                            Text(
                                if (peer.online) "在线" else "离线",
                                color = Color.White,
                                fontSize = 11.sp,
                                fontWeight = FontWeight.SemiBold
                            )
                        }
                    }

                    Surface(
                        color = badgeColor.copy(alpha = 0.9f),
                        shape = RoundedCornerShape(999.dp)
                    ) {
                        Text(
                            peer.linkBadgeText(),
                            color = Color.White,
                            fontSize = 11.sp,
                            fontWeight = FontWeight.SemiBold,
                            modifier = Modifier.padding(horizontal = 9.dp, vertical = 4.dp)
                        )
                    }
                }
            }

            Row(
                modifier = Modifier.fillMaxWidth(),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(8.dp)
            ) {
                Column(modifier = Modifier.weight(1f)) {
                    Text(peer.hostname, fontWeight = FontWeight.SemiBold, fontSize = 16.sp)
                    Text(
                        "${peer.os} · ${peer.codec_summary.ifBlank { "FastDesk Core / HEVC" }}",
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant
                    )
                    if (!peer.online && peer.macAddrs.isNotEmpty()) {
                        Text(
                            "支持网络唤醒 · ${peer.macAddrs.first()}",
                            style = MaterialTheme.typography.labelSmall,
                            fontFamily = FontFamily.Monospace,
                            color = MaterialTheme.colorScheme.primary
                        )
                    } else if (peer.media_engine.equals("paused", ignoreCase = true)) {
                        Text(
                            "桌面画面已暂停（可使用终端、文件与剪贴板）",
                            style = MaterialTheme.typography.labelSmall,
                            color = Color(0xFFD97706)
                        )
                    }
                }

                if (peer.online) {
                    Button(
                        onClick = onConnect,
                        enabled = !busy
                    ) {
                        if (connecting) {
                            CircularProgressIndicator(
                                modifier = Modifier.size(16.dp),
                                strokeWidth = 2.dp,
                                color = MaterialTheme.colorScheme.onPrimary
                            )
                        } else {
                            Text("进入桌面")
                        }
                    }
                } else if (peer.macAddrs.isNotEmpty()) {
                    FilledTonalButton(
                        onClick = onWakeWol,
                        enabled = !waking && !busy
                    ) {
                        if (waking) {
                            CircularProgressIndicator(modifier = Modifier.size(15.dp), strokeWidth = 2.dp)
                        } else {
                            Icon(Icons.Outlined.PowerSettingsNew, contentDescription = null, modifier = Modifier.size(16.dp))
                            Spacer(Modifier.width(4.dp))
                            Text("唤醒 (WOL)")
                        }
                    }
                }
            }

            if (peer.online) {
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.spacedBy(8.dp)
                ) {
                    FilledTonalButton(
                        onClick = onOpenTerminal,
                        enabled = !busy,
                        modifier = Modifier.weight(1f),
                        contentPadding = PaddingValues(horizontal = 8.dp, vertical = 6.dp)
                    ) {
                        Icon(Icons.Outlined.Terminal, contentDescription = null, modifier = Modifier.size(16.dp))
                        Spacer(Modifier.width(4.dp))
                        Text("终端", fontSize = 12.sp)
                    }
                    OutlinedButton(
                        onClick = onOpenFiles,
                        enabled = !busy,
                        modifier = Modifier.weight(1f),
                        contentPadding = PaddingValues(horizontal = 8.dp, vertical = 6.dp)
                    ) {
                        Icon(Icons.Outlined.Folder, contentDescription = null, modifier = Modifier.size(16.dp))
                        Spacer(Modifier.width(4.dp))
                        Text("文件", fontSize = 12.sp)
                    }
                    OutlinedButton(
                        onClick = onOpenClipboard,
                        enabled = !busy,
                        modifier = Modifier.weight(1f),
                        contentPadding = PaddingValues(horizontal = 8.dp, vertical = 6.dp)
                    ) {
                        Icon(Icons.Outlined.ContentPaste, contentDescription = null, modifier = Modifier.size(16.dp))
                        Spacer(Modifier.width(4.dp))
                        Text("剪贴板", fontSize = 12.sp)
                    }
                }

                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.spacedBy(8.dp)
                ) {
                    OutlinedButton(
                        onClick = onOpenUnlock,
                        enabled = !busy,
                        modifier = Modifier.weight(1f),
                        contentPadding = PaddingValues(horizontal = 10.dp, vertical = 6.dp)
                    ) {
                        Icon(Icons.Outlined.LockOpen, contentDescription = null, modifier = Modifier.size(16.dp))
                        Spacer(Modifier.width(4.dp))
                        Text("解锁桌面", fontSize = 12.sp)
                    }
                    OutlinedButton(
                        onClick = onRefreshPreview,
                        enabled = !busy && !previewing,
                        contentPadding = PaddingValues(horizontal = 12.dp, vertical = 6.dp)
                    ) {
                        if (previewing) {
                            CircularProgressIndicator(modifier = Modifier.size(14.dp), strokeWidth = 2.dp)
                        } else {
                            Icon(Icons.Outlined.Photo, contentDescription = "刷新预览", modifier = Modifier.size(16.dp))
                            Spacer(Modifier.width(4.dp))
                            Text("预览", fontSize = 12.sp)
                        }
                    }
                }
            }
        }
    }
}
