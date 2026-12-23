package com.fastdesk.mobile

import android.os.SystemClock
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import android.graphics.Bitmap
import android.os.Build
import androidx.compose.foundation.Image
import androidx.compose.ui.draw.blur
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.layout.ContentScale
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.delay
import kotlinx.serialization.Serializable
import java.util.Locale

@Serializable
data class ConnectionEvent(val ms: Long, val kind: String, val detail: String = "")

// Shared by the picker and stream screen for this request only.
class ConnectionTrace(val name: String, preview: Bitmap? = null) {
    var backdrop by mutableStateOf(preview)
    var events by mutableStateOf(listOf(ConnectionEvent(0, "probe")))
        private set
    var selected by mutableStateOf<TunnelConnectResp?>(null)
        private set
    private var start = SystemClock.elapsedRealtime()
    private var base: Long? = null

    init { last = this }

    private var consumed = 0
    fun elapsed() = SystemClock.elapsedRealtime() - start

    fun selected(tunnel: TunnelConnectResp) {
        selected = tunnel
        events += listOf(ConnectionEvent(elapsed(), "route"), ConnectionEvent(elapsed(), "health"))
    }

    fun beginStream() {
        if (base != null) {
            backdrop = null
            start = SystemClock.elapsedRealtime()
            events = emptyList()
        }
        base = elapsed()
        consumed = 0
    }

    fun observe(status: StreamStatusResp) {
        val offset = base ?: return
        val marks = status.connection_events
        if (marks.size <= consumed) return
        events += marks.drop(consumed).map { it.copy(ms = offset + it.ms) }
        consumed = marks.size
    }

    fun failed() {
        backdrop = null
        if (events.lastOrNull()?.kind != "failed") events += ConnectionEvent(elapsed(), "failed")
    }

    companion object {
        /** Settings shows the steps of the latest connection until the app closes. */
        var last by mutableStateOf<ConnectionTrace?>(null)
            private set
    }
}

private val TraceOpacity = listOf(1f, .78f, .56f, .36f, .22f, 0f)

@Composable
private fun ConnectionRow(event: ConnectionEvent, route: String, history: Boolean = false) {
    val (icon, label, detail) = when (event.kind) {
        "probe" -> Triple("·", R.string.trace_probe, "")
        "route" -> Triple("✓", R.string.trace_route, route)
        "health" -> Triple("↑", R.string.trace_health, "")
        "dial" -> Triple("↑", R.string.trace_dial, "")
        "quic" -> Triple("✓", R.string.trace_quic, "")
        "client_hello" -> Triple("↑", R.string.trace_client, "")
        "server_hello" -> Triple("↓", R.string.trace_server, "")
        "quality" -> Triple("✓", R.string.trace_quality, event.detail)
        "display" -> Triple("✓", R.string.trace_display, event.detail)
        "wait_video" -> Triple("·", R.string.trace_keyframe, "")
        "video" -> Triple("↓", R.string.trace_video, event.detail)
        "fallback" -> Triple("·", R.string.trace_fallback, "")
        "pairing" -> Triple("·", R.string.trace_pairing, "")
        "legacy_verified" -> Triple("✓", R.string.trace_verified, "")
        "legacy_decode" -> Triple("·", R.string.trace_legacy, "")
        "failed" -> Triple("!", R.string.trace_failed, "")
        else -> Triple("·", R.string.trace_connecting, "")
    }
    val subtle = MaterialTheme.colorScheme.onSurfaceVariant
    val lines = if (history) Int.MAX_VALUE else 1
    Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(7.dp),
        verticalAlignment = Alignment.CenterVertically) {
        Text(String.format(Locale.ROOT, "%.3f", event.ms / 1000.0), color = subtle, fontSize = 12.sp,
            fontFamily = FontFamily.Monospace, maxLines = 1)
        Text(icon, color = MaterialTheme.colorScheme.primary,
            modifier = Modifier.width(14.dp), fontSize = 14.sp)
        Text(stringResource(label), modifier = Modifier.weight(1f), maxLines = lines, overflow = TextOverflow.Ellipsis,
            fontSize = 14.sp, color = MaterialTheme.colorScheme.onSurface)
        // The exact video format is for the record, not for someone who waits.
        if (detail.isNotEmpty() && (history || event.kind != "quality")) Text(detail, modifier = Modifier.widthIn(max = 132.dp), maxLines = lines,
            overflow = TextOverflow.Ellipsis, fontSize = 12.sp, color = subtle, fontFamily = FontFamily.Monospace)
    }
}

@Composable
private fun initialRoute(trace: ConnectionTrace): String {
    val tunnel = trace.selected ?: return ""
    return mobileRouteLabel(tunnel.link_mode, tunnel.rtt_ms.takeIf { it > 0 })
}

