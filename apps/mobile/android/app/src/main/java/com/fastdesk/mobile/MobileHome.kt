package com.fastdesk.mobile

import android.content.Context
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.clickable
import androidx.compose.foundation.background
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.selection.toggleable
import androidx.compose.ui.draw.clip
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.foundation.layout.*
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalUriHandler
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
/** Room for the bar below a scrolling page. */
internal val HOME_BAR_SPACE = 92.dp

/** Devices and settings with one bar between them. The device list stays composed below the
 * settings, so previews and wake checks continue. */
@Composable
internal fun HomeScreen(
    personal: PersonalDevices,
    config: WorkspaceConfig,
    knownPeers: List<PeerDevice>,
    namespaceId: String,
    themePreference: ThemePreference,
    onThemeCycle: () -> Unit,
    onEditWorkspace: () -> Unit,
    onPeersDiscovered: (List<PeerDevice>) -> Unit,
    onConnectPeer: (PeerDevice, TunnelConnectResp, ConnectionTrace) -> Unit,
    onOpenTerminal: (PeerDevice, TunnelConnectResp) -> Unit
) {
    var settings by rememberSaveable { mutableStateOf(false) }
    var connecting by remember { mutableStateOf(false) }
    BackHandler(settings) { settings = false }
    Box(Modifier.fillMaxSize()) {
        Box(if (settings) Modifier.clearAndSetSemantics { } else Modifier) {
            DeviceListScreen(personal, config, knownPeers, namespaceId, onConnecting = { connecting = it },
                onPeersDiscovered = onPeersDiscovered, onConnectPeer = onConnectPeer, onOpenTerminal = onOpenTerminal)
        }
        if (settings) {
            Surface(Modifier.fillMaxSize(), color = MaterialTheme.colorScheme.background) {
                HomeSettings(personal, config, themePreference, onThemeCycle, onEditWorkspace)
            }
        }
        if (!connecting) {
            val hasUpdate = LocalAppUpdates.current?.updateAvailable == true
            Row(Modifier.align(Alignment.BottomCenter).navigationBarsPadding()
                .padding(horizontal = 20.dp, vertical = 14.dp).widthIn(max = 320.dp).fillMaxWidth()
                .glass(CircleShape, elevation = 6.dp).padding(4.dp).selectableGroup()) {
                HomeTab(Icons.Outlined.DesktopWindows, R.string.home_devices, !settings) { settings = false }
                HomeTab(Icons.Outlined.Settings, R.string.home_settings, settings, showBadge = hasUpdate) { settings = true }
            }
        }
    }
}

@Composable
private fun RowScope.HomeTab(icon: ImageVector, label: Int, selected: Boolean, showBadge: Boolean = false, choose: () -> Unit) {
    val color = if (selected) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.onSurfaceVariant
    Column(Modifier.weight(1f).heightIn(min = 52.dp).clip(CircleShape)
        .background(if (selected) MaterialTheme.colorScheme.onSurface.copy(alpha = .08f) else androidx.compose.ui.graphics.Color.Transparent)
        .selectable(selected, role = Role.Tab, onClick = choose),
        horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.Center) {
        Box {
            Icon(icon, null, Modifier.size(22.dp), tint = color)
            if (showBadge) {
                UpdateBadgeDot(
                    Modifier
                        .align(Alignment.TopEnd)
                        .offset(x = 3.dp, y = (-2).dp)
                )
            }
        }
        Text(stringResource(label), style = MaterialTheme.typography.labelMedium, color = color)
    }
}

