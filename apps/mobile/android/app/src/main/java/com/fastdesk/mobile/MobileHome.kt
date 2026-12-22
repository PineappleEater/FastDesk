package com.fastdesk.mobile

import android.content.Context
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.clickable
import androidx.compose.foundation.background
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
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
            Row(Modifier.align(Alignment.BottomCenter).navigationBarsPadding()
                .padding(horizontal = 20.dp, vertical = 14.dp).widthIn(max = 320.dp).fillMaxWidth()
                .glass(CircleShape, elevation = 6.dp).padding(4.dp).selectableGroup()) {
                HomeTab(Icons.Outlined.DesktopWindows, R.string.home_devices, !settings) { settings = false }
                HomeTab(Icons.Outlined.Tune, R.string.home_settings, settings) { settings = true }
            }
        }
    }
}

@Composable
private fun RowScope.HomeTab(icon: ImageVector, label: Int, selected: Boolean, choose: () -> Unit) {
    val color = if (selected) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.onSurfaceVariant
    Column(Modifier.weight(1f).heightIn(min = 52.dp).clip(CircleShape)
        .background(if (selected) MaterialTheme.colorScheme.onSurface.copy(alpha = .08f) else androidx.compose.ui.graphics.Color.Transparent)
        .selectable(selected, role = Role.Tab, onClick = choose),
        horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.Center) {
        Icon(icon, null, Modifier.size(22.dp), tint = color)
        Text(stringResource(label), style = MaterialTheme.typography.labelSmall, color = color)
    }
}

