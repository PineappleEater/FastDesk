package com.fastdesk.mobile

import android.content.Context
import androidx.compose.foundation.clickable
import androidx.compose.foundation.background
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.foundation.layout.*
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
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