@Composable
private fun HomeSettings(
    personal: PersonalDevices, config: WorkspaceConfig, themePreference: ThemePreference,
    onThemeCycle: () -> Unit, onEditWorkspace: () -> Unit
) {
    val browser = LocalUriHandler.current
    val context = LocalContext.current
    val prefs = remember { context.getSharedPreferences("fastdesk_mobile", Context.MODE_PRIVATE) }
    var gestures by remember { mutableStateOf(false) }
    var showTutorial by remember { mutableStateOf(false) }
    var showTutorialNext by remember { mutableStateOf(!prefs.getBoolean(RemoteTutorialPrefs.KEY_COMPLETED, false)) }
    var history by remember { mutableStateOf(false) }
    Column(Modifier.fillMaxSize().statusBarsPadding().verticalScroll(rememberScrollState()),
        horizontalAlignment = Alignment.CenterHorizontally) {
        Column(Modifier.widthIn(max = 720.dp).fillMaxWidth().padding(horizontal = 16.dp)) {
            Row(Modifier.heightIn(min = 64.dp), verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                BrandTile(30.dp)
                Text(stringResource(R.string.home_settings), style = MaterialTheme.typography.titleLarge,
                    fontWeight = FontWeight.SemiBold)
            }
            SettingsHeader(R.string.home_when_connecting)
            HomePreferences()
            SettingsHeader(R.string.home_hardware_keyboard)
            KeyMappingRow(KeyMapping.CAPS_LOCK, false, words("Caps Lock 当作 Esc", "Caps Lock as Esc"))
            KeyMappingRow(KeyMapping.META, true, words("控制 Windows 时 ⌘ 或 Meta 当作 Ctrl", "⌘ or Meta as Ctrl on Windows"))
            SettingsHeader(R.string.home_general)
            SettingsRow(Icons.Outlined.Devices, R.string.home_my_devices) { personal.visible = true }
            if (config.groupId.isBlank()) SettingsRow(Icons.Outlined.Key, R.string.home_workspace, onClick = onEditWorkspace)
            SettingsRow(Icons.Outlined.Brightness6, R.string.home_appearance, stringResource(when (themePreference) {
                ThemePreference.SYSTEM -> R.string.home_theme_system
                ThemePreference.LIGHT -> R.string.home_theme_light
                ThemePreference.DARK -> R.string.home_theme_dark
            }), onClick = onThemeCycle)
            LanguageRow()
            SettingsRow(Icons.Outlined.Gesture, R.string.mobile_shortcuts_gesture_guide) { gestures = true }
            if (gestures) GestureGuide { gestures = false }
            Row(
                Modifier
                    .fillMaxWidth()
                    .heightIn(min = 52.dp)
                    .padding(horizontal = 4.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(14.dp)
            ) {
                Icon(Icons.Outlined.AutoAwesome, null, Modifier.size(22.dp), tint = MaterialTheme.colorScheme.onSurfaceVariant)
                Text(words("下次远控时显示教程", "Show tutorial next session"), Modifier.weight(1f), style = MaterialTheme.typography.bodyLarge)
                Switch(
                    checked = showTutorialNext,
                    onCheckedChange = { on ->
                        showTutorialNext = on
                        prefs.edit().putBoolean(RemoteTutorialPrefs.KEY_COMPLETED, !on).apply()
                    }
                )
            }
            Row(
                Modifier
                    .fillMaxWidth()
                    .heightIn(min = 52.dp)
                    .clickable(role = Role.Button) { showTutorial = true }
                    .padding(horizontal = 4.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(14.dp)
            ) {
                Icon(Icons.Outlined.SmartDisplay, null, Modifier.size(22.dp), tint = MaterialTheme.colorScheme.onSurfaceVariant)
                Text(words("预览使用教程", "Preview tutorial"), Modifier.weight(1f), style = MaterialTheme.typography.bodyLarge)
            }
            if (showTutorial) {
                RemoteTutorialDialog {
                    showTutorial = false
                }
            }
            ConnectionTrace.last?.let { trace ->
                SettingsRow(Icons.Outlined.History, R.string.trace_log) { history = true }
                if (history) ConnectionHistory(trace) { history = false }
            }
            val updates = LocalAppUpdates.current
            UpdateAction { check ->
                SettingsRow(
                    icon = Icons.Outlined.ArrowCircleUp,
                    title = R.string.check_update,
                    value = if (updates?.updateAvailable == true) "v${updates.release?.version.orEmpty()}"
                        else updates?.currentVersion.orEmpty(),
                    showBadge = updates?.updateAvailable == true,
                    onClick = check
                )
            }
            SettingsRow(Icons.Outlined.Public, R.string.open_website) {
                runCatching { browser.openUri("https://fastdesk.pages.dev") }
            }
            Spacer(Modifier.navigationBarsPadding().height(HOME_BAR_SPACE))
        }
    }
}

@Composable
private fun SettingsHeader(title: Int) {
    Text(stringResource(title), Modifier.padding(start = 4.dp, top = 18.dp, bottom = 8.dp),
        style = MaterialTheme.typography.labelLarge, color = MaterialTheme.colorScheme.onSurfaceVariant)
}

@Composable
private fun SettingsRow(icon: ImageVector, title: Int, value: String = "", showBadge: Boolean = false, onClick: () -> Unit) {
    Row(Modifier.fillMaxWidth().heightIn(min = 52.dp).clickable(role = Role.Button, onClick = onClick)
        .padding(horizontal = 4.dp), verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(14.dp)) {
        Icon(icon, null, Modifier.size(22.dp), tint = MaterialTheme.colorScheme.onSurfaceVariant)
        Text(stringResource(title), Modifier.weight(1f), style = MaterialTheme.typography.bodyLarge)
        if (showBadge) UpdateBadgeDot()
        if (value.isNotEmpty()) Text(
            value,
            style = MaterialTheme.typography.bodyMedium,
            color = if (showBadge) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.onSurfaceVariant
        )
    }
}

@Composable
internal fun HomePreferences() {
    val context = LocalContext.current
    val prefs = remember { context.getSharedPreferences("fastdesk_mobile", Context.MODE_PRIVATE) }
    var touch by remember { mutableStateOf(prefs.getInt("remote.touch.layout", TouchControlMode.DIRECT_TOUCH.code)) }
    var fit by remember { mutableStateOf(prefs.getBoolean("remote.fitWindow", true)) }
    var backdrop by remember { mutableStateOf(StreamBackdrop.saved(prefs)) }
    var follow by remember { mutableStateOf(FollowStyle.saved(prefs)) }
    var quality by remember {
        val (preset, migratedHighFps) = StreamPreset.fromSaved(prefs.getString("remote.quality", null))
        if (migratedHighFps) {
            prefs.edit()
                .putString("remote.quality", StreamPreset.CUSTOM.name)
                .putInt("remote.fps", 120)
                .putInt("remote.bitrateKbps", 0)
                .putBoolean("remote.chroma444", false)
                .putInt("remote.resolutionWidth", 2560)
                .putInt("remote.resolutionHeight", 1440)
                .apply()
        }
        mutableStateOf(preset.name)
    }
    var defaultFps by remember {
        val saved = prefs.getInt("remote.fps", 60)
        mutableStateOf(if (saved in StreamQualityChoices.fpsOptions) saved else 60)
    }
    var defaultBitrate by remember {
        val saved = prefs.getInt("remote.bitrateKbps", 0)
        mutableStateOf(if (saved in StreamQualityChoices.bitrateOptions) saved else 0)
    }
    val modes = TouchControlMode.entries
    val modeLabels = modes.map { it.name(landscape = false) }
    val choose: (Int) -> Unit = { index ->
        touch = modes[index].code
        prefs.edit().putInt("remote.touch.layout", touch).apply()
    }
    Column(Modifier.fillMaxWidth().padding(horizontal = 4.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
        Text(stringResource(R.string.input_layout), style = MaterialTheme.typography.bodyMedium)
        Segments(modeLabels, modes.indexOfFirst { it.code == touch }.coerceAtLeast(0), select = choose)
        val current = StreamPreset.entries.firstOrNull { it.name == quality } ?: StreamPreset.BALANCED
        val settings = StreamSessionOptions().withPreset(current)
        val summaryFps = if (current == StreamPreset.CUSTOM) defaultFps else settings.fps
        val summaryBr = StreamQualityChoices.bitrateLabel(if (current == StreamPreset.CUSTOM) defaultBitrate else settings.bitrateKbps)
        SelectionRow(Icons.Outlined.HighQuality, R.string.stream_quality, StreamPreset.entries.map { it.title },
            current.ordinal, if (fit) "${stringResource(R.string.mobile_adaptive)} · $summaryFps Hz · $summaryBr"
            else "${settings.width} × ${settings.height} · $summaryFps Hz · $summaryBr") {
            val next = StreamPreset.entries[it]
            quality = next.name
            val ed = prefs.edit().putString("remote.quality", quality)
            if (next != StreamPreset.CUSTOM) {
                defaultFps = next.fps
                defaultBitrate = next.defaultBitrateKbps
                ed.putInt("remote.fps", next.fps)
                    .putInt("remote.bitrateKbps", next.defaultBitrateKbps)
                    .putBoolean("remote.chroma444", next.chroma444)
            }
            ed.apply()
        }
        Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
            Text(words("帧率 (fps)", "Frame rate (fps)"), style = MaterialTheme.typography.bodyMedium, maxLines = 1)
            Box(Modifier.weight(1f)) {
                Segments(
                    StreamQualityChoices.fpsOptions.map { "$it" },
                    StreamQualityChoices.fpsOptions.indexOf(defaultFps).coerceAtLeast(0)
                ) { index ->
                    val nextFps = StreamQualityChoices.fpsOptions[index]
                    defaultFps = nextFps
                    quality = StreamPreset.CUSTOM.name
                    prefs.edit()
                        .putString("remote.quality", quality)
                        .putInt("remote.fps", nextFps)
                        .apply()
                }
            }
        }
        PanelMenu(
            words("码率", "Bitrate"),
            StreamQualityChoices.bitrateOptions.map { StreamQualityChoices.bitrateLabel(it) },
            StreamQualityChoices.bitrateOptions.indexOf(defaultBitrate).coerceAtLeast(0),
            value = StreamQualityChoices.bitrateLabel(defaultBitrate)
        ) { index ->
            val nextBr = StreamQualityChoices.bitrateOptions[index]
            defaultBitrate = nextBr
            quality = StreamPreset.CUSTOM.name
            prefs.edit()
                .putString("remote.quality", quality)
                .putInt("remote.bitrateKbps", nextBr)
                .apply()
        }
        val phone = deviceWord()
        SwitchRow(words("画面适应$phone", "Fit the picture to the $phone"), fit) {
            fit = it
            prefs.edit().putBoolean("remote.fitWindow", it).apply()
        }
        PanelMenu(
            words("边缘背景", "Edge backdrop"),
            StreamBackdrop.entries.map { it.title },
            StreamBackdrop.entries.indexOf(backdrop).coerceAtLeast(0),
            value = backdrop.title
        ) { index ->
            backdrop = StreamBackdrop.entries[index]
            prefs.edit().putString(StreamBackdrop.KEY, backdrop.wire).apply()
        }
        Text(words("放大时跟随鼠标", "Follow the mouse when enlarged"), style = MaterialTheme.typography.bodyMedium)
        val styles = FollowStyle.entries + null
        Segments(styles.map { it?.title ?: words("关闭", "Off") }, styles.indexOf(follow)) {
            follow = styles[it]
            FollowStyle.save(prefs, follow)
        }
        if (touch != TouchControlMode.DIRECT_TOUCH.code) PointerSpeedRow()
        ScrollSpeedRow(modes.firstOrNull { it.code == touch } ?: TouchControlMode.DIRECT_TOUCH)
    }
}

@Composable
private fun SwitchRow(title: String, on: Boolean, onChange: (Boolean) -> Unit) {
    Row(Modifier.fillMaxWidth().heightIn(min = 48.dp).toggleable(on, role = Role.Switch, onValueChange = onChange),
        verticalAlignment = Alignment.CenterVertically) {
        Text(title, Modifier.weight(1f).padding(end = 12.dp), style = MaterialTheme.typography.bodyMedium)
        Switch(checked = on, onCheckedChange = null)
    }
}

@Composable
private fun KeyMappingRow(key: String, usual: Boolean, title: String) {
    val context = LocalContext.current
    val prefs = remember { context.getSharedPreferences("fastdesk_mobile", Context.MODE_PRIVATE) }
    var on by remember { mutableStateOf(prefs.getBoolean(key, usual)) }
    Box(Modifier.padding(horizontal = 4.dp)) {
        SwitchRow(title, on) {
            on = it
            prefs.edit().putBoolean(key, it).apply()
        }
    }
}

@Composable
private fun SelectionRow(icon: ImageVector, title: Int, labels: List<String>, current: Int,
    subtitle: String? = null, select: (Int) -> Unit) {
    var open by remember { mutableStateOf(false) }
    Box {
        Row(Modifier.fillMaxWidth().heightIn(min = 48.dp).clickable { open = true },
            verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
            Column(Modifier.weight(1.3f)) {
                Text(stringResource(title), style = MaterialTheme.typography.bodyMedium)
                if (subtitle != null) Text(subtitle, style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant)
            }
            Text(labels[current], Modifier.weight(1f),
                textAlign = androidx.compose.ui.text.style.TextAlign.End,
                style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.primary)
            Icon(Icons.Outlined.UnfoldMore, null, Modifier.size(18.dp), tint = MaterialTheme.colorScheme.primary)
        }
        if (open) {
            GlassSheet(onDismiss = { open = false }) {
                Column(Modifier.fillMaxWidth().verticalScroll(rememberScrollState()).navigationBarsPadding().padding(horizontal = 20.dp, vertical = 12.dp)) {
                    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                        Icon(icon, null, tint = MaterialTheme.colorScheme.primary)
                        Text(stringResource(title), style = MaterialTheme.typography.titleLarge,
                            fontWeight = FontWeight.SemiBold)
                    }
                    Spacer(Modifier.height(12.dp))
                    Column(Modifier.fillMaxWidth()) {
                        labels.forEachIndexed { index, label ->
                            Row(Modifier.fillMaxWidth().heightIn(min = 54.dp)
                                .selectable(selected = index == current, role = Role.RadioButton,
                                    onClick = { select(index); open = false })
                                .padding(horizontal = 14.dp), verticalAlignment = Alignment.CenterVertically) {
                                Text(label, Modifier.weight(1f), style = MaterialTheme.typography.bodyLarge)
                                if (index == current) Icon(Icons.Outlined.Check, null, tint = MaterialTheme.colorScheme.primary)
                            }
                        }
                    }
                }
            }
        }
    }
}

@Composable
private fun LanguageRow() {
    val context = LocalContext.current
    val now = AppLanguage.current(context)
    var open by remember { mutableStateOf(false) }
    Box {
        SettingsRow(Icons.Outlined.Language, R.string.home_language, stringResource(now.label)) { open = true }
        DropdownMenu(open, onDismissRequest = { open = false }) {
            AppLanguage.entries.forEach { language ->
                DropdownMenuItem(text = { Text(stringResource(language.label)) }, onClick = {
                    open = false
                    if (language != now) {
                        AppLanguage.save(context, language)
                        var owner = context
                        while (owner is android.content.ContextWrapper && owner !is android.app.Activity) owner = owner.baseContext
                        (owner as? android.app.Activity)?.recreate()
                    }
                })
            }
        }
    }
}
