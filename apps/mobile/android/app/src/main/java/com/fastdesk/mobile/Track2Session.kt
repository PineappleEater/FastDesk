package com.fastdesk.mobile

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.input.TextFieldValue
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.withContext
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put

internal enum class MobileDisplayProfile(val wireValue: String) {
    Native("native"), LargeText("mobile_super"), Window("single_window")
}

@Serializable
internal data class MobileBounds(
    val x: Float = 0f,
    val y: Float = 0f,
    val w: Float = 0f,
    val h: Float = 0f,
    val step_label: String = "",
    val requires_confirm: Boolean = false
) {
    val center: Offset get() = Offset(x + w / 2f, y + h / 2f)
    val usable: Boolean get() = w > 0f && h > 0f
}

@Serializable
internal data class MobileWindow(
    val id: String,
    val title: String,
    val x: Float,
    val y: Float,
    val w: Float,
    val h: Float
) {
    val bounds: MobileBounds get() = MobileBounds(x, y, w, h)
}

@Serializable
internal data class MobileResponse(
    val ok: Boolean = false,
    val error: String? = null,
    val width: Int = 0,
    val height: Int = 0,
    val dpi_percent: Int? = null,
    val target_display_id: String? = null,
    val window: MobileWindow? = null,
    val windows: List<MobileWindow> = emptyList(),
    val role: String? = null,
    val id: String? = null,
    val seq: Long = 0L,
    val message: String? = null,
    val state: String? = null,
    val confirmation: String? = null,
    val focus: MobileBounds? = null,
    val text: String? = null,
    val x: Float = 0f,
    val y: Float = 0f,
    val w: Float = 0f,
    val h: Float = 0f
) {
    val bounds: MobileBounds get() = MobileBounds(x, y, w, h)
}

internal fun desktopActionBaseUrl(tunnel: TunnelConnectResp, token: String): String? =
    when {
        tunnel.ok && tunnel.session_id > 0 && tunnel.peer_endpoint_id.isNotBlank() ->
            "fastdesk-tunnel://${tunnel.session_id}"
        token.isNotBlank() -> tunnel.sidecarBaseUrl()
        else -> null
    }

internal class MobileActions(private val tunnel: TunnelConnectResp, private val token: String) {
    suspend fun request(operation: String, payload: JsonObject = buildJsonObject {}): MobileResponse =
        withContext(Dispatchers.IO) {
            val baseUrl = if (operation == "agent") tunnel.sidecarBaseUrl()
                else desktopActionBaseUrl(tunnel, token) ?: return@withContext MobileResponse(error = "请先配对电脑")
            try {
                val response = NativeCore.json.decodeFromString<MobileResponse>(
                    NativeCore.mobileAction(baseUrl, token, operation, payload.toString())
                )
                response.copy(error = response.error?.let { error ->
                    when {
                        "pairing required" in error -> "请先配对电脑"
                        "unavailable" in error -> "电脑端暂不可用"
                        "403" in error || "401" in error -> "电脑未授权此操作"
                        "404" in error -> "电脑未提供此功能"
                        else -> error
                    }
                })
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (_: Exception) {
                MobileResponse(error = "此操作暂不可用")
            } catch (_: LinkageError) {
                MobileResponse(error = "此操作暂不可用")
            }
        }

    suspend fun viewport(
        profile: MobileDisplayProfile,
        size: Size,
        displayId: String,
        windowId: String? = null,
        activateWindow: Boolean = false
    ) = request("display-profile", buildJsonObject {
        put("mode", profile.wireValue)
        put("viewport_w", size.width.toInt().coerceAtLeast(1))
        put("viewport_h", size.height.toInt().coerceAtLeast(1))
        if (displayId.isNotBlank()) put("display_id", displayId)
        if (windowId != null) put("window_id", windowId)
        if (activateWindow) put("activate_window", true)
    })
}

internal const val REMOTE_IME_SENTINEL = "\u200B"

internal fun emptyRemoteDraft() = TextFieldValue(REMOTE_IME_SENTINEL, TextRange(1))

internal data class RemoteDraftUpdate(val value: TextFieldValue, val remoteBackspace: Boolean = false)

internal fun updateRemoteDraft(previous: TextFieldValue, next: TextFieldValue): RemoteDraftUpdate {
    if (next.composition != null) return RemoteDraftUpdate(next)
    if (next.text.isEmpty() && previous.text == REMOTE_IME_SENTINEL && previous.composition == null) {
        return RemoteDraftUpdate(emptyRemoteDraft(), remoteBackspace = true)
    }
    if (!next.text.startsWith(REMOTE_IME_SENTINEL)) {
        return RemoteDraftUpdate(TextFieldValue(
            REMOTE_IME_SENTINEL + next.text,
            TextRange(next.selection.start + 1, next.selection.end + 1)
        ))
    }
    return RemoteDraftUpdate(next.copy(
        selection = TextRange(next.selection.start.coerceAtLeast(1), next.selection.end.coerceAtLeast(1))
    ))
}

internal data class MobileCamera(val zoom: Float = 1f, val panX: Float = 0f, val panY: Float = 0f)

internal class MobileViewport(private val stage: Size, private val stream: Size) {
    val valid = stage.width > 0f && stage.height > 0f && stream.width > 0f && stream.height > 0f
    val fit = if (valid) minOf(stage.width / stream.width, stage.height / stream.height) else 1f

