package com.fastdesk.mobile

import android.graphics.Bitmap
import android.graphics.BitmapFactory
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
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun DeviceListScreen(
    config: WorkspaceConfig,
    knownPeers: List<PeerDevice>,
    namespaceId: String,
    themePreference: ThemePreference,
    onThemeCycle: () -> Unit,
    onEditWorkspace: () -> Unit,
    onConnectPeer: (PeerDevice, TunnelConnectResp) -> Unit
) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val selfDeviceId = remember {
        Settings.Secure.getString(context.contentResolver, Settings.Secure.ANDROID_ID) ?: "android-mobile"
    }

    var peers by remember { mutableStateOf<List<PeerDevice>>(knownPeers) }
    var previews by remember { mutableStateOf<Map<String, Bitmap>>(emptyMap()) }
    var previewingIds by remember { mutableStateOf<Set<String>>(emptySet()) }
    var refreshing by remember { mutableStateOf(false) }
    var connectingId by remember { mutableStateOf<String?>(null) }
    var errorMsg by remember { mutableStateOf<String?>(null) }
    var showQrDialog by remember { mutableStateOf(false) }

    var utilityPeer by remember { mutableStateOf<PeerDevice?>(null) }
    var utilityTunnel by remember { mutableStateOf<TunnelConnectResp?>(null) }
    var showFilesSheet by remember { mutableStateOf(false) }
    var showClipboardSheet by remember { mutableStateOf(false) }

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
            if (config.rendezvousUrl.isBlank()) {
                peers = knownPeers
                errorMsg = null
                refreshing = false
                return@launch
            }
            val raw = withContext(Dispatchers.IO) {
                NativeCore.rendezvousPeers(
                    config.rendezvousUrl,
                    config.inviteCode,
                    config.passphrase,
                    selfDeviceId
                )
            }
            val parsed = runCatching {
                NativeCore.json.decodeFromString(PeersResp.serializer(), raw)
            }.getOrNull()
            if (parsed?.ok == true) {
                val existingEps = parsed.peers.map { it.endpoint_id }.toSet()
                peers = parsed.peers + knownPeers.filter { it.endpoint_id !in existingEps }
                errorMsg = null
            } else {
                if (knownPeers.isNotEmpty()) {
                    peers = knownPeers
                }
                errorMsg = parsed?.error ?: "发现设备失败"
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

    LaunchedEffect(namespaceId, knownPeers, config.rendezvousUrl) {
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
                            Text(
                                config.relayUrl.ifBlank { "iroh 默认中继" },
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

            if (errorMsg != null) {
                item {
                    Surface(
                        color = MaterialTheme.colorScheme.errorContainer,
                        shape = RoundedCornerShape(12.dp),
                        modifier = Modifier.fillMaxWidth()
                    ) {
                        Text(
                            errorMsg ?: "",
                            color = MaterialTheme.colorScheme.onErrorContainer,
                            style = MaterialTheme.typography.bodySmall,
                            modifier = Modifier.padding(12.dp)
                        )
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
                                "请确保被控桌面已使用相同密语加入同一房间。",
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

            items(peers, key = { it.device_id }) { peer ->
                PeerCard(
                    peer = peer,
                    previewBitmap = previews[peer.device_id],
                    connecting = connectingId == peer.device_id,
                    previewing = peer.device_id in previewingIds,
                    busy = connectingId != null,
                    onConnect = {
                        scope.launch {
                            connectingId = peer.device_id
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
                                if (health?.ok == true && health.media_ready == false) {
                                    withContext(Dispatchers.IO) {
                                        NativeCore.disconnectPeer(res.session_id)
                                    }
                                    connectingId = null
                                    val hint = if (peer.os.contains("mac", ignoreCase = true)) {
                                        "Sunshine (:47989)"
                                    } else {
                                        "Apollo / Sunshine"
                                    }
                                    errorMsg = "${peer.hostname} 尚未启动桌面画面服务（需安装并运行 $hint），当前仅可使用文件传输与剪贴板。"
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
    previewing: Boolean,
    busy: Boolean,
    onConnect: () -> Unit,
    onOpenFiles: () -> Unit,
    onOpenClipboard: () -> Unit,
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
                            if (peer.online) peer.codec_summary.ifBlank { "HEVC 10-bit 4:4:4" } else "主机离线",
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
                verticalAlignment = Alignment.CenterVertically
            ) {
                Column(modifier = Modifier.weight(1f)) {
                    Text(peer.hostname, fontWeight = FontWeight.SemiBold, fontSize = 16.sp)
                    Text(
                        "${peer.os} · ${peer.codec_summary.ifBlank { "H.264 / HEVC" }}",
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant
                    )
                    if (peer.media_ready == false) {
                        Text(
                            "远端未启用媒体服务（仅支持文件与剪贴板）",
                            style = MaterialTheme.typography.labelSmall,
                            color = Color(0xFFD97706)
                        )
                    }
                }
                Button(
                    onClick = onConnect,
                    enabled = peer.online && !busy
                ) {
                    if (connecting) {
                        CircularProgressIndicator(
                            modifier = Modifier.size(16.dp),
                            strokeWidth = 2.dp,
                            color = MaterialTheme.colorScheme.onPrimary
                        )
                    } else {
                        Text("连接桌面")
                    }
                }
            }

            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.spacedBy(8.dp)
            ) {
                OutlinedButton(
                    onClick = onOpenFiles,
                    enabled = peer.online && !busy,
                    modifier = Modifier.weight(1f),
                    contentPadding = PaddingValues(vertical = 6.dp)
                ) {
                    Icon(Icons.Outlined.Folder, contentDescription = null, modifier = Modifier.size(16.dp))
                    Spacer(Modifier.width(4.dp))
                    Text("文件传输", fontSize = 12.sp)
                }
                OutlinedButton(
                    onClick = onOpenClipboard,
                    enabled = peer.online && !busy,
                    modifier = Modifier.weight(1f),
                    contentPadding = PaddingValues(vertical = 6.dp)
                ) {
                    Icon(Icons.Outlined.ContentPaste, contentDescription = null, modifier = Modifier.size(16.dp))
                    Spacer(Modifier.width(4.dp))
                    Text("剪贴板", fontSize = 12.sp)
                }
                OutlinedButton(
                    onClick = onRefreshPreview,
                    enabled = peer.online && !busy && !previewing,
                    contentPadding = PaddingValues(horizontal = 12.dp, vertical = 6.dp)
                ) {
                    if (previewing) {
                        CircularProgressIndicator(modifier = Modifier.size(14.dp), strokeWidth = 2.dp)
                    } else {
                        Icon(Icons.Outlined.Photo, contentDescription = "刷新预览", modifier = Modifier.size(16.dp))
                    }
                }
            }
        }
    }
}
