package com.fastdesk.mobile

import android.content.Context
import androidx.compose.foundation.clickable
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.ui.semantics.Role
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
    var quality by remember { mutableStateOf(prefs.getString("remote.quality", StreamPreset.BALANCED.name)) }
    Column(Modifier.fillMaxWidth()) {
        SelectionRow(Icons.Outlined.TouchApp, R.string.input_layout,
            TouchControlMode.entries.map { when (it) {
                TouchControlMode.DIRECT_TOUCH -> R.string.mobile_shortcuts_touch_mode
                TouchControlMode.TRACKPAD_RELATIVE -> R.string.mobile_pad_bottom_title
                TouchControlMode.FULL_TRACKPAD -> R.string.mobile_pad_full_title
            } }, TouchControlMode.entries.indexOfFirst { it.code == touch }.coerceAtLeast(0)) {
            touch = TouchControlMode.entries[it].code
            prefs.edit().putInt("remote.touch.layout", touch).apply()
        }
        HorizontalDivider(Modifier.padding(start = 34.dp))
        SelectionRow(Icons.Outlined.Tune, R.string.stream_quality,
            StreamPreset.entries.map { it.label }, StreamPreset.entries.indexOfFirst { it.name == quality }.coerceAtLeast(0)) {
            quality = StreamPreset.entries[it].name
            prefs.edit().putString("remote.quality", quality).apply()
        }
    }
}

@Composable
private fun SelectionRow(icon: ImageVector, title: Int, labels: List<Int>, current: Int, select: (Int) -> Unit) {
    var open by remember { mutableStateOf(false) }
    Box {
        Row(Modifier.fillMaxWidth().heightIn(min = 54.dp).clickable { open = true }.padding(horizontal = 4.dp),
            verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
            Icon(icon, null, Modifier.size(20.dp), tint = MaterialTheme.colorScheme.primary)
            Text(stringResource(title), Modifier.weight(1f), style = MaterialTheme.typography.bodyMedium,
                fontWeight = FontWeight.Medium)
            Text(stringResource(labels[current]), style = MaterialTheme.typography.bodyMedium,
                color = MaterialTheme.colorScheme.onSurfaceVariant)
            Icon(Icons.Outlined.UnfoldMore, null, Modifier.size(18.dp), tint = MaterialTheme.colorScheme.onSurfaceVariant)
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
