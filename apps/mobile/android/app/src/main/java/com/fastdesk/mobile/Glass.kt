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
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.*
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.ExpandMore
import androidx.compose.material.icons.outlined.ExpandLess
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.DialogWindowProvider

@Composable
internal fun isNight() = MaterialTheme.colorScheme.background.luminance() < 0.4f

// Paint the soft backdrop once at the root, independently of the video layer.
@Composable
internal fun DeskBackdrop() {
    val dark = isNight()
    val paper = MaterialTheme.colorScheme.background
    Canvas(Modifier.fillMaxSize().background(paper)) {
        val w = size.width
        val h = size.height
        fun pool(at: Offset, radius: Float, color: Color) {
            drawRect(Brush.radialGradient(listOf(color, color.copy(alpha = 0f)), at, radius))
        }
        val span = minOf(w, h)
        pool(Offset(w, 0f), span * 1.1f, if (dark) Color(0xFF173C69) else Color(0xFF8CC5FF))
        pool(Offset(w * .12f, h * .42f), span * .88f, if (dark) Color(0xB3164455) else Color(0xC798E6FA))
        pool(Offset(w, h * .78f), span * .86f, if (dark) Color(0x991F2656) else Color(0xBFBDC7FF))
        // Two curved light bands echo the intersecting planes in the app mark.
        fun wave(y: Float, bend: Float, opacity: Float) {
            val path = Path().apply {
                moveTo(0f, y)
                cubicTo(w * .48f, y + bend, w * .76f, y - bend, w, y - bend * 1.3f)
                lineTo(w, h)
                lineTo(0f, h)
                close()
            }
            drawPath(path, Brush.linearGradient(
                listOf(Color.White.copy(alpha = opacity), Color.White.copy(alpha = 0f)),
                Offset(w * .5f, y - bend), Offset(w * .56f, y + span * .34f)
            ))
        }
        wave(h * .39f, span * .25f, if (dark) .065f else .44f)
        wave(h * .55f, span * .27f, if (dark) .05f else .36f)
    }
}

@Composable
internal fun Modifier.glass(
    shape: Shape = RoundedCornerShape(26.dp),
    overVideo: Boolean = false,
    elevation: Dp = 10.dp,
): Modifier {
    val dark = overVideo || isNight()
    val fill = when {
        overVideo -> listOf(Color(0xD624354B), Color(0xB90A1123))
        dark -> listOf(Color(0xBE31435C), Color(0xB4151E32))
        else -> listOf(Color(0xCFFFFFFF), Color(0x88F8FCFF))
    }
    val rim = Brush.linearGradient(listOf(
        Color.White.copy(alpha = if (dark) .38f else 1f),
        Color.White.copy(alpha = if (dark) .06f else .26f),
        Color.White.copy(alpha = if (dark) .15f else .64f)
    ))
    return this.shadow(elevation, shape, clip = false, ambientColor = Color(0x38223969),
        spotColor = Color(0x37243D68))
        .clip(shape)
        .background(Brush.linearGradient(fill))
        .drawWithCache {
            val gloss = Brush.radialGradient(
                listOf(Color.White.copy(alpha = if (dark) .08f else .42f), Color.Transparent),
                center = Offset(size.width * .24f, 0f), radius = size.width * .73f
            )
            onDrawBehind { drawRect(gloss) }
        }
        .border(1.dp, rim, shape)
}

@Composable
internal fun BrandTile(size: Dp) {
    val shape = RoundedCornerShape(size * .27f)
    Box(Modifier.size(size).shadow(12.dp, shape, spotColor = Color(0x50254B89))
        .background(Brush.linearGradient(listOf(Color.White, Color(0xFFEEF5FF))), shape)
        .border(1.dp, Color.White, shape), contentAlignment = Alignment.Center) {
        Image(painterResource(R.drawable.fd_brand), null, Modifier.fillMaxSize(.85f))
    }
}

@Composable
internal fun LensButton(onClick: () -> Unit, content: @Composable () -> Unit) {
    IconButton(onClick, Modifier.size(48.dp)) {
        Box(Modifier.size(40.dp).glass(CircleShape, elevation = 4.dp), contentAlignment = Alignment.Center) {
            content()
        }
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun GlassSheet(onDismiss: () -> Unit, content: @Composable ColumnScope.() -> Unit) {
    val dark = isNight()
    val shape = RoundedCornerShape(topStart = 32.dp, topEnd = 32.dp)
    ModalBottomSheet(
        onDismissRequest = onDismiss, shape = shape,
        sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true),
        containerColor = Color.Transparent, contentColor = MaterialTheme.colorScheme.onSurface,
        scrimColor = Color(0x5C081327), dragHandle = null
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
        Column(Modifier.fillMaxWidth().clip(shape)
            .background((if (dark) Color(0xFF101B2A) else Color(0xFFE6F0FC)).copy(alpha = if (blurred) .76f else .96f))
            .glass(shape, elevation = 0.dp)) {
            Box(Modifier.align(Alignment.CenterHorizontally).padding(vertical = 12.dp)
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
        Modifier.fillMaxWidth().clip(RoundedCornerShape(16.dp)).clickable(onClick = onClick)
            .heightIn(min = 56.dp).padding(horizontal = 10.dp),
        verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(14.dp)
    ) {
        Icon(icon, null, tint = MaterialTheme.colorScheme.primary, modifier = Modifier.size(21.dp))
        Text(stringResource(label), Modifier.weight(1f), style = MaterialTheme.typography.bodyLarge)
        Icon(if (expanded) Icons.Outlined.ExpandLess else Icons.Outlined.ExpandMore,
            null, tint = MaterialTheme.colorScheme.onSurfaceVariant)
    }
}
