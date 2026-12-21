package com.fastdesk.mobile

import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp

private data class TopAction(val icon: ImageVector, val label: Int, val invoke: () -> Unit)

@Composable
private fun TopActionButton(action: TopAction) {
    IconButton(onClick = action.invoke, modifier = Modifier.size(48.dp)) {
        Icon(action.icon, stringResource(action.label), modifier = Modifier.size(20.dp))
    }
}

@Composable
internal fun StreamTopBar(
    modifier: Modifier,
    hostname: String,
    route: String,
    telemetry: String,
    locked: Boolean,
    zoomed: Boolean,
    onUnlock: () -> Unit,
    onReset: () -> Unit,
    onTerminal: () -> Unit,
    onFiles: () -> Unit,
    onClipboard: () -> Unit,
    onControls: () -> Unit,
    onDisconnect: () -> Unit,
    onHide: () -> Unit,
    lens: VideoLens? = null
) {
    Surface(
        color = Color.Transparent,
        contentColor = Color.White,
        shape = RoundedCornerShape(14.dp),
        modifier = modifier.widthIn(max = 920.dp).fillMaxWidth().videoGlass(lens, RoundedCornerShape(14.dp))
    ) {
        BoxWithConstraints {
            val actions = buildList {
                if (locked) add(TopAction(Icons.Outlined.LockOpen, R.string.mobile_device_unlock, onUnlock))
                if (zoomed) add(TopAction(Icons.Outlined.ZoomOutMap, R.string.mobile_reset_zoom, onReset))
                add(TopAction(Icons.Outlined.Terminal, R.string.mobile_action_terminal, onTerminal))
                add(TopAction(Icons.Outlined.Folder, R.string.mobile_action_files, onFiles))
                add(TopAction(Icons.Outlined.ContentPaste, R.string.mobile_action_clipboard, onClipboard))
            }
            val expanded = maxWidth >= 320.dp * LocalDensity.current.fontScale + 48.dp * (actions.size + 3)
            Row(
                modifier = Modifier.padding(horizontal = 8.dp, vertical = 4.dp),
                verticalAlignment = Alignment.CenterVertically
            ) {
                TopActionButton(TopAction(Icons.Outlined.PowerSettingsNew, R.string.mobile_shortcuts_disconnect, onDisconnect))
                Column(Modifier.weight(1f).padding(horizontal = 4.dp)) {
                    Text(
                        hostname, style = MaterialTheme.typography.titleSmall, fontWeight = FontWeight.SemiBold,
                        maxLines = 1, overflow = TextOverflow.Ellipsis
                    )
                    Text(
                        if (expanded) "$route · $telemetry" else route,
                        style = MaterialTheme.typography.bodySmall,
                        color = Color.White.copy(alpha = 0.80f),
                        maxLines = if (expanded) 1 else 2,
                        overflow = TextOverflow.Ellipsis
                    )
                }
                if (expanded) {
                    actions.forEach { TopActionButton(it) }
                } else {
                    var open by remember { mutableStateOf(false) }
                    Box {
                        TopActionButton(TopAction(Icons.Outlined.MoreHoriz, R.string.mobile_shortcuts_more) { open = true })
                        DropdownMenu(expanded = open, onDismissRequest = { open = false }) {
                            Column(Modifier.padding(horizontal = 16.dp, vertical = 8.dp)) {
                                Text(hostname, style = MaterialTheme.typography.titleSmall)
                                Text(route, style = MaterialTheme.typography.bodySmall)
                                Text(telemetry, style = MaterialTheme.typography.bodySmall)
                            }
                            HorizontalDivider()
                            actions.forEach { action ->
                                DropdownMenuItem(
                                    text = { Text(stringResource(action.label)) },
                                    leadingIcon = { Icon(action.icon, null) },
                                    onClick = { open = false; action.invoke() }
                                )
                            }
                        }
                    }
                }
                TopActionButton(TopAction(Icons.Outlined.Tune, R.string.mobile_shortcuts_control_center, onControls))
                TopActionButton(TopAction(Icons.Outlined.KeyboardArrowUp, R.string.mobile_hide_hud, onHide))
            }
        }
    }
}
