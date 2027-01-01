package com.fastdesk.mobile

import android.os.Build
import android.view.WindowManager
import androidx.compose.foundation.*
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.*
import androidx.compose.ui.graphics.*
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.ExpandMore
import androidx.compose.material.icons.outlined.ExpandLess
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.DialogWindowProvider

@Composable
internal fun isNight() = MaterialTheme.colorScheme.background.luminance() < 0.4f

/** The only three corner sizes. Round controls use CircleShape. */
internal object Corner {
    /** Chips and small pictures. */
    val small = RoundedCornerShape(8.dp)
    /** Tiles, cards and rows of buttons. */
    val medium = RoundedCornerShape(14.dp)
    /** Panels, sheets and the pad. */
    val large = RoundedCornerShape(24.dp)
}

/** A quiet fill for bars and controls beside the picture. */
@Composable
internal fun Modifier.glass(shape: Shape = Corner.medium, elevation: Dp = 0.dp): Modifier =
    shadow(elevation, shape, clip = false).clip(shape).background(MaterialTheme.colorScheme.surfaceVariant)

@Composable
private fun panelColor() = if (isNight()) Color(0xFF1E1F23) else Color(0xFFFAFAFC)

/** For controls over a picture that can have any color. */
@Composable
internal fun Modifier.remoteSurface(shape: Shape): Modifier =
    shadow(6.dp, shape, clip = false).clip(shape).background(panelColor())
        .border(0.5.dp, MaterialTheme.colorScheme.outlineVariant, shape)

@Composable
internal fun BrandTile(size: Dp) {
    Image(painterResource(R.drawable.fd_brand), null, Modifier.size(size))
}

@Composable
internal fun LensButton(onClick: () -> Unit, content: @Composable () -> Unit) {
    IconButton(onClick, Modifier.size(48.dp)) { content() }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun GlassSheet(onDismiss: () -> Unit, content: @Composable ColumnScope.() -> Unit) {
    val shape = RoundedCornerShape(topStart = 24.dp, topEnd = 24.dp)
    ModalBottomSheet(
        onDismissRequest = onDismiss, shape = shape,
        sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true),
        containerColor = Color.Transparent, contentColor = MaterialTheme.colorScheme.onSurface,
        scrimColor = Color(0x5C081327), dragHandle = null, contentWindowInsets = { WindowInsets(0) }
    ) {
        val view = LocalView.current
        val window = (view.parent as? DialogWindowProvider)?.window
        var blurred by remember(window) { mutableStateOf(false) }
        DisposableEffect(window) {
            if (Build.VERSION.SDK_INT >= 31 && window != null) {
                val wm = window.windowManager
                val listener = java.util.function.Consumer<Boolean> { enabled ->
                    blurred = enabled
                    if (enabled) {
                        window.addFlags(WindowManager.LayoutParams.FLAG_BLUR_BEHIND)
                        window.attributes = window.attributes.apply { blurBehindRadius = 36 }
                    } else window.clearFlags(WindowManager.LayoutParams.FLAG_BLUR_BEHIND)
                }
                wm.addCrossWindowBlurEnabledListener(listener)
                onDispose {
                    wm.removeCrossWindowBlurEnabledListener(listener)
                    window.clearFlags(WindowManager.LayoutParams.FLAG_BLUR_BEHIND)
                }
            } else onDispose {}
        }
        Column(Modifier.fillMaxWidth()
            .windowInsetsPadding(WindowInsets.safeDrawing.only(WindowInsetsSides.Top))
            .clip(shape)
            .background(panelColor().copy(alpha = if (blurred) .83f else 1f))
            // The sheet reaches the lower edge. Its content stays above the gesture bar, camera cutout, and keyboard.
            .windowInsetsPadding(WindowInsets.displayCutout.only(WindowInsetsSides.Horizontal))
            .navigationBarsPadding().imePadding()) {
            Box(Modifier.align(Alignment.CenterHorizontally).padding(vertical = if (androidx.compose.ui.platform.LocalConfiguration.current.screenHeightDp < 480) 5.dp else 10.dp)
                .size(36.dp, 4.dp).background(MaterialTheme.colorScheme.onSurface.copy(.22f), CircleShape))
            content()
        }
    }
}


@Composable
internal fun SettingsEntry(
    icon: androidx.compose.ui.graphics.vector.ImageVector, label: Int, expanded: Boolean, onClick: () -> Unit
) {
    Row(
        Modifier.fillMaxWidth().clip(Corner.small).clickable(onClick = onClick)
            .heightIn(min = 56.dp).padding(horizontal = 10.dp),
        verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(14.dp)
    ) {
        Icon(icon, null, tint = MaterialTheme.colorScheme.primary, modifier = Modifier.size(21.dp))
        Text(stringResource(label), Modifier.weight(1f), style = MaterialTheme.typography.bodyLarge)
        Icon(if (expanded) Icons.Outlined.ExpandLess else Icons.Outlined.ExpandMore,
            null, tint = MaterialTheme.colorScheme.onSurfaceVariant)
    }
}
