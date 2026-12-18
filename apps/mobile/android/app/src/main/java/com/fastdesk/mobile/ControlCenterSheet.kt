package com.fastdesk.mobile

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

@OptIn(ExperimentalMaterial3Api::class, ExperimentalLayoutApi::class)
@Composable
fun ControlCenterSheet(
    hostName: String,
    hostOs: String,
    peerEndpointId: String,
    linkBadge: String,
    engineBadge: String,
    isCoreEngine: Boolean,
    physicalOnly: Boolean,
    sidecarBaseUrl: String,
    trustToken: String,
    options: StreamSessionOptions,
    onOptionsChange: (StreamSessionOptions) -> Unit,
    onSendShortcut: (String) -> Unit,
    onDisconnect: () -> Unit,
    onDismiss: () -> Unit
) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    var dpiOptions by remember { mutableStateOf(listOf(100, 125, 150, 175, 200)) }
    var displaysSnapshot by remember { mutableStateOf<CoreDisplaysSnapshotResp?>(null) }
    var loadingDisplays by remember { mutableStateOf(false) }
    var showUnlockDialog by remember { mutableStateOf(false) }
    var unlocking by remember { mutableStateOf(false) }
    var pendingPowerAction by remember { mutableStateOf<Pair<String, String>?>(null) }
    var notice by remember { mutableStateOf<String?>(null) }

    suspend fun refreshCoreDisplays() {
        loadingDisplays = true
        val raw = withContext(Dispatchers.IO) { NativeCore.coreGetDisplays() }
        val snap = runCatching {
            NativeCore.json.decodeFromString(CoreDisplaysSnapshotResp.serializer(), raw)
        }.getOrNull()
        loadingDisplays = false
        if (snap != null && snap.ok) {
            displaysSnapshot = snap
            if (snap.active) {
                val parsedMode = DisplayModeOption.fromWire(snap.display_mode)
                onOptionsChange(
                    options.copy(
                        displayMode = parsedMode,
                        activeDisplayId = snap.active_display_id.ifBlank { options.activeDisplayId },
                        privacyScreen = snap.privacy_screen,
                        dpiPercent = snap.dpi_percent ?: options.dpiPercent
                    )
                )
            }
        }
    }

    LaunchedEffect(Unit) {
        if (!physicalOnly) refreshCoreDisplays()
        if (!physicalOnly && hostOs.contains("win", ignoreCase = true)) {
            val raw = withContext(Dispatchers.IO) {
                NativeCore.sidecarGetDisplayScale(sidecarBaseUrl, trustToken)
            }
            val parsed = runCatching {
                NativeCore.json.decodeFromString(DisplayScaleResp.serializer(), raw)
            }.getOrNull()
            if (parsed?.ok == true) {
                onOptionsChange(options.copy(dpiPercent = parsed.percent))
                if (parsed.available.isNotEmpty()) {
                    dpiOptions = parsed.available.filter { it in 100..250 }
                }
            }
        }
    }

    val coreActive = isCoreEngine || (displaysSnapshot?.active == true)
    val isMacHost = hostOs.contains("mac", ignoreCase = true) || hostOs.contains("darwin", ignoreCase = true)

    ModalBottomSheet(onDismissRequest = onDismiss) {
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .verticalScroll(rememberScrollState())
                .padding(horizontal = 20.dp)
                .padding(bottom = 28.dp),
            verticalArrangement = Arrangement.spacedBy(16.dp)
        ) {
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.SpaceBetween,
                verticalAlignment = Alignment.CenterVertically
            ) {
                Column(modifier = Modifier.weight(1f)) {
                    Row(
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(6.dp)
                    ) {
                        Text(hostName, fontWeight = FontWeight.SemiBold, fontSize = 17.sp)
                        if (engineBadge.isNotBlank()) {
                            Surface(
                                color = if (coreActive) Color(0xFF2563EB).copy(alpha = 0.16f) else Color(0xFFD97706).copy(alpha = 0.18f),
                                shape = RoundedCornerShape(999.dp)
                            ) {
                                Text(
                                    text = engineBadge,
                                    color = if (coreActive) Color(0xFF2563EB) else Color(0xFFD97706),
                                    fontSize = 11.sp,
                                    fontWeight = FontWeight.SemiBold,
                                    modifier = Modifier.padding(horizontal = 8.dp, vertical = 2.dp)
                                )
                            }
                        }
                    }
                    Text(
                        "$hostOs · $linkBadge",
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant
                    )
                }
                Button(
                    onClick = {
                        onDismiss()
                        onDisconnect()
                    },
                    colors = ButtonDefaults.buttonColors(containerColor = MaterialTheme.colorScheme.error)
                ) {
                    Text("断开连接")
                }
            }

            HorizontalDivider()

            // Display Mode Selector (FastDesk Core native modes)
            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.SpaceBetween,
                    verticalAlignment = Alignment.CenterVertically
                ) {
                    Text("显示模式", fontWeight = FontWeight.SemiBold, fontSize = 14.sp)
                    if (coreActive) {
                        TextButton(
                            onClick = {
                                scope.launch {
                                    val raw = withContext(Dispatchers.IO) { NativeCore.coreForceIdr() }
                                    val res = runCatching {
                                        NativeCore.json.decodeFromString(GenericOkResp.serializer(), raw)
                                    }.getOrNull()
                                    notice = if (res?.ok == true) "已强制刷新关键帧" else (res?.error ?: "刷新关键帧失败")
                                }
                            },
                            contentPadding = PaddingValues(horizontal = 8.dp, vertical = 0.dp)
                        ) {
                            Icon(Icons.Outlined.Refresh, contentDescription = null, modifier = Modifier.size(15.dp))
                            Spacer(Modifier.width(4.dp))
                            Text("刷新画面", fontSize = 12.sp)
                        }
                    }
                }

                FlowRow(
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                    verticalArrangement = Arrangement.spacedBy(6.dp)
                ) {
                    DisplayModeOption.entries.forEach { mode ->
                        val selected = options.displayMode == mode
                        FilterChip(
                            selected = selected,
                            enabled = !physicalOnly,
                            onClick = {
                                val nextPrivacy = mode == DisplayModeOption.SUPER_SCREEN ||
                                    mode == DisplayModeOption.PHYSICAL_PRIVACY
                                onOptionsChange(
                                    options.copy(
                                        displayMode = mode,
                                        privacyScreen = nextPrivacy
                                    )
                                )
                                scope.launch {
                                    if (coreActive) {
                                        val raw = withContext(Dispatchers.IO) {
                                            NativeCore.coreSetDisplay(
                                                mode.wireValue,
                                                options.activeDisplayId,
                                                options.width,
                                                options.height,
                                                options.fps,
                                                options.dpiPercent
                                            )
                                        }
                                        val res = runCatching {
                                            NativeCore.json.decodeFromString(GenericOkResp.serializer(), raw)
                                        }.getOrNull()
                                        if (res?.ok == true) {
                                            notice = "已切换为「${mode.title}」"
                                            delay(350)
                                            refreshCoreDisplays()
                                        } else {
                                            notice = res?.error ?: "切换显示模式失败"
                                        }
                                    } else {
                                        val raw = withContext(Dispatchers.IO) {
                                            NativeCore.sidecarSetPrivacy(sidecarBaseUrl, trustToken, nextPrivacy)
                                        }
                                        val res = runCatching {
                                            NativeCore.json.decodeFromString(GenericOkResp.serializer(), raw)
                                        }.getOrNull()
                                        notice = if (res?.ok == true) {
                                            "已应用「${mode.title}」（兼容模式）"
                                        } else {
                                            res?.error ?: "兼容模式切换失败"
                                        }
                                    }
                                }
                            },
                            label = { Text(mode.title, fontSize = 12.sp) }
                        )
                    }
                }
                Text(
                    options.displayMode.subtitle,
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant
                )
            }

            // Multi-Monitor Switcher & Per-Display Toggle
            val remoteDisplays = displaysSnapshot?.displays.orEmpty()
            if (coreActive && !physicalOnly) {
                Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        horizontalArrangement = Arrangement.SpaceBetween,
                        verticalAlignment = Alignment.CenterVertically
                    ) {
                        Text("多显示器切换与开关", fontWeight = FontWeight.SemiBold, fontSize = 14.sp)
                        IconButton(
                            onClick = { scope.launch { refreshCoreDisplays() } },
                            modifier = Modifier.size(28.dp)
                        ) {
                            if (loadingDisplays) {
                                CircularProgressIndicator(modifier = Modifier.size(14.dp), strokeWidth = 2.dp)
                            } else {
                                Icon(Icons.Outlined.Refresh, contentDescription = "刷新显示器", modifier = Modifier.size(18.dp))
                            }
                        }
                    }

                    if (remoteDisplays.isEmpty()) {
                        Text(
                            "暂无多屏拓扑信息（连接后点击右上刷新获取）",
                            style = MaterialTheme.typography.bodySmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant
                        )
                    } else {
                        remoteDisplays.forEach { disp ->
                            val isActive = disp.id == (displaysSnapshot?.active_display_id?.ifBlank { options.activeDisplayId })
                            Surface(
                                shape = RoundedCornerShape(12.dp),
                                tonalElevation = if (isActive) 3.dp else 1.dp,
                                border = BorderStroke(
                                    width = if (isActive) 1.2.dp else 0.75.dp,
                                    color = if (isActive) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.outlineVariant
                                ),
                                modifier = Modifier
                                    .fillMaxWidth()
                                    .clickable(enabled = disp.enabled) {
                                        onOptionsChange(options.copy(activeDisplayId = disp.id))
                                        scope.launch {
                                            val raw = withContext(Dispatchers.IO) {
                                                NativeCore.coreSetDisplay(
                                                    options.displayMode.wireValue,
                                                    disp.id,
                                                    if (disp.width > 0) disp.width else options.width,
                                                    if (disp.height > 0) disp.height else options.height,
                                                    options.fps,
                                                    options.dpiPercent
                                                )
                                            }
                                            val res = runCatching {
                                                NativeCore.json.decodeFromString(GenericOkResp.serializer(), raw)
                                            }.getOrNull()
                                            if (res?.ok == true) {
                                                notice = "已切换至显示器：${disp.name.ifBlank { disp.id }}"
                                                delay(300)
                                                refreshCoreDisplays()
                                            } else {
                                                notice = res?.error ?: "切换显示器失败"
                                            }
                                        }
                                    }
                            ) {
                                Row(
                                    modifier = Modifier.padding(horizontal = 12.dp, vertical = 10.dp),
                                    verticalAlignment = Alignment.CenterVertically,
                                    horizontalArrangement = Arrangement.spacedBy(10.dp)
                                ) {
                                    Icon(
                                        Icons.Outlined.Monitor,
                                        contentDescription = null,
                                        tint = if (isActive) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.onSurfaceVariant
                                    )
                                    Column(modifier = Modifier.weight(1f)) {
                                        Row(
                                            verticalAlignment = Alignment.CenterVertically,
                                            horizontalArrangement = Arrangement.spacedBy(6.dp)
                                        ) {
                                            Text(
                                                disp.name.ifBlank { disp.id },
                                                fontWeight = FontWeight.Medium,
                                                fontSize = 13.sp,
                                                maxLines = 1
                                            )
                                            if (disp.is_primary) {
                                                Text("主屏", fontSize = 10.sp, color = MaterialTheme.colorScheme.primary)
                                            }
                                            if (disp.is_virtual) {
                                                Text("虚拟", fontSize = 10.sp, color = Color(0xFF059669))
                                            }
                                            if (isActive) {
                                                Text("当前", fontSize = 10.sp, fontWeight = FontWeight.Bold, color = MaterialTheme.colorScheme.primary)
                                            }
                                        }
                                        Text(
                                            "${disp.width}×${disp.height} @ ${disp.fps}Hz",
                                            style = MaterialTheme.typography.bodySmall,
                                            color = MaterialTheme.colorScheme.onSurfaceVariant
                                        )
                                    }
                                    Switch(
                                        checked = disp.enabled,
                                        onCheckedChange = { enable ->
                                            scope.launch {
                                                val raw = withContext(Dispatchers.IO) {
                                                    NativeCore.coreSetDisplayEnabled(disp.id, enable)
                                                }
                                                val res = runCatching {
                                                    NativeCore.json.decodeFromString(GenericOkResp.serializer(), raw)
                                                }.getOrNull()
                                                if (res?.ok == true) {
                                                    notice = "${disp.name.ifBlank { disp.id }} 已${if (enable) "启用" else "关闭"}"
                                                    delay(300)
                                                    refreshCoreDisplays()
                                                } else {
                                                    notice = res?.error ?: "显示器开关失败"
                                                }
                                            }
                                        }
                                    )
                                }
                            }
                        }
                    }
                }
            }

            HorizontalDivider()

            Text("画质预设", fontWeight = FontWeight.SemiBold, fontSize = 14.sp)
            Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
                StreamPreset.entries.forEach { preset ->
                    FilterChip(
                        selected = options.preset == preset,
                        enabled = !physicalOnly,
                        onClick = {
                            val updated = options.copy(
                                preset = preset,
                                fps = preset.fps,
                                chroma444 = preset.chroma444
                            )
                            onOptionsChange(updated)
                            if (coreActive) {
                                scope.launch(Dispatchers.IO) {
                                    NativeCore.coreSetBitrate(updated.bitrateKbps())
                                }
                            }
                        },
                        label = { Text(preset.title) },
                        modifier = Modifier.fillMaxWidth()
                    )
                }
            }

            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.SpaceBetween,
                verticalAlignment = Alignment.CenterVertically
            ) {
                Text("帧率上限")
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    listOf(60, 120).forEach { fpsVal ->
                        FilterChip(
                            selected = options.fps == fpsVal,
                            enabled = !physicalOnly,
                            onClick = { onOptionsChange(options.copy(fps = fpsVal)) },
                            label = { Text("${fpsVal}Hz") }
                        )
                    }
                }
            }

            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.SpaceBetween,
                verticalAlignment = Alignment.CenterVertically
            ) {
                Column(modifier = Modifier.weight(1f)) {
                    Text("HEVC 10-bit 4:4:4 无损文字")
                    Text(
                        if (options.chroma444) "开启真彩 4:4:4 采样" else "标准 4:2:0 省流量采样",
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant
                    )
                }
                Switch(
                    checked = options.chroma444,
                    enabled = !physicalOnly,
                    onCheckedChange = { onOptionsChange(options.copy(chroma444 = it)) }
                )
            }

            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.SpaceBetween,
                verticalAlignment = Alignment.CenterVertically
            ) {
                Column(modifier = Modifier.weight(1f)) {
                    Text("远端隐私屏 (黑屏防窥)")
                    Text(
                        "被控端物理显示器关闭显示",
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant
                    )
                }
                Switch(
                    checked = options.privacyScreen,
                    enabled = !physicalOnly,
                    onCheckedChange = { enabled ->
                        val prev = options.privacyScreen
                        onOptionsChange(options.copy(privacyScreen = enabled))
                        scope.launch {
                            val res = withContext(Dispatchers.IO) {
                                val coreRes = if (coreActive) {
                                    runCatching {
                                        NativeCore.json.decodeFromString(
                                            GenericOkResp.serializer(),
                                            NativeCore.coreSetPrivacy(enabled)
                                        )
                                    }.getOrNull()
                                } else {
                                    null
                                }
                                if (coreRes?.ok == true) {
                                    coreRes
                                } else {
                                    runCatching {
                                        NativeCore.json.decodeFromString(
                                            GenericOkResp.serializer(),
                                            NativeCore.sidecarSetPrivacy(sidecarBaseUrl, trustToken, enabled)
                                        )
                                    }.getOrNull()
                                }
                            }
                            if (res?.ok == true) {
                                notice = if (enabled) "远端隐私屏已开启" else "远端显示器已恢复"
                            } else {
                                onOptionsChange(options.copy(privacyScreen = prev))
                                notice = res?.error ?: "远端隐私屏切换失败"
                            }
                        }
                    }
                )
            }

            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.SpaceBetween,
                verticalAlignment = Alignment.CenterVertically
            ) {
                Text("静音本机播放")
                Switch(
                    checked = options.localAudioMuted,
                    onCheckedChange = { onOptionsChange(options.copy(localAudioMuted = it)) }
                )
            }

            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.SpaceBetween,
                verticalAlignment = Alignment.CenterVertically
            ) {
                Text("静音被控主机扬声器")
                Switch(
                    checked = options.hostAudioMuted,
                    onCheckedChange = { muted ->
                        val prev = options.hostAudioMuted
                        onOptionsChange(options.copy(hostAudioMuted = muted))
                        scope.launch {
                            val raw = withContext(Dispatchers.IO) {
                                NativeCore.sidecarSystemAction(
                                    sidecarBaseUrl,
                                    trustToken,
                                    "mute_host",
                                    if (muted) 1 else 0
                                )
                            }
                            val res = runCatching {
                                NativeCore.json.decodeFromString(GenericOkResp.serializer(), raw)
                            }.getOrNull()
                            if (res?.ok != true) {
                                onOptionsChange(options.copy(hostAudioMuted = prev))
                                notice = res?.error ?: "主机静音设置失败"
                            }
                        }
                    }
                )
            }

            if (!physicalOnly && hostOs.contains("win", ignoreCase = true)) {
                Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    Text("Windows DPI 缩放", fontWeight = FontWeight.SemiBold, fontSize = 14.sp)
                    FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                        dpiOptions.forEach { pct ->
                            FilterChip(
                                selected = options.dpiPercent == pct,
                                onClick = {
                                    val prev = options.dpiPercent
                                    onOptionsChange(options.copy(dpiPercent = pct))
                                    scope.launch {
                                        val raw = withContext(Dispatchers.IO) {
                                            NativeCore.sidecarSetDisplayScale(sidecarBaseUrl, trustToken, pct)
                                        }
                                        val res = runCatching {
                                            NativeCore.json.decodeFromString(DisplayScaleResp.serializer(), raw)
                                        }.getOrNull()
                                        if (res?.ok == true) {
                                            notice = "远端 DPI 已设为 $pct%"
                                        } else {
                                            onOptionsChange(options.copy(dpiPercent = prev))
                                            notice = res?.error ?: "设置远端 DPI 失败"
                                        }
                                    }
                                },
                                label = { Text("$pct%") }
                            )
                        }
                    }
                }
            }

            HorizontalDivider()

            // Peripheral & Interaction card (tablet / Bluetooth keyboard & gesture guide)
            Surface(
                shape = RoundedCornerShape(14.dp),
                tonalElevation = 1.dp,
                border = BorderStroke(0.75.dp, MaterialTheme.colorScheme.outlineVariant),
                modifier = Modifier.fillMaxWidth()
            ) {
                Column(
                    modifier = Modifier.padding(horizontal = 14.dp, vertical = 12.dp),
                    verticalArrangement = Arrangement.spacedBy(10.dp)
                ) {
                    Text("外设与交互（平板 / 蓝牙）", fontWeight = FontWeight.SemiBold, fontSize = 14.sp)

                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        horizontalArrangement = Arrangement.SpaceBetween,
                        verticalAlignment = Alignment.CenterVertically
                    ) {
                        Column(modifier = Modifier.weight(1f)) {
                            Text("Caps Lock 映射为 Esc", fontSize = 14.sp)
                            Text(
                                "适配无独立 Esc 键的平板磁吸或蓝牙键盘",
                                style = MaterialTheme.typography.bodySmall,
                                color = MaterialTheme.colorScheme.onSurfaceVariant
                            )
                        }
                        Switch(
                            checked = options.capsLockAsEsc,
                            onCheckedChange = { onOptionsChange(options.copy(capsLockAsEsc = it)) }
                        )
                    }

                    if (!isMacHost) {
                        Row(
                            modifier = Modifier.fillMaxWidth(),
                            horizontalArrangement = Arrangement.SpaceBetween,
                            verticalAlignment = Alignment.CenterVertically
                        ) {
                            Column(modifier = Modifier.weight(1f)) {
                                Text("Windows 主机 Meta→Ctrl", fontSize = 14.sp)
                                Text(
                                    "外接键盘 ⌘/Meta 快捷键按 Ctrl 发送",
                                    style = MaterialTheme.typography.bodySmall,
                                    color = MaterialTheme.colorScheme.onSurfaceVariant
                                )
                            }
                            Switch(
                                checked = options.swapMetaCtrlOnWindows,
                                onCheckedChange = { onOptionsChange(options.copy(swapMetaCtrlOnWindows = it)) }
                            )
                        }
                    }

                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        horizontalArrangement = Arrangement.SpaceBetween,
                        verticalAlignment = Alignment.CenterVertically
                    ) {
                        Column(modifier = Modifier.weight(1f)) {
                            Text("显示顶部状态栏", fontSize = 14.sp)
                            Text(
                                "默认隐藏保持满屏，可随时展开帧率与延迟胶囊",
                                style = MaterialTheme.typography.bodySmall,
                                color = MaterialTheme.colorScheme.onSurfaceVariant
                            )
                        }
                        Switch(
                            checked = options.showTopHud,
                            onCheckedChange = { onOptionsChange(options.copy(showTopHud = it)) }
                        )
                    }

                    HorizontalDivider(color = MaterialTheme.colorScheme.outlineVariant.copy(alpha = 0.6f))

                    Text(
                        "单击左键 · 长按/双指轻点右键 · 双指滑滚轮 · 双指捏合缩放 · 三指轻点呼出原生键盘",
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                        fontSize = 11.5.sp
                    )
                }
            }

            HorizontalDivider()

            Text("远端解锁与系统快捷操作", fontWeight = FontWeight.SemiBold, fontSize = 14.sp)

            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.spacedBy(8.dp)
            ) {
                FilledTonalButton(
                    onClick = { showUnlockDialog = true },
                    modifier = Modifier.weight(1f),
                    contentPadding = PaddingValues(horizontal = 8.dp, vertical = 8.dp)
                ) {
                    Icon(Icons.Outlined.LockOpen, contentDescription = null, modifier = Modifier.size(16.dp))
                    Spacer(Modifier.width(4.dp))
                    Text("一键解锁", fontSize = 12.sp)
                }
                OutlinedButton(
                    onClick = {
                        onSendShortcut("ctrl_alt_del")
                        onDismiss()
                    },
                    modifier = Modifier.weight(1f),
                    contentPadding = PaddingValues(horizontal = 8.dp, vertical = 8.dp)
                ) {
                    Text("Ctrl+Alt+Del", fontSize = 12.sp)
                }
                OutlinedButton(
                    onClick = {
                        scope.launch {
                            val raw = withContext(Dispatchers.IO) {
                                NativeCore.sidecarSystemAction(sidecarBaseUrl, trustToken, "taskmgr", -1)
                            }
                            val res = runCatching {
                                NativeCore.json.decodeFromString(GenericOkResp.serializer(), raw)
                            }.getOrNull()
                            notice = if (res?.ok == true) "已发送任务管理器指令" else (res?.error ?: "发送指令失败")
                        }
                    },
                    modifier = Modifier.weight(1f),
                    contentPadding = PaddingValues(horizontal = 8.dp, vertical = 8.dp)
                ) {
                    Text("任务管理器", fontSize = 12.sp)
                }
            }

            FlowRow(
                horizontalArrangement = Arrangement.spacedBy(8.dp),
                verticalArrangement = Arrangement.spacedBy(4.dp)
            ) {
                if (!isMacHost) {
                    AssistChip(
                        onClick = {
                            onSendShortcut("win_d")
                            onDismiss()
                        },
                        label = { Text("Win+D 显示桌面", fontSize = 12.sp) }
                    )
                }
                AssistChip(
                    onClick = {
                        onSendShortcut("alt_tab")
                        onDismiss()
                    },
                    label = { Text(if (isMacHost) "⌘+Tab 切换窗口" else "Alt+Tab 切换窗口", fontSize = 12.sp) }
                )
                AssistChip(
                    onClick = {
                        onSendShortcut("cmd_palette")
                        onDismiss()
                    },
                    label = { Text(if (isMacHost) "⌘+Shift+P" else "Ctrl+Shift+P", fontSize = 12.sp) }
                )
            }

            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.spacedBy(8.dp)
            ) {
                OutlinedButton(
                    onClick = {
                        scope.launch {
                            val raw = withContext(Dispatchers.IO) {
                                NativeCore.sidecarSystemAction(sidecarBaseUrl, trustToken, "lock", -1)
                            }
                            val res = runCatching {
                                NativeCore.json.decodeFromString(GenericOkResp.serializer(), raw)
                            }.getOrNull()
                            notice = if (res?.ok == true) "远端已锁屏" else (res?.error ?: "锁屏指令失败")
                        }
                    },
                    modifier = Modifier.weight(1f),
                    contentPadding = PaddingValues(horizontal = 8.dp, vertical = 8.dp)
                ) {
                    Icon(Icons.Outlined.Lock, contentDescription = null, modifier = Modifier.size(15.dp))
                    Spacer(Modifier.width(4.dp))
                    Text("锁屏", fontSize = 12.sp)
                }
                OutlinedButton(
                    onClick = { pendingPowerAction = "sleep" to "睡眠" },
                    modifier = Modifier.weight(1f),
                    contentPadding = PaddingValues(horizontal = 8.dp, vertical = 8.dp)
                ) {
                    Icon(Icons.Outlined.Bedtime, contentDescription = null, modifier = Modifier.size(15.dp))
                    Spacer(Modifier.width(4.dp))
                    Text("睡眠", fontSize = 12.sp)
                }
                OutlinedButton(
                    onClick = { pendingPowerAction = "reboot" to "重启" },
                    modifier = Modifier.weight(1f),
                    colors = ButtonDefaults.outlinedButtonColors(contentColor = MaterialTheme.colorScheme.error),
                    contentPadding = PaddingValues(horizontal = 8.dp, vertical = 8.dp)
                ) {
                    Icon(Icons.Outlined.RestartAlt, contentDescription = null, modifier = Modifier.size(15.dp))
                    Spacer(Modifier.width(4.dp))
                    Text("重启", fontSize = 12.sp)
                }
            }

            if (notice != null) {
                Text(
                    notice ?: "",
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.primary
                )
            }
        }
    }

    if (showUnlockDialog) {
        UnlockDesktopDialog(
            hostName = hostName,
            peerKey = peerEndpointId,
            unlocking = unlocking,
            onDismiss = { if (!unlocking) showUnlockDialog = false },
            onUnlock = { password, rememberLocally ->
                scope.launch {
                    unlocking = true
                    if (rememberLocally) {
                        SecurePasswordStore.savePassword(context, peerEndpointId, password)
                    }
                    val res = withContext(Dispatchers.IO) {
                        val coreAttempt = if (coreActive) {
                            runCatching {
                                NativeCore.json.decodeFromString(
                                    UnlockDesktopResp.serializer(),
                                    NativeCore.coreUnlockDesktop(password)
                                )
                            }.getOrNull()
                        } else {
                            null
                        }
                        if (coreAttempt?.ok == true) {
                            coreAttempt
                        } else {
                            runCatching {
                                NativeCore.json.decodeFromString(
                                    UnlockDesktopResp.serializer(),
                                    NativeCore.sidecarUnlockDesktop(sidecarBaseUrl, trustToken, password)
                                )
                            }.getOrElse { UnlockDesktopResp(ok = false, error = "解锁请求失败") }
                        }
                    }
                    unlocking = false
                    if (res.ok) {
                        showUnlockDialog = false
                        notice = res.message?.ifBlank { "已发送解锁指令" } ?: "已发送解锁指令"
                    } else {
                        notice = res.error ?: res.message ?: "解锁失败"
                    }
                }
            }
        )
    }

    pendingPowerAction?.let { (actionKey, actionTitle) ->
        AlertDialog(
            onDismissRequest = { pendingPowerAction = null },
            title = { Text("确认让 $hostName $actionTitle？") },
            text = {
                Text(
                    if (actionKey == "reboot") {
                        "将立即重启远端主机，当前串流和终端连接会暂时中断，未保存的工作可能丢失。"
                    } else {
                        "将使远端主机进入睡眠状态，当前连接将断开（后续可通过 WOL 网络唤醒恢复）。"
                    }
                )
            },
            confirmButton = {
                TextButton(
                    onClick = {
                        pendingPowerAction = null
                        scope.launch {
                            val raw = withContext(Dispatchers.IO) {
                                NativeCore.sidecarSystemAction(sidecarBaseUrl, trustToken, actionKey, -1)
                            }
                            val res = runCatching {
                                NativeCore.json.decodeFromString(GenericOkResp.serializer(), raw)
                            }.getOrNull()
                            notice = if (res?.ok == true) {
                                "已发送「$actionTitle」电源指令"
                            } else {
                                res?.error ?: "发送「$actionTitle」指令失败"
                            }
                        }
                    }
                ) {
                    Text(
                        "确认$actionTitle",
                        color = if (actionKey == "reboot") MaterialTheme.colorScheme.error else MaterialTheme.colorScheme.primary
                    )
                }
            },
            dismissButton = {
                TextButton(onClick = { pendingPowerAction = null }) {
                    Text("取消")
                }
            }
        )
    }
}
