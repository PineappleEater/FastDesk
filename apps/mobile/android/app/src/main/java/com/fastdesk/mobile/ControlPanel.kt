package com.fastdesk.mobile

import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.MutableTransitionState
import androidx.compose.animation.core.VectorConverter
import androidx.compose.animation.core.spring
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.scaleIn
import androidx.compose.animation.scaleOut
import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.detectDragGestures
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import kotlinx.coroutines.Job
import kotlinx.coroutines.launch
import kotlin.math.roundToInt

/** The header owns the drag. The settings list retains all scroll gestures. */
@Composable
internal fun ControlPanel(
    title: String,
    subtitle: String,
    position: MutableState<Offset>,
    onDismiss: () -> Unit,
    content: @Composable ColumnScope.() -> Unit
) {
    val visible = remember { MutableTransitionState(false).also { it.targetState = true } }
    val close = { visible.targetState = false }
    val latestDismiss by rememberUpdatedState(onDismiss)
    val scope = rememberCoroutineScope()
    var settling by remember { mutableStateOf<Job?>(null) }
    LaunchedEffect(visible.isIdle, visible.currentState) {
        if (visible.isIdle && !visible.targetState) latestDismiss()
    }
    Dialog(onDismissRequest = close, properties = DialogProperties(usePlatformDefaultWidth = false)) {
        BoxWithConstraints(Modifier.fillMaxSize().safeDrawingPadding().padding(8.dp)) {
            Box(Modifier.matchParentSize().pointerInput(Unit) { detectTapGestures { close() } })
            val roomy = maxWidth >= 680.dp && maxHeight >= 600.dp
            val width = minOf(maxWidth, if (roomy) 480.dp else 380.dp, maxOf(320.dp, maxWidth - 48.dp))
            val height = minOf(maxHeight, if (roomy) 620.dp else 480.dp, maxOf(280.dp, maxHeight - 48.dp))
            val density = LocalDensity.current
            val roomX = (constraints.maxWidth - with(density) { width.roundToPx() }).coerceAtLeast(0)
            val roomY = (constraints.maxHeight - with(density) { height.roundToPx() }).coerceAtLeast(0)
            AnimatedVisibility(
                visibleState = visible,
                modifier = Modifier.absoluteOffset {
                    IntOffset((roomX * position.value.x).roundToInt(), (roomY * position.value.y).roundToInt())
                },
                enter = fadeIn() + scaleIn(initialScale = 0.96f),
                exit = fadeOut() + scaleOut(targetScale = 0.96f)
            ) {
                Surface(Modifier.size(width, height), shape = RoundedCornerShape(20.dp),
                    color = MaterialTheme.colorScheme.surface, shadowElevation = 8.dp) {
                    Column(Modifier.fillMaxSize().padding(horizontal = 16.dp)) {
                        Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
                            Column(Modifier.weight(1f).heightIn(min = 48.dp)
                                .pointerInput(roomX, roomY) {
                                    // Released, the panel rests at the nearer side.
                                    val settle = {
                                        val from = position.value
                                        val near = if (roomY > 0) 40.dp.toPx() / roomY else 0f
                                        val to = Offset(if (from.x < .5f) 0f else 1f,
                                            if (from.y < near) 0f else if (from.y > 1 - near) 1f else from.y)
                                        settling = scope.launch {
                                            if (android.animation.ValueAnimator.areAnimatorsEnabled()) {
                                                Animatable(from, Offset.VectorConverter)
                                                    .animateTo(to, spring(.82f, 380f, Offset(.001f, .001f))) { position.value = value }
                                            }
                                            position.value = to
                                        }
                                    }
                                    detectDragGestures(onDragStart = { settling?.cancel() },
                                        onDragEnd = settle, onDragCancel = settle) { change, delta ->
                                        change.consume()
                                        val p = position.value
                                        position.value = Offset(
                                            if (roomX > 0) (p.x + delta.x / roomX).coerceIn(0f, 1f) else p.x,
                                            if (roomY > 0) (p.y + delta.y / roomY).coerceIn(0f, 1f) else p.y
                                        )
                                    }
                                }.padding(vertical = 6.dp),
                                horizontalAlignment = Alignment.CenterHorizontally,
                                verticalArrangement = Arrangement.Center) {
                                Box(Modifier.size(32.dp, 4.dp).background(
                                    MaterialTheme.colorScheme.onSurfaceVariant.copy(alpha = .4f),
                                    RoundedCornerShape(2.dp)))
                                Text(title, maxLines = 1, overflow = TextOverflow.Ellipsis,
                                    style = MaterialTheme.typography.titleMedium)
                                if (height >= 400.dp) {
                                    Text(subtitle, maxLines = 1, overflow = TextOverflow.Ellipsis,
                                        style = MaterialTheme.typography.bodySmall,
                                        color = MaterialTheme.colorScheme.onSurfaceVariant)
                                }
                            }
                            TextButton(onClick = close) { Text(stringResource(R.string.control_done)) }
                        }
                        content()
                    }
                }
            }
        }
    }
}
