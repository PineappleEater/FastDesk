package com.fastdesk.mobile

import android.view.MotionEvent
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.*
import androidx.compose.material3.*
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.AbsoluteAlignment
import androidx.compose.ui.Alignment
import androidx.compose.ui.ExperimentalComposeUiApi
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.input.pointer.pointerInteropFilter
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalView

@OptIn(ExperimentalComposeUiApi::class)
@Composable
internal fun StreamTouchControls(
    viewport: Modifier,
    pad: TrackpadLayout,
    mode: TouchControlMode,
    wide: Boolean,
    topBar: Boolean,
    zoomed: Boolean,
    holding: Boolean,
    rotate: () -> Unit,
    keyboard: () -> Unit,
    hold: () -> Unit,
    strip: (MotionEvent) -> Boolean,
    fit: () -> Unit
) {
    BoxWithConstraints(viewport) {
        val availableWidth = maxWidth
        val holdText = stringResource(if (holding) R.string.mobile_pad_release else R.string.mobile_pad_hold)
        val fitText = stringResource(if (zoomed) R.string.mobile_reset_zoom else R.string.mobile_fill_video)
        val keyboardText = stringResource(R.string.mobile_shortcuts_keyboard)
        val rotateText = stringResource(if (wide) R.string.mobile_portrait else R.string.mobile_landscape)
        if (pad.visible) {
            val dock = if (wide) Modifier.width(pad.right.dp).fillMaxHeight()
                else Modifier.fillMaxWidth().height(pad.bottom.dp)
            val gap = if (!wide) 0.dp else minOf(if (topBar) 124.dp else 60.dp,
                (maxHeight - 64.dp).coerceAtLeast(0.dp))
            Row(dock.align(AbsoluteAlignment.BottomRight)
                .padding(horizontal = if (wide) 10.dp else 12.dp, vertical = 8.dp),
                horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                // The underlying input view owns the pad, apart from the scroll strip.
                Box(Modifier.weight(1f).fillMaxHeight().glass(RoundedCornerShape(12.dp), overVideo = true))
                Box(Modifier.width(48.dp).fillMaxHeight().padding(top = gap)
                    .glass(CircleShape, overVideo = true)
                    .pointerInteropFilter { strip(it) }, contentAlignment = Alignment.Center) {
                    Icon(Icons.Outlined.SwapVert, stringResource(R.string.mobile_pad_scroll), tint = Color.White)
                }
            }
        }
        val rotateButton: @Composable () -> Unit = {
            FilledTonalIconButton(onClick = rotate, modifier = Modifier.size(48.dp)) {
                Icon(if (wide) Icons.Outlined.RotateLeft else Icons.Outlined.RotateRight,
                    rotateText, modifier = Modifier.size(21.dp))
            }
        }
        val fitButton: @Composable () -> Unit = {
            FilledTonalIconButton(onClick = fit) {
                Icon(if (zoomed) Icons.Outlined.ZoomOutMap else Icons.Outlined.ZoomIn, fitText)
            }
        }
        val keyboardButton: @Composable () -> Unit = {
            FilledTonalIconButton(onClick = keyboard) { Icon(Icons.Outlined.Keyboard, keyboardText) }
        }
        val holdButton: @Composable () -> Unit = {
            FilledTonalIconToggleButton(checked = holding, onCheckedChange = { hold() }) {
                Icon(if (holding) Icons.Outlined.PanTool else Icons.Outlined.TouchApp, holdText)
            }
        }
        if (wide) {
            val density = LocalDensity.current
            val view = LocalView.current
            val leftCutouts = if (android.os.Build.VERSION.SDK_INT >= 28) {
                view.rootWindowInsets?.displayCutout?.boundingRects.orEmpty().filter {
                    it.left < with(density) { 64.dp.roundToPx() }
                }
            } else emptyList()
            val height = with(density) { maxHeight.roundToPx() }
            val reserved = with(density) { 124.dp.roundToPx() }
            val clearEnds = leftCutouts.none { it.top < reserved || it.bottom > height - reserved }
            val margin = with(density) { (leftCutouts.maxOfOrNull { it.right } ?: 0).toDp() }
            val group: @Composable (Boolean, Boolean) -> Unit = { top, bottom ->
                Column(Modifier.width(52.dp).glass(RoundedCornerShape(26.dp), overVideo = true)
                    .verticalScroll(rememberScrollState()).padding(vertical = 4.dp),
                    horizontalAlignment = Alignment.CenterHorizontally) {
                    CompositionLocalProvider(LocalContentColor provides Color.White) {
                        if (top) {
                            IconButton(onClick = rotate) {
                                Icon(Icons.Outlined.RotateLeft, rotateText, Modifier.size(21.dp))
                            }
                            IconButton(onClick = fit) {
                                Icon(if (zoomed) Icons.Outlined.ZoomOutMap else Icons.Outlined.ZoomIn, fitText,
                                    Modifier.size(21.dp))
                            }
                        }
                        if (bottom) {
                            IconButton(onClick = keyboard) {
                                Icon(Icons.Outlined.Keyboard, keyboardText, Modifier.size(21.dp))
                            }
                            if (mode != TouchControlMode.DIRECT_TOUCH) {
                                IconToggleButton(checked = holding, onCheckedChange = { hold() }) {
                                    Icon(if (holding) Icons.Outlined.PanTool else Icons.Outlined.TouchApp,
                                        holdText, Modifier.size(21.dp),
                                        tint = if (holding) MaterialTheme.colorScheme.primaryContainer else Color.White)
                                }
                            }
                        }
                    }
                }
            }
            if (maxHeight >= 344.dp) {
                Column(Modifier.align(AbsoluteAlignment.CenterLeft).fillMaxHeight()
                    .absolutePadding(left = if (clearEnds) 0.dp else margin, top = 20.dp, bottom = 20.dp)
                    .width(64.dp), verticalArrangement = Arrangement.SpaceBetween,
                    horizontalAlignment = Alignment.CenterHorizontally) {
                    group(true, false)
                    group(false, true)
                }
            } else {
                Box(Modifier.align(AbsoluteAlignment.CenterLeft).absolutePadding(left = margin)
                    .width(64.dp).padding(top = if (topBar) 56.dp else 0.dp),
                    contentAlignment = Alignment.Center) { group(true, true) }
            }
        } else if (pad.visible) {
            Row(Modifier.align(Alignment.BottomStart).fillMaxWidth()
                .padding(start = 16.dp, end = 122.dp, bottom = 10.dp),
                horizontalArrangement = Arrangement.spacedBy(6.dp),
                verticalAlignment = Alignment.CenterVertically) {
                rotateButton()
                fitButton()
                if (availableWidth >= 364.dp) keyboardButton()
                Spacer(Modifier.weight(1f))
                if (availableWidth >= 448.dp) {
                    FilledTonalButton(onClick = hold) { Text(holdText, maxLines = 1) }
                } else {
                    holdButton()
                }
                Spacer(Modifier.weight(1f))
            }
        } else {
            Box(Modifier.align(Alignment.BottomStart).padding(start = 12.dp, bottom = 10.dp)) {
                rotateButton()
            }
            if (mode == TouchControlMode.FULL_TRACKPAD) {
                FilledTonalButton(onClick = hold, modifier = Modifier.align(Alignment.BottomCenter)
                    .padding(bottom = 10.dp)) { Text(holdText) }
            }
        }
    }
}