@Composable
private fun HomeSettings(
    personal: PersonalDevices, config: WorkspaceConfig, themePreference: ThemePreference,
    onThemeCycle: () -> Unit, onEditWorkspace: () -> Unit
) {
    val browser = LocalUriHandler.current
    var gestures by remember { mutableStateOf(false) }
    Column(Modifier.fillMaxSize().verticalScroll(rememberScrollState()).statusBarsPadding(),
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
            SettingsHeader(R.string.home_general)
            SettingsRow(Icons.Outlined.Devices, R.string.home_my_devices) { personal.visible = true }
            if (config.groupId.isBlank()) SettingsRow(Icons.Outlined.Key, R.string.home_workspace, onClick = onEditWorkspace)
            SettingsRow(Icons.Outlined.Brightness6, R.string.home_appearance, stringResource(when (themePreference) {
                ThemePreference.SYSTEM -> R.string.home_theme_system
                ThemePreference.LIGHT -> R.string.home_theme_light
                ThemePreference.DARK -> R.string.home_theme_dark
            }), onThemeCycle)
            LanguageRow()
            SettingsRow(Icons.Outlined.TouchApp, R.string.mobile_shortcuts_gesture_guide) { gestures = !gestures }
            if (gestures) Text(stringResource(R.string.mobile_pad_help), Modifier.padding(start = 40.dp, bottom = 12.dp),
                style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
            UpdateAction { check -> SettingsRow(Icons.Outlined.ArrowCircleUp, R.string.check_update, onClick = check) }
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
private fun SettingsRow(icon: ImageVector, title: Int, value: String = "", onClick: () -> Unit) {
    Row(Modifier.fillMaxWidth().heightIn(min = 52.dp).clickable(role = Role.Button, onClick = onClick)
        .padding(horizontal = 4.dp), verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(14.dp)) {
        Icon(icon, null, Modifier.size(22.dp), tint = MaterialTheme.colorScheme.onSurfaceVariant)
        Text(stringResource(title), Modifier.weight(1f), style = MaterialTheme.typography.bodyLarge)
        if (value.isNotEmpty()) Text(value, style = MaterialTheme.typography.bodyMedium,
            color = MaterialTheme.colorScheme.onSurfaceVariant)
    }
}

@Composable
internal fun HomePreferences() {
    val context = LocalContext.current
    val prefs = remember { context.getSharedPreferences("fastdesk_mobile", Context.MODE_PRIVATE) }
    var touch by remember { mutableStateOf(prefs.getInt("remote.touch.layout", TouchControlMode.DIRECT_TOUCH.code)) }
    var fit by remember { mutableStateOf(prefs.getBoolean("remote.fitWindow", false)) }
    var quality by remember { mutableStateOf(prefs.getString("remote.quality", StreamPreset.BALANCED.name)) }
    val modes = TouchControlMode.entries
    val modeLabels = modes.map { when (it) {
        TouchControlMode.DIRECT_TOUCH -> R.string.mobile_shortcuts_touch_mode
        TouchControlMode.TRACKPAD_RELATIVE -> R.string.mobile_pad_bottom_title
        TouchControlMode.FULL_TRACKPAD -> R.string.mobile_pad_full_title
    } }
    val choose: (Int) -> Unit = { index ->
        touch = modes[index].code
        prefs.edit().putInt("remote.touch.layout", touch).apply()
    }
    Column(Modifier.fillMaxWidth().padding(horizontal = 4.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
        if (LocalDensity.current.fontScale > 1.25f) {
            SelectionRow(Icons.Outlined.TouchApp, R.string.input_layout, modeLabels,
                modes.indexOfFirst { it.code == touch }.coerceAtLeast(0), select = choose)
        } else {
            Text(stringResource(R.string.input_layout), style = MaterialTheme.typography.titleSmall)
            Row(Modifier.fillMaxWidth().selectableGroup().clip(RoundedCornerShape(10.dp))
                .background(MaterialTheme.colorScheme.surfaceVariant).padding(3.dp)) {
                modes.forEachIndexed { index, mode ->
                    val selected = mode.code == touch
                    Box(Modifier.weight(1f).heightIn(min = 48.dp).clip(RoundedCornerShape(8.dp))
                        .background(if (selected) MaterialTheme.colorScheme.surface else androidx.compose.ui.graphics.Color.Transparent)
                        .selectable(selected, role = Role.RadioButton, onClick = { choose(index) })
                        .padding(horizontal = 3.dp), contentAlignment = Alignment.Center) {
                        Text(stringResource(modeLabels[index]), style = MaterialTheme.typography.labelMedium,
                            fontWeight = if (selected) FontWeight.SemiBold else FontWeight.Normal,
                            textAlign = androidx.compose.ui.text.style.TextAlign.Center,
                            color = if (selected) MaterialTheme.colorScheme.onSurface else MaterialTheme.colorScheme.onSurfaceVariant)
                    }
                }
            }
        }
        val current = StreamPreset.entries.firstOrNull { it.name == quality } ?: StreamPreset.BALANCED
        val settings = StreamSessionOptions().withPreset(current)
        SelectionRow(Icons.Outlined.Tune, R.string.stream_quality, StreamPreset.entries.map { it.label },
            current.ordinal, if (fit) stringResource(R.string.mobile_adaptive) else "${settings.width} × ${settings.height} · ${settings.fps} Hz") {
            quality = StreamPreset.entries[it].name
            prefs.edit().putString("remote.quality", quality).apply()
        }
        FitWindowRow(fit) {
            fit = it
            prefs.edit().putBoolean("remote.fitWindow", it).apply()
        }
        ScrollSpeedRow()
    }
}

/** The same setting on the home screen and in the control center. */
@Composable
internal fun ScrollSpeedRow(modifier: Modifier = Modifier, onChange: (Float) -> Unit = {}) {
    val context = LocalContext.current
    val prefs = remember { context.getSharedPreferences("fastdesk_mobile", Context.MODE_PRIVATE) }
    var speed by remember { mutableFloatStateOf(prefs.getFloat(ScrollMomentum.PREFERENCE, 1f)) }
    val label = stringResource(R.string.mobile_scroll_speed)
    Column(modifier.fillMaxWidth()) {
        Row(Modifier.fillMaxWidth()) {
            Text(label, Modifier.weight(1f), style = MaterialTheme.typography.titleSmall)
            Text(java.text.DecimalFormat("0.##").format(speed) + "×", style = MaterialTheme.typography.bodyMedium,
                color = MaterialTheme.colorScheme.onSurfaceVariant)
        }
        Slider(value = speed, valueRange = 0.5f..3f, steps = 9,
            onValueChange = {
                speed = it
                onChange(it)
            },
            onValueChangeFinished = { prefs.edit().putFloat(ScrollMomentum.PREFERENCE, speed).apply() },
            modifier = Modifier.semantics { contentDescription = label })
    }
}

@Composable
internal fun FitWindowRow(fit: Boolean, onChange: (Boolean) -> Unit) {
    Row(Modifier.fillMaxWidth().heightIn(min = 48.dp), verticalAlignment = Alignment.CenterVertically) {
        Text(stringResource(R.string.mobile_fit_window), Modifier.weight(1f),
            style = MaterialTheme.typography.titleSmall)
        Switch(checked = fit, onCheckedChange = onChange)
    }
}

@Composable
private fun SelectionRow(icon: ImageVector, title: Int, labels: List<Int>, current: Int,
    subtitle: String? = null, select: (Int) -> Unit) {
    var open by remember { mutableStateOf(false) }
    Box {
        Row(Modifier.fillMaxWidth().heightIn(min = 48.dp).clickable { open = true },
            verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
            Column(Modifier.weight(1.3f)) {
                Text(stringResource(title), style = MaterialTheme.typography.titleSmall)
                if (subtitle != null) Text(subtitle, style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant)
            }
            Text(stringResource(labels[current]), Modifier.weight(1f),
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
                                Text(stringResource(label), Modifier.weight(1f), style = MaterialTheme.typography.bodyLarge)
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
