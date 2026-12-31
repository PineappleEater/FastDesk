package com.fastdesk.mobile

import android.content.SharedPreferences
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.UnfoldMore
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp

/** What to call the device in the user's hand. */
@Composable
internal fun deviceWord() = if (LocalConfiguration.current.smallestScreenWidthDp >= 600) words("平板", "tablet") else words("手机", "phone")

/** One line that gets a little smaller before it is cut off. */
@Composable
internal fun FitText(text: String, style: TextStyle, modifier: Modifier = Modifier, color: Color = LocalContentColor.current) {
    val measurer = rememberTextMeasurer()
    BoxWithConstraints(modifier, contentAlignment = Alignment.Center) {
        val room = constraints.maxWidth
        val scale = remember(text, style, room) {
            val full = measurer.measure(text, style, maxLines = 1, softWrap = false).size.width
            if (full <= room) 1f else (room * 0.99f / full).coerceAtLeast(0.7f)
        }
        Text(text, style = style.copy(fontSize = style.fontSize * scale, letterSpacing = style.letterSpacing * scale),
            color = color, maxLines = 1, softWrap = false, overflow = TextOverflow.Ellipsis, textAlign = TextAlign.Center)
    }
}

/** A square of the panels: an icon, a name and, when [on], a filled background. */
@OptIn(ExperimentalFoundationApi::class)
@Composable
internal fun PanelTile(
    icon: ImageVector, title: String, modifier: Modifier = Modifier, on: Boolean? = null, enabled: Boolean = true,
    onHold: (() -> Unit)? = null, onClick: () -> Unit
) {
    val scheme = MaterialTheme.colorScheme
    Column(modifier.fillMaxWidth().heightIn(min = 64.dp).clip(Corner.medium)
        .background(if (on == true) scheme.primary else scheme.onSurface.copy(alpha = .08f))
        .combinedClickable(enabled, role = Role.Button, onLongClick = onHold, onClick = onClick)
        .semantics { if (on != null) stateDescription = if (on) words("已开启", "On") else words("已关闭", "Off") }
        .padding(horizontal = 4.dp, vertical = 8.dp),
        horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(5.dp, Alignment.CenterVertically)) {
        val color = if (on == true) scheme.onPrimary else scheme.onSurface
        Icon(icon, null, Modifier.size(22.dp), tint = color)
        FitText(title, MaterialTheme.typography.labelMedium, color = color)
    }
}

/** Two to four choices side by side. Large text gets more rows instead of shorter words. */
@Composable
internal fun Segments(labels: List<String>, selected: Int, modifier: Modifier = Modifier, select: (Int) -> Unit) {
    val scheme = MaterialTheme.colorScheme
    val fontScale = LocalDensity.current.fontScale
    BoxWithConstraints(modifier.fillMaxWidth()) {
        val effW = maxWidth.value / fontScale.coerceAtLeast(1f)
        val across = when {
            effW < 180f -> 1
            labels.size >= 3 && (fontScale >= 1.45f || effW < 235f) -> (labels.size + 1) / 2
            else -> labels.size
        }
        Column(Modifier.fillMaxWidth().selectableGroup().clip(Corner.medium)
            .background(scheme.onSurface.copy(alpha = .08f)).padding(3.dp)) {
            labels.indices.chunked(across).forEach { row ->
                Row {
                    row.forEach { index ->
                        val active = index == selected
                        Box(Modifier.weight(1f).heightIn(min = 44.dp).clip(Corner.medium)
                            .background(if (active) scheme.primary else Color.Transparent)
                            .selectable(active, role = Role.RadioButton) { select(index) }
                            .padding(horizontal = 4.dp, vertical = 6.dp), contentAlignment = Alignment.Center) {
                            FitText(labels[index], MaterialTheme.typography.labelLarge, color = if (active) scheme.onPrimary else scheme.onSurface)
                        }
                    }
                }
            }
        }
    }
}

