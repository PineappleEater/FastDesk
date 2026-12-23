package com.fastdesk.mobile

import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.animation.Crossfade
import androidx.compose.ui.geometry.Offset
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
internal fun ControlCenterSheet(
    trace: ConnectionTrace,
    hostName: String,
    hostOs: String,
    peerEndpointId: String,
    linkBadge: String,
    panelPosition: MutableState<Offset>,
    isCoreEngine: Boolean,
    openDisplays: Boolean,
    fitWindow: Boolean,
    onFitWindow: (Boolean) -> Unit,
    fittedSize: DesktopSize?,
    onScrollSpeed: (Float) -> Unit,
    switchDisplay: suspend (RemoteDisplayInfo) -> Boolean,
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
    val phone = LocalConfiguration.current.smallestScreenWidthDp < 600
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

    var section by remember { mutableIntStateOf(if (openDisplays) 1 else 0) }
    var switching by remember { mutableStateOf(false) }
    ControlPanel(hostName, listOf(hostOs, linkBadge).filter { it.isNotBlank() }.joinToString(" · "),
        panelPosition, onDismiss) {
        Column(Modifier.fillMaxWidth().weight(1f),
            verticalArrangement = Arrangement.spacedBy(if (short) 4.dp else 10.dp)) {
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
            }
            notice?.let { message ->
                Text(message, Modifier.fillMaxWidth().semantics { liveRegion = LiveRegionMode.Polite },
                    maxLines = 2, overflow = androidx.compose.ui.text.style.TextOverflow.Ellipsis,
                    style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.primary)
            }
            Crossfade(targetState = section, modifier = Modifier.weight(1f), label = "controlTab") { page ->
                Column(Modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(bottom = 20.dp),
                    verticalArrangement = Arrangement.spacedBy(14.dp)) {
                    when (page) {
                        0 -> {
                            if (coreActive && options.displayMode.isVirtualMode()) {
                                FitWindowRow(fitWindow, onFitWindow)
                                if (fitWindow && fittedSize != null) {
                                    Text("${fittedSize.width} × ${fittedSize.height}",
                                        style = MaterialTheme.typography.bodySmall)
                                }
                            }
                            val across = if (short && !largeText) 2 else 1
                            Column(Modifier.fillMaxWidth()) {
                                StreamPreset.entries.chunked(across).forEach { row ->
                                    Row(Modifier.fillMaxWidth()) {
                                        row.forEach { preset ->
                                            val selected = options.preset == preset
                                            val next = options.withPreset(preset, phone)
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
                                Text(words("帧率上限", "Frame rate limit"))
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
                                            notice = if (res?.ok == true) words("已请求刷新", "Refreshing the picture") else (res?.error ?: words("刷新失败", "Could not refresh"))
                                        }
                                    },
                                    contentPadding = PaddingValues(horizontal = 8.dp, vertical = 0.dp)
                                ) {
                                    Icon(Icons.Outlined.Refresh, contentDescription = null, modifier = Modifier.size(15.dp))
                                    Spacer(Modifier.width(4.dp))
                                    Text(words("刷新画面", "Refresh picture"), style = MaterialTheme.typography.labelLarge)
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
                                    Text(words("显示模式", "Display mode"), fontWeight = FontWeight.SemiBold, fontSize = 14.sp)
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
                                                                if (mode.isVirtualMode()) "" else options.activeDisplayId,
                                                                if (fitWindow && mode.isVirtualMode()) fittedSize?.width ?: options.width else options.width,
                                                                if (fitWindow && mode.isVirtualMode()) fittedSize?.height ?: options.height else options.height,
                                                                options.fps,
                                                                options.dpiPercent
                                                            )
                                                        }
                                                        val res = runCatching {
                                                            NativeCore.json.decodeFromString(GenericOkResp.serializer(), raw)
                                                        }.getOrNull()
                                                        if (res?.ok == true) {
                                                            notice = words("已切换为「${mode.title}」", "Using ${mode.title}")
                                                            delay(350)
                                                            refreshCoreDisplays()
                                                        } else {
                                                            notice = res?.error ?: words("切换显示模式失败", "Could not change the display mode")
                                                        }
                                                    } else {
                                                        val raw = withContext(Dispatchers.IO) {
                                                            NativeCore.sidecarSetPrivacy(sidecarBaseUrl, trustToken, nextPrivacy)
                                                        }
                                                        val res = runCatching {
                                                            NativeCore.json.decodeFromString(GenericOkResp.serializer(), raw)
                                                        }.getOrNull()
                                                        notice = if (res?.ok == true) {
                                                            words("已应用「${mode.title}」（兼容模式）", "Using ${mode.title} (compatibility mode)")
                                                        } else {
                                                            res?.error ?: words("兼容模式切换失败", "Could not change the display mode")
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
                                        Text(words("显示器", "Displays"), fontWeight = FontWeight.SemiBold, fontSize = 14.sp)
                                        IconButton(
                                            onClick = { scope.launch { refreshCoreDisplays() } },
                                            enabled = !loadingDisplays, modifier = Modifier.size(48.dp)
                                        ) {
                                            if (loadingDisplays) {
                                                CircularProgressIndicator(modifier = Modifier.size(14.dp), strokeWidth = 2.dp)
                                            } else {
                                                Icon(Icons.Outlined.Refresh, contentDescription = words("刷新显示器", "Refresh displays"), modifier = Modifier.size(22.dp))
                                            }
                                        }
                                    }

                                    if (remoteDisplays.isEmpty()) {
                                        Text(
                                            words("暂未获取显示器", "No displays found"),
                                            style = MaterialTheme.typography.bodySmall,
                                            color = MaterialTheme.colorScheme.onSurfaceVariant
                                        )
                                    } else {
                                        remoteDisplays.forEach { disp ->
                                            val isActive = disp.id == (displaysSnapshot?.active_display_id?.ifBlank { options.activeDisplayId })
                                            val displayName = disp.name.ifBlank { disp.id }
                                            Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
                                                Row(modifier = Modifier.weight(1f).heightIn(min = 52.dp)
                                                    .selectable(selected = isActive,
                                                        enabled = !switching && !isActive && disp.enabled && disp.id.isNotEmpty(),
                                                        role = Role.RadioButton) {
                                                        switching = true
                                                        notice = context.getString(R.string.mobile_switching_display)
                                                        scope.launch {
                                                            val confirmed = switchDisplay(disp)
                                                            switching = false
                                                            notice = if (confirmed) null else context.getString(R.string.mobile_switch_failed)
                                                            refreshCoreDisplays()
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
                                                            if (disp.is_primary) words("主屏", "Main") else null,
                                                            if (disp.is_virtual) words("虚拟屏", "Virtual") else null,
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
                                                                    notice = words("${disp.name.ifBlank { disp.id }} 已${if (enable) "启用" else "关闭"}", "${disp.name.ifBlank { disp.id }} turned ${if (enable) "on" else "off"}")
                                                                    delay(300)
                                                                    refreshCoreDisplays()
                                                                } else {
                                                                    notice = res?.error ?: words("显示器开关失败", "Could not change the display")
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
                                    Text(words("防窥", "Privacy screen"))
                                    Text(
                                        words("关闭远端实体屏显示", "Keeps the remote display dark"),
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
                                                notice = if (enabled) words("防窥已开启", "Privacy screen on") else words("防窥已关闭", "Privacy screen off")
                                            } else {
                                                onOptionsChange(options.copy(privacyScreen = prev))
                                                notice = res?.error ?: words("防窥切换失败", "Could not change the privacy screen")
                                            }
                                        }
                                    }
                                )
                            }
                            if (isWindowsHost) {
                                Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                                    Text(words("显示缩放", "Scaling"), fontWeight = FontWeight.SemiBold, fontSize = 14.sp)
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
                                                            notice = words("远端 DPI 已设为 $pct%", "Scaling set to $pct%")
                                                        } else {
                                                            onOptionsChange(options.copy(dpiPercent = prev))
                                                            notice = res?.error ?: words("设置远端 DPI 失败", "Could not change the scaling")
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
                                            onOptionsChange(options.copy(touchMode = mode))
                                        }.heightIn(min = 48.dp).padding(horizontal = 12.dp),
                                        verticalAlignment = Alignment.CenterVertically) {
                                        Text(stringResource(label), Modifier.weight(1f))
                                        if (options.touchMode == mode) Icon(
                                            Icons.Outlined.CheckCircle, null, tint = MaterialTheme.colorScheme.primary)
                                    }
                                }
                                ScrollSpeedRow(Modifier.padding(horizontal = 12.dp), onScrollSpeed)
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
                                    Text(words("键盘和鼠标", "Keyboard and mouse"), fontWeight = FontWeight.SemiBold, fontSize = 14.sp)

                                    Row(
                                        modifier = Modifier.fillMaxWidth(),
                                        horizontalArrangement = Arrangement.SpaceBetween,
                                        verticalAlignment = Alignment.CenterVertically
                                    ) {
                                        Column(modifier = Modifier.weight(1f)) {
                                            Text(words("Caps Lock 映射为 Esc", "Caps Lock as Esc"), fontSize = 14.sp)
                                            Text(
                                                words("适配无独立 Esc 键的平板磁吸或蓝牙键盘", "For keyboards without an Esc key"),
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
                                                Text(words("将 Meta 映射为 Ctrl", "Meta as Ctrl"), fontSize = 14.sp)
                                                Text(
                                                    words("外接键盘 ⌘/Meta 快捷键按 Ctrl 发送", "Shortcuts with ⌘ or Meta are sent as Ctrl"),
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
                                            Text(words("显示顶部状态栏", "Show top bar"), fontSize = 14.sp)
                                            Text(
                                                words("显示帧率和连接延迟", "Frame rate and latency"),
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
                                Text(words("本机静音", "Mute on this device"))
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
                                Text(words("远端静音", "Mute remote speakers"))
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
                                                notice = res?.error ?: words("主机静音设置失败", "Could not change the remote sound")
                                            }
                                        }
                                    }
                                )
                            }
                            HorizontalDivider()

                            Text(words("系统操作", "System"), fontWeight = FontWeight.SemiBold, fontSize = 14.sp)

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
                                        Text(words("解锁", "Unlock"), style = MaterialTheme.typography.labelLarge)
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
                                                notice = if (res?.ok == true) words("已发送任务管理器指令", "Task Manager opened") else (res?.error ?: words("发送指令失败", "The command failed"))
                                            }
                                        },
                                        modifier = Modifier.weight(1f).heightIn(min = 48.dp),
                                        contentPadding = PaddingValues(horizontal = 8.dp, vertical = 8.dp)
                                    ) {
                                        Text(words("任务管理器", "Task Manager"), style = MaterialTheme.typography.labelLarge)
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
                                        label = { Text(words("Win+D 显示桌面", "Win+D Show desktop"), style = MaterialTheme.typography.labelLarge) }
                                    )
                                }
                                ShortcutButton(
                                    onClick = {
                                        onSendShortcut("alt_tab")
                                        onDismiss()
                                    },
                                    label = { Text(if (isMacHost) words("⌘+Tab 切换窗口", "⌘+Tab Switch windows") else words("Alt+Tab 切换窗口", "Alt+Tab Switch windows"), style = MaterialTheme.typography.labelLarge) }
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
                                            notice = if (res?.ok == true) words("远端已锁屏", "Locked") else (res?.error ?: words("锁屏指令失败", "Could not lock"))
                                        }
                                    },
                                    modifier = Modifier.weight(1f).heightIn(min = 48.dp),
                                    contentPadding = PaddingValues(horizontal = 8.dp, vertical = 8.dp)
                                ) {
                                    Icon(Icons.Outlined.Lock, contentDescription = null, modifier = Modifier.size(15.dp))
                                    Spacer(Modifier.width(4.dp))
                                    Text(words("锁屏", "Lock"), style = MaterialTheme.typography.labelLarge)
                                }
                                FilledTonalButton(
                                    shape = RoundedCornerShape(8.dp),
                                    onClick = { pendingPowerAction = "sleep" to words("睡眠", "Sleep") },
                                    modifier = Modifier.weight(1f).heightIn(min = 48.dp),
                                    contentPadding = PaddingValues(horizontal = 8.dp, vertical = 8.dp)
                                ) {
                                    Icon(Icons.Outlined.Bedtime, contentDescription = null, modifier = Modifier.size(15.dp))
                                    Spacer(Modifier.width(4.dp))
                                    Text(words("睡眠", "Sleep"), style = MaterialTheme.typography.labelLarge)
                                }
                                FilledTonalButton(
                                    shape = RoundedCornerShape(8.dp),
                                    onClick = { pendingPowerAction = "reboot" to words("重启", "Restart") },
                                    modifier = Modifier.weight(1f).heightIn(min = 48.dp),
                                    colors = ButtonDefaults.filledTonalButtonColors(containerColor = MaterialTheme.colorScheme.errorContainer, contentColor = MaterialTheme.colorScheme.onErrorContainer),
                                    contentPadding = PaddingValues(horizontal = 8.dp, vertical = 8.dp)
                                ) {
                                    Icon(Icons.Outlined.RestartAlt, contentDescription = null, modifier = Modifier.size(15.dp))
                                    Spacer(Modifier.width(4.dp))
                                    Text(words("重启", "Restart"), style = MaterialTheme.typography.labelLarge)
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
                                }.getOrElse { UnlockDesktopResp(ok = false, error = words("解锁请求失败", "The unlock request failed")) }
                            }
                        }
                        if (res.ok) {
                            if (rememberLocally) SecurePasswordStore.savePassword(context, peerEndpointId, password)
                            showUnlockDialog = false
                            notice = res.message?.ifBlank { words("已发送解锁指令", "Unlock request sent") } ?: words("已发送解锁指令", "Unlock request sent")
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

    pendingPowerAction?.let { (actionKey, actionTitle) ->
        AlertDialog(
            onDismissRequest = { pendingPowerAction = null },
            title = { Text(words("确认让 $hostName $actionTitle？", "$actionTitle $hostName?")) },
            text = {
                Text(
                    if (actionKey == "reboot") {
                        words("将立即重启远端主机，当前串流和终端连接会暂时中断，未保存的工作可能丢失。", "The computer restarts at once. The connection is interrupted and unsaved work may be lost.")
                    } else {
                        words("将使远端主机进入睡眠状态，当前连接将断开（后续可通过 WOL 网络唤醒恢复）。", "The connection ends when the computer sleeps. You can wake it from the device list.")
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
                                words("已发送「$actionTitle」电源指令", "Sent: $actionTitle")
                            } else {
                                res?.error ?: words("发送「$actionTitle」指令失败", "Could not send: $actionTitle")
                            }
                        }
                    }
                ) {
                    Text(
                        words("确认$actionTitle", "$actionTitle"),
                        color = if (actionKey == "reboot") MaterialTheme.colorScheme.error else MaterialTheme.colorScheme.primary
                    )
                }
            },
            dismissButton = {
                TextButton(onClick = { pendingPowerAction = null }) {
                    Text(words("取消", "Cancel"))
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
