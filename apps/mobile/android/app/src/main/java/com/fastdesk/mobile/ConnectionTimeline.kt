package com.fastdesk.mobile

import android.os.SystemClock
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.History
import androidx.compose.material.icons.outlined.Monitor
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.graphics.Brush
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
class ConnectionTrace(val name: String) {
    var events by mutableStateOf(listOf(ConnectionEvent(0, "probe")))
        private set
    var selected by mutableStateOf<TunnelConnectResp?>(null)
        private set
    private var start = SystemClock.elapsedRealtime()
    private var base: Long? = null
    private var consumed = 0
    fun elapsed() = SystemClock.elapsedRealtime() - start

    fun selected(tunnel: TunnelConnectResp) {
        selected = tunnel
        events += listOf(ConnectionEvent(elapsed(), "route"), ConnectionEvent(elapsed(), "health"))
    }

    fun beginStream() {
        if (base != null) {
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
        if (events.lastOrNull()?.kind != "failed") events += ConnectionEvent(elapsed(), "failed")
    }
}

private val TraceBlue = Color(0xFF88C5FF)
private val TraceTint = Color(0xFFBFD0E4)
private val TraceOpacity = listOf(1f, .78f, .56f, .36f, .22f, 0f)

@Composable
private fun ConnectionRow(event: ConnectionEvent, route: String, history: Boolean = false) {
    val (icon, label, detail) = when (event.kind) {
        "probe" -> Triple("·", R.string.trace_probe, "")
        "route" -> Triple("✓", R.string.trace_route, route)
        "health" -> Triple("↑", R.string.trace_health, "")
        "dial" -> Triple("↑", R.string.trace_dial, "Core")
        "quic" -> Triple("✓", R.string.trace_quic, "QUIC")
        "client_hello" -> Triple("↑", R.string.trace_client, "ClientHello")
        "server_hello" -> Triple("↓", R.string.trace_server, "ServerHello")
        "quality" -> Triple("✓", R.string.trace_quality, event.detail)
        "display" -> Triple("✓", R.string.trace_display, event.detail)
        "wait_video" -> Triple("·", R.string.trace_keyframe, "IDR")
        "video" -> Triple("↓", R.string.trace_video, event.detail)
        "fallback" -> Triple("·", R.string.trace_fallback, "")
        "pairing" -> Triple("·", R.string.trace_pairing, "")
        "legacy_verified" -> Triple("✓", R.string.trace_verified, "")
        "legacy_decode" -> Triple("·", R.string.trace_legacy, "RTSP")
        "failed" -> Triple("!", R.string.trace_failed, "")
        else -> Triple("·", R.string.trace_connecting, "")
    }
    val subtle = if (history) MaterialTheme.colorScheme.onSurfaceVariant else TraceTint
    val lines = if (history) Int.MAX_VALUE else 1
    Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(7.dp),
        verticalAlignment = Alignment.CenterVertically) {
        Text(String.format(Locale.ROOT, "%.3f", event.ms / 1000.0), color = subtle, fontSize = 12.sp,
            fontFamily = FontFamily.Monospace, maxLines = 1)
        Text(icon, color = if (history) MaterialTheme.colorScheme.primary else TraceBlue,
            modifier = Modifier.width(14.dp), fontSize = 14.sp)
        Text(stringResource(label), modifier = Modifier.weight(1f), maxLines = lines, overflow = TextOverflow.Ellipsis,
            fontSize = 14.sp, color = if (history) MaterialTheme.colorScheme.onSurface else Color.White)
        if (detail.isNotEmpty()) Text(detail, modifier = Modifier.widthIn(max = 132.dp), maxLines = lines,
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
        fontSize = 13.sp, color = TraceTint)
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
    BoxWithConstraints(Modifier.fillMaxSize().background(Brush.linearGradient(listOf(
        Color(0xFF0A1424), Color(0xFF142438)))).safeDrawingPadding(), contentAlignment = Alignment.Center) {
        val compact = maxHeight < 420.dp
        val line = if (compact) 32.dp else 35.dp
        val count = ((maxHeight - (if (compact) 152.dp else 220.dp)) / line).toInt()
            .coerceIn(1, if (maxWidth < 560.dp) 4 else 5)
        Column(Modifier.widthIn(max = 604.dp).fillMaxWidth().padding(horizontal = 22.dp),
            verticalArrangement = Arrangement.spacedBy(if (compact) 5.dp else 10.dp)) {
            Row(Modifier.fillMaxWidth().padding(bottom = if (compact) 0.dp else 14.dp),
                verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                Icon(Icons.Outlined.Monitor, null, tint = TraceTint, modifier = Modifier.size(19.dp))
                Text(trace.name, modifier = Modifier.weight(1f), fontSize = 14.sp,
                    maxLines = 1, overflow = TextOverflow.Ellipsis, color = TraceTint)
                Elapsed(trace)
            }
            Text(stringResource(title), fontSize = if (compact) 18.sp else 23.sp, color = Color.White,
                fontWeight = FontWeight.SemiBold, maxLines = 1, overflow = TextOverflow.Ellipsis,
                modifier = Modifier.semantics { liveRegion = LiveRegionMode.Polite })
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
                Box(Modifier.size(6.dp).background(if (link.isBlank()) TraceBlue else Color(0xFF50CF89), CircleShape))
                Text(link.ifBlank { stringResource(R.string.trace_auto) }, fontSize = 13.sp, color = TraceTint)
            }
            HorizontalDivider(color = TraceTint.copy(alpha = .19f))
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
        }
    }
}

@Composable
fun ConnectionHistory(trace: ConnectionTrace) {
    var expanded by remember(trace) { mutableStateOf(false) }
    TextButton(onClick = { expanded = !expanded }, modifier = Modifier.fillMaxWidth().heightIn(min = 48.dp)) {
        Icon(Icons.Outlined.History, null)
        Spacer(Modifier.width(8.dp))
        Text(stringResource(R.string.trace_log))
    }
    if (expanded) {
        val route = initialRoute(trace)
        trace.events.forEach {
            ConnectionRow(it, route, history = true)
            Spacer(Modifier.height(8.dp))
        }
    }
}
