package com.fastdesk.mobile

import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.selection.selectable
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.draw.clip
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
import androidx.compose.ui.res.stringResource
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
    trace: ConnectionTrace,
    hostName: String,
    hostOs: String,
    peerEndpointId: String,
    linkBadge: String,
    isCoreEngine: Boolean,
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
    val isWindowsHost = isWindowsDesktop(hostOs)
    val currentOptions by rememberUpdatedState(options)
    val short = LocalConfiguration.current.screenHeightDp < 480
    val largeText = LocalDensity.current.fontScale >= 1.5f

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
                    currentOptions.copy(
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
        refreshCoreDisplays()
        if (isWindowsHost) {
            val raw = withContext(Dispatchers.IO) {
                NativeCore.sidecarGetDisplayScale(sidecarBaseUrl, trustToken)
            }
            val parsed = runCatching {
                NativeCore.json.decodeFromString(DisplayScaleResp.serializer(), raw)
            }.getOrNull()
            if (parsed?.ok == true) {
                onOptionsChange(currentOptions.copy(dpiPercent = parsed.percent))
                if (parsed.available.isNotEmpty()) {
                    dpiOptions = parsed.available.filter { it in 100..250 }
                }
            }
        }
    }

    val coreActive = isCoreEngine || (displaysSnapshot?.active == true)
    val isMacHost = hostOs.contains("mac", ignoreCase = true) || hostOs.contains("darwin", ignoreCase = true)

    var section by remember { mutableIntStateOf(0) }
    GlassSheet(onDismiss) {
        Column(Modifier.fillMaxWidth().heightIn(max = 660.dp).fillMaxHeight(if (short) 1f else .85f)
            .navigationBarsPadding().padding(horizontal = 16.dp),
            verticalArrangement = Arrangement.spacedBy(if (short) 4.dp else 10.dp)) {
            if (!short) {
                Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
                    Column(Modifier.weight(1f)) {
                        Text(hostName, maxLines = 1, overflow = androidx.compose.ui.text.style.TextOverflow.Ellipsis,
                            style = MaterialTheme.typography.titleMedium, fontWeight = FontWeight.SemiBold)
                        Text(listOf(hostOs, linkBadge).filter { it.isNotBlank() }.joinToString(" · "),
                            maxLines = 1, overflow = androidx.compose.ui.text.style.TextOverflow.Ellipsis,
                            style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                    }
                    TextButton(onClick = onDismiss, modifier = Modifier.heightIn(min = 48.dp)) {
                        Text(stringResource(R.string.control_done))
                    }
                }
            }
            Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
                val tabs = listOf(R.string.tab_quality, R.string.tab_display, R.string.tab_controls, R.string.tab_session)
                Row(Modifier.weight(1f).glass(RoundedCornerShape(10.dp)).padding(3.dp)) {
                    tabs.forEachIndexed { index, title ->
                        val active = index == section
                        Box(Modifier.weight(1f).heightIn(min = if (short) 42.dp else 46.dp).clip(RoundedCornerShape(8.dp))
                            .background(if (active) MaterialTheme.colorScheme.primary else Color.Transparent)
                            .selectable(selected = active, role = Role.Tab, onClick = { section = index; notice = null }),
                            contentAlignment = Alignment.Center) {
                            Text(stringResource(title), style = MaterialTheme.typography.labelLarge,
                                maxLines = 2, overflow = androidx.compose.ui.text.style.TextOverflow.Ellipsis,
                                color = if (active) MaterialTheme.colorScheme.onPrimary else MaterialTheme.colorScheme.onSurfaceVariant)
                        }
                    }
                }
                if (short) TextButton(onClick = onDismiss, modifier = Modifier.heightIn(min = 48.dp)) {
                    Text(stringResource(R.string.control_done))
                }
            }
            notice?.let { message ->
                Text(message, Modifier.fillMaxWidth().semantics { liveRegion = LiveRegionMode.Polite },
                    maxLines = 2, overflow = androidx.compose.ui.text.style.TextOverflow.Ellipsis,
                    style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.primary)
            }
            key(section) {
                Column(Modifier.fillMaxWidth().weight(1f).verticalScroll(rememberScrollState()).padding(bottom = 20.dp),
                    verticalArrangement = Arrangement.spacedBy(14.dp)) {
                    when (section) {
                        0 -> {
                            val across = if (short && !largeText) 2 else 1
                            Column(Modifier.fillMaxWidth()) {
                                StreamPreset.entries.chunked(across).forEach { row ->
                                    Row(Modifier.fillMaxWidth()) {
                                        row.forEach { preset ->
                                            val selected = options.preset == preset
                                            val next = options.withPreset(preset)
                                            Row(Modifier.weight(1f).heightIn(min = 48.dp)
                                                .selectable(selected, role = Role.RadioButton) { onOptionsChange(next) }
                                                .padding(horizontal = 8.dp, vertical = if (short) 6.dp else 12.dp),
                                                horizontalArrangement = Arrangement.spacedBy(10.dp),
                                                verticalAlignment = Alignment.CenterVertically) {
                                                val icon = when (preset) {
                                                    StreamPreset.BALANCED -> Icons.Outlined.Tune
                                                    StreamPreset.TRUE_COLOR_OFFICE -> Icons.Outlined.TextFields
                                                    StreamPreset.SMOOTH_LOW_BANDWIDTH -> Icons.Outlined.DataSaverOn
                                                    StreamPreset.LOW_LATENCY_GAMING -> Icons.Outlined.Bolt
                                                }
                                                Icon(icon, null, tint = MaterialTheme.colorScheme.primary)
                                                Column(Modifier.weight(1f)) {
                                                    Text(stringResource(preset.label), fontWeight = FontWeight.Medium)
                                                    val format = if (next.chroma444) "HEVC 4:4:4" else if (next.videoCodec() == "h264") "H.264" else "HEVC"
                                                    Text("${next.width} × ${next.height}  ·  ${if (selected) options.fps else next.fps} Hz  ·  $format",
                                                        style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                                                }
                                                if (selected) Icon(Icons.Outlined.Check, null, tint = MaterialTheme.colorScheme.primary)
                                            }
                                        }
                                    }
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
                                        GlassOption(
                                            selected = options.fps == fpsVal,
                                            onClick = { onOptionsChange(options.copy(fps = fpsVal)) },
                                            label = { Text("${fpsVal}Hz") }
                                        )
                                    }
                                }
                            }
                            if (coreActive) {
                                TextButton(
                                    onClick = {
                                        scope.launch {
                                            val raw = withContext(Dispatchers.IO) { NativeCore.coreForceIdr() }
                                            val res = runCatching {
                                                NativeCore.json.decodeFromString(GenericOkResp.serializer(), raw)
                                            }.getOrNull()
                                            notice = if (res?.ok == true) "已请求刷新" else (res?.error ?: "刷新失败")
                                        }
                                    },
                                    contentPadding = PaddingValues(horizontal = 8.dp, vertical = 0.dp)
                                ) {
                                    Icon(Icons.Outlined.Refresh, contentDescription = null, modifier = Modifier.size(15.dp))
                                    Spacer(Modifier.width(4.dp))
                                    Text("刷新画面", style = MaterialTheme.typography.labelLarge)
                                }
                            }
                        }
                        1 -> {
                            // Display Mode Selector (FastDesk Core native modes)
                            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                                Row(
                                    modifier = Modifier.fillMaxWidth(),
                                    horizontalArrangement = Arrangement.SpaceBetween,
                                    verticalAlignment = Alignment.CenterVertically
                                ) {
                                    Text("显示模式", fontWeight = FontWeight.SemiBold, fontSize = 14.sp)
                                }

                                FlowRow(
                                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                                    verticalArrangement = Arrangement.spacedBy(6.dp)
                                ) {
                                    DisplayModeOption.entries.forEach { mode ->
                                        val selected = options.displayMode == mode
                                        GlassOption(
                                            selected = selected,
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
                                            label = { Text(mode.title, style = MaterialTheme.typography.labelLarge) }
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
                            if (coreActive) {
                                Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                                    Row(
                                        modifier = Modifier.fillMaxWidth(),
                                        horizontalArrangement = Arrangement.SpaceBetween,
                                        verticalAlignment = Alignment.CenterVertically
                                    ) {
                                        Text("显示器", fontWeight = FontWeight.SemiBold, fontSize = 14.sp)
                                        IconButton(
                                            onClick = { scope.launch { refreshCoreDisplays() } },
                                            enabled = !loadingDisplays, modifier = Modifier.size(48.dp)
                                        ) {
                                            if (loadingDisplays) {
                                                CircularProgressIndicator(modifier = Modifier.size(14.dp), strokeWidth = 2.dp)
                                            } else {
                                                Icon(Icons.Outlined.Refresh, contentDescription = "刷新显示器", modifier = Modifier.size(22.dp))
                                            }
                                        }
                                    }

                                    if (remoteDisplays.isEmpty()) {
                                        Text(
                                            "暂未获取显示器",
                                            style = MaterialTheme.typography.bodySmall,
                                            color = MaterialTheme.colorScheme.onSurfaceVariant
                                        )
                                    } else {
                                        remoteDisplays.forEach { disp ->
                                            val isActive = disp.id == (displaysSnapshot?.active_display_id?.ifBlank { options.activeDisplayId })
                                            val displayName = disp.name.ifBlank { disp.id }
                                            Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
                                                Row(modifier = Modifier.weight(1f).heightIn(min = 52.dp)
                                                    .selectable(selected = isActive, enabled = disp.enabled, role = Role.RadioButton) {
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
                                                    }.padding(horizontal = 6.dp, vertical = 8.dp),
                                                    verticalAlignment = Alignment.CenterVertically,
                                                    horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                                                    Icon(if (isActive) Icons.Outlined.Check else Icons.Outlined.Monitor,
                                                        contentDescription = null,
                                                        tint = if (isActive) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.onSurfaceVariant)
                                                    Column(Modifier.weight(1f)) {
                                                        Text(displayName, maxLines = 2, fontWeight = FontWeight.Medium,
                                                            overflow = androidx.compose.ui.text.style.TextOverflow.Ellipsis)
                                                        val details = listOfNotNull(
                                                            if (disp.is_primary) "主屏" else null,
                                                            if (disp.is_virtual) "虚拟屏" else null,
                                                            "${disp.width} × ${disp.height} · ${disp.fps} Hz"
                                                        )
                                                        Text(details.joinToString(" · "), style = MaterialTheme.typography.bodySmall,
                                                            color = MaterialTheme.colorScheme.onSurfaceVariant)
                                                    }
                                                }
                                                    Switch(
                                                    modifier = Modifier.semantics { contentDescription = displayName },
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
                            Row(
                                modifier = Modifier.fillMaxWidth(),
                                horizontalArrangement = Arrangement.SpaceBetween,
                                verticalAlignment = Alignment.CenterVertically
                            ) {
                                Column(modifier = Modifier.weight(1f)) {
                                    Text("防窥")
                                    Text(
                                        "关闭远端实体屏显示",
                                        style = MaterialTheme.typography.bodySmall,
                                        color = MaterialTheme.colorScheme.onSurfaceVariant
                                    )
                                }
                                Switch(
                                    checked = options.privacyScreen,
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
                                                notice = if (enabled) "防窥已开启" else "防窥已关闭"
                                            } else {
                                                onOptionsChange(options.copy(privacyScreen = prev))
                                                notice = res?.error ?: "防窥切换失败"
                                            }
                                        }
                                    }
                                )
                            }
                            if (isWindowsHost) {
                                Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                                    Text("显示缩放", fontWeight = FontWeight.SemiBold, fontSize = 14.sp)
                                    FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                                        dpiOptions.forEach { pct ->
                                            GlassOption(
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
                        }
                        2 -> {
                            Column(Modifier.fillMaxWidth().padding(6.dp)) {
                                TouchControlMode.entries.forEach { mode ->
                                    val label = when (mode) {
                                        TouchControlMode.DIRECT_TOUCH -> R.string.mobile_shortcuts_touch_mode
                                        TouchControlMode.TRACKPAD_RELATIVE -> R.string.mobile_pad_bottom_title
                                        TouchControlMode.FULL_TRACKPAD -> R.string.mobile_pad_full_title
                                    }
                                    Row(Modifier.fillMaxWidth().clip(RoundedCornerShape(8.dp))
                                        .selectable(options.touchMode == mode, role = Role.RadioButton) {
                                            onOptionsChange(options.copy(touchMode = mode, dragLock = false))
                                        }.heightIn(min = 48.dp).padding(horizontal = 12.dp),
                                        verticalAlignment = Alignment.CenterVertically) {
                                        Text(stringResource(label), Modifier.weight(1f))
                                        if (options.touchMode == mode) Icon(
                                            Icons.Outlined.CheckCircle, null, tint = MaterialTheme.colorScheme.primary)
                                    }
                                }
                                var help by remember { mutableStateOf(false) }
                                TextButton(onClick = { help = !help }) {
                                    Text(stringResource(R.string.mobile_shortcuts_gesture_guide))
                                    Icon(if (help) Icons.Outlined.ExpandLess else Icons.Outlined.ExpandMore, null)
                                }
                                if (help) Text(stringResource(R.string.mobile_pad_help), Modifier.padding(12.dp),
                                    style = MaterialTheme.typography.bodySmall,
                                    color = MaterialTheme.colorScheme.onSurfaceVariant)
                            }
                            Surface(
                                color = Color.Transparent, contentColor = MaterialTheme.colorScheme.onSurface,
                                modifier = Modifier.fillMaxWidth()
                            ) {
                                Column(
                                    modifier = Modifier.padding(horizontal = 14.dp, vertical = 12.dp),
                                    verticalArrangement = Arrangement.spacedBy(10.dp)
                                ) {
                                    Text("键盘和鼠标", fontWeight = FontWeight.SemiBold, fontSize = 14.sp)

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

                                    if (isWindowsHost) {
                                        Row(
                                            modifier = Modifier.fillMaxWidth(),
                                            horizontalArrangement = Arrangement.SpaceBetween,
                                            verticalAlignment = Alignment.CenterVertically
                                        ) {
                                            Column(modifier = Modifier.weight(1f)) {
                                                Text("将 Meta 映射为 Ctrl", fontSize = 14.sp)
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
                                                "显示帧率和连接延迟",
                                                style = MaterialTheme.typography.bodySmall,
                                                color = MaterialTheme.colorScheme.onSurfaceVariant
                                            )
                                        }
                                        Switch(
                                            checked = options.showTopHud,
                                            onCheckedChange = { onOptionsChange(options.copy(showTopHud = it)) }
                                        )
                                    }

                                }
                            }
                        }
                        3 -> {
                            Row(
                                modifier = Modifier.fillMaxWidth(),
                                horizontalArrangement = Arrangement.SpaceBetween,
                                verticalAlignment = Alignment.CenterVertically
                            ) {
                                Text("本机静音")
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
                                Text("远端静音")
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
                            HorizontalDivider()

                            Text("系统操作", fontWeight = FontWeight.SemiBold, fontSize = 14.sp)

                            if (isWindowsHost) {
                                Row(
                                    modifier = Modifier.fillMaxWidth(),
                                    horizontalArrangement = Arrangement.spacedBy(8.dp)
                                ) {
                                    FilledTonalButton(
                                        shape = RoundedCornerShape(8.dp),
                                        onClick = { showUnlockDialog = true },
                                        modifier = Modifier.weight(1f).heightIn(min = 48.dp),
                                        contentPadding = PaddingValues(horizontal = 8.dp, vertical = 8.dp)
                                    ) {
                                        Icon(Icons.Outlined.LockOpen, contentDescription = null, modifier = Modifier.size(16.dp))
                                        Spacer(Modifier.width(4.dp))
                                        Text("解锁", style = MaterialTheme.typography.labelLarge)
                                    }
                                    FilledTonalButton(
                                        shape = RoundedCornerShape(8.dp),
                                        onClick = {
                                            onSendShortcut("ctrl_alt_del")
                                            onDismiss()
                                        },
                                        modifier = Modifier.weight(1f).heightIn(min = 48.dp),
                                        contentPadding = PaddingValues(horizontal = 8.dp, vertical = 8.dp)
                                    ) {
                                        Text("Ctrl+Alt+Del", style = MaterialTheme.typography.labelLarge)
                                    }
                                    FilledTonalButton(
                                        shape = RoundedCornerShape(8.dp),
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
                                        modifier = Modifier.weight(1f).heightIn(min = 48.dp),
                                        contentPadding = PaddingValues(horizontal = 8.dp, vertical = 8.dp)
                                    ) {
                                        Text("任务管理器", style = MaterialTheme.typography.labelLarge)
                                    }
                                }
                            }

                            FlowRow(
                                horizontalArrangement = Arrangement.spacedBy(8.dp),
                                verticalArrangement = Arrangement.spacedBy(4.dp)
                            ) {
                                if (isWindowsHost) {
                                    ShortcutButton(
                                        onClick = {
                                            onSendShortcut("win_d")
                                            onDismiss()
                                        },
                                        label = { Text("Win+D 显示桌面", style = MaterialTheme.typography.labelLarge) }
                                    )
                                }
                                ShortcutButton(
                                    onClick = {
                                        onSendShortcut("alt_tab")
                                        onDismiss()
                                    },
                                    label = { Text(if (isMacHost) "⌘+Tab 切换窗口" else "Alt+Tab 切换窗口", style = MaterialTheme.typography.labelLarge) }
                                )
                                ShortcutButton(
                                    onClick = {
                                        onSendShortcut("cmd_palette")
                                        onDismiss()
                                    },
                                    label = { Text(if (isMacHost) "⌘+Shift+P" else "Ctrl+Shift+P", style = MaterialTheme.typography.labelLarge) }
                                )
                            }

                            Row(
                                modifier = Modifier.fillMaxWidth(),
                                horizontalArrangement = Arrangement.spacedBy(8.dp)
                            ) {
                                FilledTonalButton(
                                    shape = RoundedCornerShape(8.dp),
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
                                    modifier = Modifier.weight(1f).heightIn(min = 48.dp),
                                    contentPadding = PaddingValues(horizontal = 8.dp, vertical = 8.dp)
                                ) {
                                    Icon(Icons.Outlined.Lock, contentDescription = null, modifier = Modifier.size(15.dp))
                                    Spacer(Modifier.width(4.dp))
                                    Text("锁屏", style = MaterialTheme.typography.labelLarge)
                                }
                                FilledTonalButton(
                                    shape = RoundedCornerShape(8.dp),
                                    onClick = { pendingPowerAction = "sleep" to "睡眠" },
                                    modifier = Modifier.weight(1f).heightIn(min = 48.dp),
                                    contentPadding = PaddingValues(horizontal = 8.dp, vertical = 8.dp)
                                ) {
                                    Icon(Icons.Outlined.Bedtime, contentDescription = null, modifier = Modifier.size(15.dp))
                                    Spacer(Modifier.width(4.dp))
                                    Text("睡眠", style = MaterialTheme.typography.labelLarge)
                                }
                                FilledTonalButton(
                                    shape = RoundedCornerShape(8.dp),
                                    onClick = { pendingPowerAction = "reboot" to "重启" },
                                    modifier = Modifier.weight(1f).heightIn(min = 48.dp),
                                    colors = ButtonDefaults.filledTonalButtonColors(containerColor = MaterialTheme.colorScheme.errorContainer, contentColor = MaterialTheme.colorScheme.onErrorContainer),
                                    contentPadding = PaddingValues(horizontal = 8.dp, vertical = 8.dp)
                                ) {
                                    Icon(Icons.Outlined.RestartAlt, contentDescription = null, modifier = Modifier.size(15.dp))
                                    Spacer(Modifier.width(4.dp))
                                    Text("重启", style = MaterialTheme.typography.labelLarge)
                                }
                            }
                            HorizontalDivider()
                            ConnectionHistory(trace)
                            HorizontalDivider()
                            TextButton(onClick = { onDismiss(); onDisconnect() },
                                modifier = Modifier.fillMaxWidth().heightIn(min = 48.dp),
                                colors = ButtonDefaults.textButtonColors(contentColor = MaterialTheme.colorScheme.error)) {
                                Icon(Icons.Outlined.PowerSettingsNew, null)
                                Spacer(Modifier.width(8.dp))
                                Text(stringResource(R.string.mobile_shortcuts_disconnect))
                            }
                        }
                    }
                }
            }
        }
    }

    if (showUnlockDialog) {
        var unlockError by remember { mutableStateOf<String?>(null) }
        UnlockDesktopDialog(
            error = unlockError,
            hostName = hostName,
            peerKey = peerEndpointId,
            unlocking = unlocking,
            onDismiss = { if (!unlocking) showUnlockDialog = false },
            onUnlock = { password, rememberLocally ->
                if (unlocking) return@UnlockDesktopDialog
                unlocking = true
                unlockError = null
                scope.launch {
                    try {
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
                        if (res.ok) {
                            if (rememberLocally) SecurePasswordStore.savePassword(context, peerEndpointId, password)
                            showUnlockDialog = false
                            notice = res.message?.ifBlank { "已发送解锁指令" } ?: "已发送解锁指令"
                        } else {
                            unlockError = res.error ?: res.message ?: "解锁失败"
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

@Composable
private fun GlassOption(selected: Boolean, onClick: () -> Unit, label: @Composable () -> Unit) {
    val palette = MaterialTheme.colorScheme
    val shape = RoundedCornerShape(8.dp)
    Box(Modifier.heightIn(min = 44.dp).clip(shape)
        .background(if (selected) palette.primary else palette.surface.copy(alpha = .75f))
        .selectable(selected, role = Role.RadioButton, onClick = onClick)
        .padding(horizontal = 12.dp, vertical = 8.dp), contentAlignment = Alignment.Center) {
        CompositionLocalProvider(LocalContentColor provides if (selected) palette.onPrimary else palette.onSurface) {
            label()
        }
    }
}

@Composable
private fun ShortcutButton(onClick: () -> Unit, label: @Composable () -> Unit) {
    FilledTonalButton(onClick = onClick, shape = RoundedCornerShape(8.dp), modifier = Modifier.heightIn(min = 48.dp),
        contentPadding = PaddingValues(horizontal = 12.dp, vertical = 8.dp)) { label() }
}