    fun project(point: Offset, camera: MobileCamera): Offset =
        Offset(
            stage.width / 2f + camera.panX + (point.x - 0.5f) * stream.width * fit * camera.zoom,
            stage.height / 2f + camera.panY + (point.y - 0.5f) * stream.height * fit * camera.zoom
        )

    fun project(bounds: MobileBounds, camera: MobileCamera) = Rect(
        project(Offset(bounds.x, bounds.y), camera),
        project(Offset(bounds.x + bounds.w, bounds.y + bounds.h), camera)
    )

    fun unproject(point: Offset, camera: MobileCamera): Offset {
        if (!valid) return Offset(0.5f, 0.5f)
        return Offset(
            (0.5f + (point.x - stage.width / 2f - camera.panX) / (stream.width * fit * camera.zoom)).coerceIn(0f, 1f),
            (0.5f + (point.y - stage.height / 2f - camera.panY) / (stream.height * fit * camera.zoom)).coerceIn(0f, 1f)
        )
    }

    fun focus(point: Offset, zoom: Float, clamp: Boolean = true): MobileCamera {
        if (!valid) return MobileCamera()
        val projected = project(point, MobileCamera(zoom))
        val limitX = ((zoom * stream.width * fit - stage.width) / 2f).coerceAtLeast(0f)
        val limitY = ((zoom * stream.height * fit - stage.height) / 2f).coerceAtLeast(0f)
        val x = stage.width / 2f - projected.x
        val y = stage.height / 2f - projected.y
        return MobileCamera(
            zoom,
            if (clamp) x.coerceIn(-limitX, limitX) else x,
            if (clamp) y.coerceIn(-limitY, limitY) else y
        )
    }

    fun crop(bounds: MobileBounds, multiplier: Float = 1f): MobileCamera {
        if (!valid || !bounds.usable) return MobileCamera()
        val zoom = minOf(stage.width / (bounds.w * stream.width * fit),
            stage.height / (bounds.h * stream.height * fit)).coerceAtLeast(1f) * multiplier
        return focus(bounds.center, zoom.coerceAtLeast(1f), clamp = false)
    }
}

internal class MobileAgentState {
    var visible by mutableStateOf(false)
    var quote by mutableStateOf<String?>(null)
    var anchor by mutableStateOf<Offset?>(null)
    var pointing by mutableStateOf(false)
    var response by mutableStateOf(MobileResponse())
    var pausing by mutableStateOf(false)
    var busy by mutableStateOf(false)
    var messages by mutableStateOf(emptyList<Pair<Boolean, String>>())

    var starting by mutableStateOf(false)
    var pauseRequired by mutableStateOf(false)
    val polling: Boolean get() = response.state == "thinking" || response.state == "running"
    val running: Boolean get() = response.state == "running" || starting
    val needsTakeover: Boolean get() = running || response.state == "confirm" || pauseRequired

    fun resetSession() {
        visible = false
        response = MobileResponse()
        pauseRequired = false
        pausing = false
        starting = false
        busy = false
        pointing = false
        anchor = null
        quote = null
        messages = emptyList()
    }

    fun canPoll(foreground: Boolean): Boolean =
        foreground && polling && !busy && !pausing && !pauseRequired

    fun update(next: MobileResponse, addMessage: Boolean) {
        if (next.id == response.id && next.seq > 0L && next.seq < response.seq) return
        val message = next.message
        if (addMessage && !message.isNullOrBlank() && messages.lastOrNull() != (false to message)) {
            messages = messages + (false to message)
        }
        response = next.copy(id = next.id ?: response.id)
    }
}


internal data class MobileSelectionRequest(val action: String, val point: Offset?, val revision: Int)

// Handle motion can arrive at display refresh rate. Coalesce only consecutive moves of the
// same handle so that the final motion still precedes an explicit clipboard operation.
internal class MobileSelectionQueue {
    private val pending = ArrayDeque<MobileSelectionRequest>()
    private val ready = Channel<Unit>(Channel.CONFLATED)

    fun add(request: MobileSelectionRequest) {
        val previous = pending.lastOrNull()
        if ((request.action == "start" || request.action == "end") &&
            previous?.action == request.action && previous.revision == request.revision) {
            pending.removeLast()
        }
        pending.addLast(request)
        ready.trySend(Unit)
    }

    fun discardPending() {
        pending.clear()
    }

    suspend fun next(): MobileSelectionRequest {
        while (pending.isEmpty()) ready.receive()
        return pending.removeFirst()
    }
}