@Composable
private fun Elapsed(trace: ConnectionTrace) {
    var ms by remember(trace) { mutableLongStateOf(trace.elapsed()) }
    LaunchedEffect(trace) {
        while (true) { delay(100); ms = trace.elapsed() }
    }
    Text(String.format(Locale.ROOT, "%.2f s", ms / 1000.0), fontFamily = FontFamily.Monospace,
        fontSize = 13.sp, color = MaterialTheme.colorScheme.onSurfaceVariant)
}

@Composable
fun ConnectionTimeline(trace: ConnectionTrace, route: String = "") {
    val initial = initialRoute(trace)
    val link = route.ifBlank { initial }
    val events = trace.events
    val title = when (events.lastOrNull()?.kind) {
        "probe" -> R.string.trace_finding
        "health" -> R.string.trace_checking
        "quic", "client_hello", "pairing" -> R.string.trace_verifying
        "server_hello", "quality", "display", "legacy_verified" -> R.string.trace_negotiating
        "wait_video", "legacy_decode" -> R.string.trace_waiting
        "video" -> R.string.trace_decoding
        else -> R.string.trace_connecting
    }
    val scheme = MaterialTheme.colorScheme
    Box(Modifier.fillMaxSize().background(scheme.background)) {
        if (Build.VERSION.SDK_INT >= 31) {
            trace.backdrop?.let {
                Image(it.asImageBitmap(), null, Modifier.fillMaxSize().blur(12.dp),
                    contentScale = ContentScale.Crop, alpha = .72f)
            }
        }
        BoxWithConstraints(Modifier.fillMaxSize().safeDrawingPadding().padding(horizontal = 14.dp),
            contentAlignment = Alignment.Center) {
            val compact = maxHeight < 420.dp
            val line = if (compact) 32.dp else 35.dp
            val wide = maxWidth >= 612.dp && !compact
            val count = ((maxHeight - 144.dp) / line).toInt().coerceIn(1, if (wide) 5 else 4)
            val shape = Corner.medium
            Column(Modifier.widthIn(max = if (wide) 460.dp else 420.dp).fillMaxWidth()
                .background(if (trace.backdrop != null && Build.VERSION.SDK_INT >= 31)
                    scheme.surface.copy(alpha = .94f) else scheme.surfaceVariant, shape)
                .padding(horizontal = if (maxWidth < 332.dp) 12.dp else 18.dp,
                    vertical = if (compact) 12.dp else 16.dp),
                verticalArrangement = Arrangement.spacedBy(if (compact) 6.dp else 10.dp)) {
                Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                    CircularProgressIndicator(Modifier.size(16.dp), strokeWidth = 2.dp)
                    Text(stringResource(title), fontSize = 16.sp, color = scheme.onSurface,
                        fontWeight = FontWeight.SemiBold, maxLines = 1, overflow = TextOverflow.Ellipsis,
                        modifier = Modifier.weight(1f).semantics { liveRegion = LiveRegionMode.Polite })
                    Elapsed(trace)
                }
                Box(Modifier.fillMaxWidth().height(line * count).clipToBounds(), contentAlignment = Alignment.BottomStart) {
                    for (index in maxOf(0, events.size - count - 1) until events.size) {
                        key(index, events[index]) {
                            val age = events.lastIndex - index
                            var visible by remember { mutableStateOf(false) }
                            LaunchedEffect(Unit) { visible = true }
                            val offset by animateFloatAsState(if (visible) -age.toFloat() else .3f - age,
                                tween(170), label = "position")
                            val opacity by animateFloatAsState(if (visible) TraceOpacity[age] else 0f,
                                tween(170), label = "opacity")
                            Box(Modifier.height(line).graphicsLayer {
                                translationY = offset * size.height
                                alpha = opacity
                            }, contentAlignment = Alignment.CenterStart) {
                                ConnectionRow(events[index], initial)
                            }
                        }
                    }
                }
                HorizontalDivider(color = scheme.outlineVariant.copy(alpha = .55f))
                Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(7.dp)) {
                    Box(Modifier.size(6.dp).background(if (link.isBlank()) scheme.outline else Color(0xFF39B86F), CircleShape))
                    Text(link.ifBlank { stringResource(R.string.trace_auto) }, fontSize = 13.sp,
                        maxLines = 1, color = scheme.onSurfaceVariant)
                    Text(trace.name, modifier = Modifier.weight(1f), fontSize = 13.sp,
                        textAlign = androidx.compose.ui.text.style.TextAlign.End,
                        maxLines = 1, overflow = TextOverflow.Ellipsis, color = scheme.onSurfaceVariant)
                }
            }
        }
    }
}

/** The steps of one connection, for Settings. */
@Composable
internal fun ConnectionHistory(trace: ConnectionTrace, onDismiss: () -> Unit) {
    AlertDialog(
        onDismissRequest = onDismiss, shape = Corner.large, title = { Text(trace.name) },
        text = {
            Column(Modifier.verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                val route = initialRoute(trace)
                trace.events.forEach { ConnectionRow(it, route, history = true) }
            }
        },
        confirmButton = { TextButton(onClick = onDismiss) { Text(stringResource(R.string.control_done)) } }
    )
}
