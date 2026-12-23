package com.fastdesk.mobile

import android.view.HapticFeedbackConstants
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.background
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.KeyboardHide
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

internal enum class StickyState { OFF, ONE_SHOT, LOCKED }

/** Modifiers of the key bar. One tap holds for the next key, two quick taps or a long press lock. */
internal enum class StickyKey(val flag: Int, val vk: Int) {
    CTRL(MOD_CTRL, VK_LCONTROL), ALT(MOD_ALT, VK_LMENU), META(MOD_META, VK_LWIN), SHIFT(MOD_SHIFT, VK_LSHIFT);

    fun label(mac: Boolean) = when (this) {
        CTRL -> "Ctrl"
        ALT -> if (mac) "⌥" else "Alt"
        META -> if (mac) "⌘" else "Win"
        SHIFT -> "Shift"
    }
}

private sealed interface BarKey {
    data class Press(val label: String, val vk: Int, val modifiers: Int = 0) : BarKey
    data class Sticky(val key: StickyKey) : BarKey
    data object Copy : BarKey
    data object Paste : BarKey
    data object Function : BarKey
    data object Hide : BarKey
}

private fun page(function: Boolean, wide: Boolean): List<BarKey> {
    fun key(label: String, vk: Int) = BarKey.Press(label, vk, MOD_EXTENDED)
    if (function) {
        val keys = (1..12).map { BarKey.Press("F$it", 0x6F + it) } + key("Home", 0x24) + key("End", 0x23)
        return if (wide) keys + BarKey.Function + BarKey.Hide else keys + key("Ins", 0x2D) + BarKey.Function
    }
    val top = listOf(BarKey.Press("Esc", 0x1B), BarKey.Press("Tab", 0x09)) + StickyKey.entries.map { BarKey.Sticky(it) } + key("Del", 0x2E)
    val bottom = listOf(BarKey.Copy, BarKey.Paste, key("←", 0x25), key("↑", 0x26), key("↓", 0x28), key("→", 0x27),
        BarKey.Press("^C", 0x43, MOD_CTRL), BarKey.Function)
    return if (wide) top + bottom + BarKey.Hide else top + BarKey.Hide + bottom
}

/** The keys a phone keyboard lacks. They fill the width evenly and never scroll: two rows of
 * eight on a phone in portrait, one row of sixteen where there is room. */
@OptIn(ExperimentalFoundationApi::class)
@Composable
internal fun KeyboardBar(
    mac: Boolean, sticky: Map<StickyKey, StickyState>, composing: String?,
    press: (vk: Int, modifiers: Int) -> Unit, copy: () -> Unit, paste: () -> Unit, hide: () -> Unit,
    tapSticky: (StickyKey) -> Unit, holdSticky: (StickyKey) -> Unit, modifier: Modifier = Modifier
) {
    val view = LocalView.current
    val scheme = MaterialTheme.colorScheme
    var function by remember { mutableStateOf(false) }
    val density = LocalDensity.current
    // The keys below do not follow the text size either.
    CompositionLocalProvider(LocalDensity provides Density(density.density, 1f)) {
        BoxWithConstraints(modifier.fillMaxWidth().background(scheme.surface).padding(horizontal = 6.dp, vertical = 6.dp)) {
            val wide = maxWidth >= 640.dp
            Column(Modifier.then(if (composing != null) Modifier.alpha(0f).clearAndSetSemantics { } else Modifier),
                verticalArrangement = Arrangement.spacedBy(5.dp)) {
                page(function, wide).chunked(if (wide) 16 else 8).forEach { row ->
                    Row(horizontalArrangement = Arrangement.spacedBy(5.dp)) {
                        row.forEach { key ->
                            val state = (key as? BarKey.Sticky)?.let { sticky[it.key] } ?: StickyState.OFF
                            val on = state != StickyState.OFF || (key == BarKey.Function && function)
                            val spoken = when (key) {
                                BarKey.Hide -> words("收起键盘", "Hide keyboard")
                                is BarKey.Sticky -> if (mac && key.key == StickyKey.META) "Command" else null
                                else -> null
                            }
                            Box(Modifier.weight(1f).height(40.dp).clip(Corner.small)
                                .background(if (on) scheme.primary else scheme.surfaceVariant)
                                .combinedClickable(enabled = composing == null, role = Role.Button,
                                    onLongClick = (key as? BarKey.Sticky)?.let { { holdSticky(it.key) } }) {
                                    view.performHapticFeedback(HapticFeedbackConstants.KEYBOARD_TAP)
                                    when (key) {
                                        is BarKey.Press -> press(key.vk, key.modifiers)
                                        is BarKey.Sticky -> tapSticky(key.key)
                                        BarKey.Copy -> copy()
                                        BarKey.Paste -> paste()
                                        BarKey.Function -> function = !function
                                        BarKey.Hide -> hide()
                                    }
                                }.semantics {
                                    if (spoken != null) contentDescription = spoken
                                    if (state == StickyState.LOCKED) stateDescription = words("已锁定", "Locked")
                                    else if (on) stateDescription = words("已按下", "Held")
                                }, contentAlignment = Alignment.Center) {
                                val color = if (on) scheme.onPrimary else scheme.onSurface
                                if (key == BarKey.Hide) Icon(Icons.Outlined.KeyboardHide, null, Modifier.size(20.dp), tint = color)
                                else FitText(when (key) {
                                    is BarKey.Press -> key.label
                                    is BarKey.Sticky -> key.key.label(mac)
                                    BarKey.Copy -> words("复制", "Copy")
                                    BarKey.Paste -> words("粘贴", "Paste")
                                    else -> "Fn"
                                }, MaterialTheme.typography.labelLarge, Modifier.padding(horizontal = 2.dp), color)
                                if (state == StickyState.LOCKED) Box(Modifier.align(Alignment.BottomCenter).padding(bottom = 4.dp)
                                    .size(14.dp, 2.dp).background(color, CircleShape))
                            }
                        }
                    }
                }
            }
            // Letters of an unfinished Chinese or Japanese word. The text field itself is invisible,
            // and the keys have no use until the word is chosen, so the letters take their place.
            if (composing != null) Text(composing, Modifier.align(Alignment.CenterStart).padding(horizontal = 10.dp),
                fontSize = 20.sp, color = scheme.onSurface, maxLines = 1, overflow = TextOverflow.Ellipsis)
        }
    }
}