/** A name, the current value, and a slider under both. */
@Composable
internal fun ValueSlider(title: String, value: String, modifier: Modifier = Modifier, control: @Composable (Modifier) -> Unit) {
    Column(modifier.fillMaxWidth()) {
        Row(Modifier.fillMaxWidth().clearAndSetSemantics { }) {
            Text(title, Modifier.weight(1f), style = MaterialTheme.typography.bodyMedium)
            Text(value, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
        }
        control(Modifier.semantics {
            contentDescription = title
            stateDescription = value
        })
    }
}

/** The speed of the input mode in use, on the home screen and while connected. The other modes keep theirs. */
@Composable
internal fun ScrollSpeedRow(mode: TouchControlMode, modifier: Modifier = Modifier, onChange: (Float) -> Unit = {}) =
    SpeedRow(words("滚动速度", "Scroll speed"), mode, ScrollSpeed.range, steps = 10, { ScrollSpeed.get(it, mode) },
        { prefs, speed -> ScrollSpeed.set(prefs, mode, speed) }, modifier, onChange)

/** The same for both trackpads. */
@Composable
internal fun PointerSpeedRow(modifier: Modifier = Modifier, onChange: (Float) -> Unit = {}) =
    SpeedRow(words("鼠标速度", "Mouse speed"), Unit, PointerSpeed.range, steps = 5, PointerSpeed::get, PointerSpeed::set, modifier, onChange)

@Composable
private fun SpeedRow(title: String, of: Any, range: ClosedFloatingPointRange<Float>, steps: Int, get: (SharedPreferences) -> Float,
                     set: (SharedPreferences, Float) -> Unit, modifier: Modifier, onChange: (Float) -> Unit) {
    val context = LocalContext.current
    val prefs = remember { context.getSharedPreferences("fastdesk_mobile", android.content.Context.MODE_PRIVATE) }
    var speed by remember(of) { mutableFloatStateOf(get(prefs)) }
    ValueSlider(title, java.text.DecimalFormat("0.##").format(speed) + "×", modifier) { spoken ->
        Slider(value = speed, valueRange = range, steps = steps,
            onValueChange = {
                speed = it
                onChange(it)
            },
            colors = SliderDefaults.colors(activeTickColor = Color.Transparent, inactiveTickColor = Color.Transparent),
            onValueChangeFinished = { set(prefs, speed) },
            modifier = spoken)
    }
}

/** A setting with a menu, in the text size and color of the panel. */
@Composable
internal fun PanelMenu(title: String, choices: List<String>, selected: Int, value: String = choices.getOrElse(selected) { "" }, select: (Int) -> Unit) {
    var open by remember { mutableStateOf(false) }
    val scheme = MaterialTheme.colorScheme
    val fontScale = LocalDensity.current.fontScale
    BoxWithConstraints(Modifier.fillMaxWidth()) {
        val stacked = maxWidth.value < 290f || fontScale >= 1.3f
        val rowContent: @Composable () -> Unit = {
            if (stacked) {
                Column(Modifier.fillMaxWidth().padding(vertical = 6.dp), verticalArrangement = Arrangement.spacedBy(2.dp)) {
                    Text(title, style = MaterialTheme.typography.bodyMedium)
                    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(4.dp)) {
                        Text(
                            value,
                            Modifier.weight(1f, fill = false),
                            style = MaterialTheme.typography.bodyMedium,
                            color = scheme.onSurfaceVariant,
                            maxLines = if (maxWidth.value < 180f) 3 else 1,
                            overflow = androidx.compose.ui.text.style.TextOverflow.Ellipsis
                        )
                        Icon(Icons.Outlined.UnfoldMore, null, Modifier.size(18.dp), tint = scheme.onSurfaceVariant)
                    }
                }
            } else {
                Row(Modifier.fillMaxWidth().heightIn(min = 48.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                    Text(title, Modifier.weight(1f), style = MaterialTheme.typography.bodyMedium, maxLines = 2)
                    Row(Modifier.widthIn(max = maxWidth * 0.56f), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(4.dp)) {
                        Text(value, Modifier.weight(1f, fill = false), style = MaterialTheme.typography.bodyMedium, color = scheme.onSurfaceVariant, maxLines = 1, overflow = androidx.compose.ui.text.style.TextOverflow.Ellipsis)
                        Icon(Icons.Outlined.UnfoldMore, null, Modifier.size(18.dp), tint = scheme.onSurfaceVariant)
                    }
                }
            }
        }
        Box(Modifier.fillMaxWidth().clip(Corner.small).clickable(role = Role.DropdownList) { open = true }) {
            rowContent()
            DropdownMenu(open, onDismissRequest = { open = false }) {
                choices.forEachIndexed { index, choice ->
                    DropdownMenuItem(modifier = Modifier.semantics { this.selected = index == selected },
                        text = { Text(choice, fontWeight = if (index == selected) FontWeight.SemiBold else FontWeight.Normal) },
                        onClick = {
                            open = false
                            if (index != selected) select(index)
                        })
                }
            }
        }
    }
}
