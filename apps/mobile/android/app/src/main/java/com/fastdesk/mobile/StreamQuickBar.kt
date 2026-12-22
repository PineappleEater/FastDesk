package com.fastdesk.mobile

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.Check
import androidx.compose.material.icons.outlined.Monitor
import androidx.compose.material.icons.outlined.Settings
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.layout.Layout
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.dp

internal val StreamChrome = Color(0xF21D2026)
private val shortcutTarget = 48.dp
private val itemInset = 4.dp
private val barInset = 6.dp
private val itemGap = 2.dp

@Composable
internal fun quickBarLabelWidths(vararg labels: String): List<Int> {
    val measure = rememberTextMeasurer()
    val style = MaterialTheme.typography.labelSmall.copy(fontWeight = FontWeight.SemiBold)
    return with(LocalDensity.current) {
        labels.map { label ->
            val textWidth = measure.measure(AnnotatedString(label), style, softWrap = false).size.width
            (textWidth + itemInset.roundToPx() * 2).coerceAtLeast(shortcutTarget.roundToPx())
        }
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
internal fun StreamQuickBar(
    labelWidths: List<Int>,
    ballTop: Int,
    ballSize: Int,
    ballLeft: Int,
    route: String,
    lens: VideoLens? = null,
    content: @Composable () -> Unit
) {
    Layout(
        modifier = Modifier.fillMaxSize(),
        content = {
            Surface(
                color = Color.Transparent, contentColor = Color.White,
                modifier = Modifier.videoGlass(lens, RoundedCornerShape(14.dp))
            ) {
                Column(Modifier.padding(horizontal = barInset, vertical = 5.dp)) {
                    Text(
                        route,
                        modifier = Modifier.fillMaxWidth(),
                        style = MaterialTheme.typography.labelSmall,
                        color = Color.White.copy(alpha = 0.9f),
                        textAlign = TextAlign.Center
                    )
                    // Wrap whole controls instead of breaking the last letter of a
                    // translated label onto a second line at large font scales.
                    FlowRow(
                        modifier = Modifier.fillMaxWidth(),
                        horizontalArrangement = Arrangement.spacedBy(itemGap, Alignment.CenterHorizontally),
                        verticalArrangement = Arrangement.spacedBy(itemGap)
                    ) {
                        content()
                    }
                }
            }
        }
    ) { children, constraints ->
        val margin = 10.dp.roundToPx()
        val gap = 8.dp.roundToPx()
        val width = constraints.maxWidth
        val height = constraints.maxHeight
        val fullWidth = (width - 2 * margin).coerceAtLeast(0)
        val sideWidth = (fullWidth - ballSize - gap).coerceAtLeast(0)
        val preferredWidth = labelWidths.sum() + 2 * barInset.roundToPx() +
            (labelWidths.size - 1).coerceAtLeast(0) * itemGap.roundToPx()
        val left = ballLeft - gap - margin
        val right = width - margin - gap - ballLeft - ballSize
        val fitsBeside = preferredWidth <= maxOf(left, right)
        val availableWidth = if (fitsBeside) sideWidth else fullWidth
        val barWidth = preferredWidth.coerceAtMost(availableWidth)
        val bar = children.single().measure(
            Constraints(minWidth = barWidth, maxWidth = barWidth, maxHeight = height)
        )

        val above = ballTop - bar.height - gap
        val below = ballTop + ballSize + gap
        val yMargin = margin.coerceAtMost((height - bar.height) / 2)
        val y = when {
            fitsBeside -> ballTop + (ballSize - bar.height) / 2
            below + bar.height <= height - margin -> below
            above >= margin -> above
            ballTop > height - (ballTop + ballSize) -> above
            else -> below
        }.coerceIn(yMargin, height - bar.height - yMargin)
        val x = when {
            fitsBeside && left >= right -> ballLeft - gap - bar.width
            fitsBeside -> ballLeft + ballSize + gap
            else -> ballLeft + (ballSize - bar.width) / 2
        }.coerceIn(0, (width - bar.width).coerceAtLeast(0))
        layout(width, height) { bar.place(x, y) }
    }
}

@Composable
internal fun QuickBarActionItem(
    modifier: Modifier = Modifier,
    icon: ImageVector,
    label: String,
    active: Boolean = false,
    spokenState: String? = null,
    onClick: () -> Unit
) {
    val background = if (active) Color.White.copy(alpha = 0.16f) else Color.Transparent
    Column(
        modifier = modifier
            .sizeIn(minWidth = shortcutTarget, minHeight = shortcutTarget)
            .clip(RoundedCornerShape(12.dp))
            .background(background)
            .semantics {
                if (active) selected = true
                if (spokenState != null) stateDescription = spokenState
            }
            .clickable(role = Role.Button, onClick = onClick)
            .padding(horizontal = itemInset, vertical = 5.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(2.dp, Alignment.CenterVertically)
    ) {
        Icon(icon, contentDescription = null, tint = Color.White, modifier = Modifier.size(18.dp))
        Text(
            text = label,
            color = Color.White,
            style = MaterialTheme.typography.labelSmall,
            fontWeight = if (active) FontWeight.SemiBold else FontWeight.Normal,
            textAlign = TextAlign.Center
        )
    }
}

@Composable
internal fun DisplayShortcut(
    label: String,
    supported: Boolean,
    switching: Boolean,
    canPreview: Boolean,
    onOverview: (CoreDisplaysSnapshotResp) -> Unit,
    onSelect: (RemoteDisplayInfo) -> Unit,
    onSettings: () -> Unit
) {
    var expanded by remember { mutableStateOf(false) }
    Box {
        IconButton(onClick = { expanded = true }, enabled = !switching,
            modifier = Modifier.size(48.dp).glass(CircleShape, overVideo = true)) {
            Icon(Icons.Outlined.Monitor, label, tint = Color.White)
        }
        if (expanded) {
            // Read the control channel's cached list only when the menu opens.
            val snapshot = remember(supported) {
                if (supported) runCatching {
                    NativeCore.json.decodeFromString(CoreDisplaysSnapshotResp.serializer(), NativeCore.coreGetDisplays())
                }.getOrNull()?.takeIf { it.ok && it.active } else null
            }
            DropdownMenu(expanded = true, onDismissRequest = { expanded = false }) {
                if (snapshot == null || snapshot.displays.isEmpty()) {
                    DropdownMenuItem(text = {
                        Text(stringResource(if (supported) R.string.mobile_screen_empty else R.string.mobile_screen_unsupported))
                    }, enabled = false, onClick = {})
                } else {
                    if (canPreview && snapshot.visibleDisplays.size > 1) {
                        DropdownMenuItem(text = { Text(stringResource(R.string.mobile_all_displays)) },
                            leadingIcon = { Icon(Icons.Outlined.Monitor, null) },
                            onClick = { expanded = false; onOverview(snapshot) })
                    }
                    snapshot.displays.forEach { display ->
                        val current = display.id == snapshot.active_display_id
                        DropdownMenuItem(
                            text = {
                                Column {
                                    Text(display.name.ifBlank { display.id })
                                    Text("${display.width} × ${display.height}", style = MaterialTheme.typography.bodySmall)
                                }
                            },
                            leadingIcon = { Icon(if (current) Icons.Outlined.Check else Icons.Outlined.Monitor, null) },
                            enabled = !current && display.enabled && display.id.isNotEmpty(),
                            onClick = { expanded = false; onSelect(display) }
                        )
                    }
                }
                DropdownMenuItem(
                    text = { Text(stringResource(R.string.mobile_display_settings)) },
                    leadingIcon = { Icon(Icons.Outlined.Settings, null) },
                    onClick = { expanded = false; onSettings() })
            }
        }
    }
}
