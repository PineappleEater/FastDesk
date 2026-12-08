package com.fastdesk.mobile

import kotlinx.serialization.Serializable

enum class ThemePreference(val label: String) {
    SYSTEM("跟随系统"),
    LIGHT("浅色"),
    DARK("深色")
}

enum class TouchControlMode(val code: Int, val title: String) {
    DIRECT_TOUCH(1, "触摸控制"),
    TRACKPAD_RELATIVE(0, "触控板鼠标")
}

enum class StreamPreset(val title: String, val fps: Int, val chroma444: Boolean) {
    TRUE_COLOR_OFFICE("真彩办公 (4:4:4 10-bit)", 120, true),
    SMOOTH_LOW_BANDWIDTH("低带宽流畅 (4:2:0)", 60, false),
    LOW_LATENCY_GAMING("低延迟高帧 (120Hz)", 120, false)
}

@Serializable
data class WorkspaceConfig(
    val passphrase: String = "",
    val rendezvousUrl: String = "",
    val relayUrl: String = "",
    val inviteCode: String = "",
    val trustToken: String = ""
)

@Serializable
data class QrPayloadModel(
    val v: Int = 1,
    val passphrase: String,
    val rendezvous_url: String = "",
    val relay_url: String = "",
    val invite_code: String = "",
    val peer_endpoint_id: String = "",
    val peer_name: String = "",
    val peer_os: String = "",
    val peer_direct_addrs: List<String> = emptyList(),
    val peer_media_port: Int = 0,
    val peer_sidecar_port: Int = 0
)

@Serializable
data class DeriveWorkspaceResp(
    val ok: Boolean,
    val namespace_id: String? = null,
    val error: String? = null
)

@Serializable
data class ParseQrResp(
    val ok: Boolean,
    val v: Int? = null,
    val passphrase: String? = null,
    val rendezvous_url: String? = null,
    val relay_url: String? = null,
    val invite_code: String? = null,
    val peer_endpoint_id: String? = null,
    val peer_name: String? = null,
    val peer_os: String? = null,
    val peer_direct_addrs: List<String>? = null,
    val peer_media_port: Int? = null,
    val peer_sidecar_port: Int? = null,
    val error: String? = null
)

@Serializable
data class ParseRelayResp(
    val ok: Boolean,
    val v: Int? = null,
    val relay_url: String? = null,
    val rendezvous_url: String? = null,
    val access_token: String? = null,
    val region_label: String? = null,
    val error: String? = null
)

@Serializable
data class SidecarHealthResp(
    val ok: Boolean,
    val os: String? = null,
    val hostname: String? = null,
    val version: String? = null,
    val media_ready: Boolean? = null,
    val apollo_managed: Boolean? = null,
    val host_mode: Boolean? = null,
    val media_engine: String? = null,
    val media_port: Int? = null,
    val error: String? = null
)

@Serializable
data class BuildQrResp(
    val ok: Boolean,
    val uri: String? = null,
    val error: String? = null
)

@Serializable
data class PeerDevice(
    val device_id: String,
    val hostname: String,
    val os: String,
    val endpoint_id: String,
    val direct_addrs: List<String> = emptyList(),
    val relay_url: String = "",
    val media_port: Int = 27989,
    val sidecar_port: Int = 27995,
    val codec_summary: String = "",
    val ssh_user: String = "",
    val media_ready: Boolean? = null,
    val media_engine: String? = null,
    val updated_at: Long = 0,
    val online: Boolean = true,
    val link_mode: String = "direct",
    val rtt_ms: Int? = null
) {
    fun linkBadgeText(): String {
        if (!online) return "离线"
        return when (link_mode) {
            "lan" -> if (rtt_ms != null) "局域网直连 ${rtt_ms}ms" else "局域网直连"
            "campus" -> if (rtt_ms != null) "校园网直连 ${rtt_ms}ms" else "校园网直连"
            "relay" -> if (rtt_ms != null) "加密中继 ${rtt_ms}ms" else "加密中继"
            else -> if (rtt_ms != null) "P2P 直连 ${rtt_ms}ms" else "P2P 直连"
        }
    }

    companion object {
        fun fromQrResp(qr: ParseQrResp): PeerDevice? {
            val ep = qr.peer_endpoint_id?.trim().orEmpty()
            if (ep.isEmpty()) return null
            val name = qr.peer_name?.trim().orEmpty().ifEmpty { "FastDesk-${ep.take(6)}" }
            val osStr = qr.peer_os?.trim().orEmpty().ifEmpty { "Desktop" }
            val addrs = qr.peer_direct_addrs ?: emptyList()
            val mediaPort = (qr.peer_media_port ?: 0).let { if (it <= 0) 27989 else it }
            val sidecarPort = (qr.peer_sidecar_port ?: 0).let { if (it <= 0) 27995 else it }
            val isMac = osStr.contains("mac", ignoreCase = true) || osStr.contains("darwin", ignoreCase = true)
            return PeerDevice(
                device_id = "qr-${ep.take(12)}",
                hostname = name,
                os = osStr,
                endpoint_id = ep,
                direct_addrs = addrs,
                relay_url = qr.relay_url.orEmpty(),
                media_port = mediaPort,
                sidecar_port = sidecarPort,
                codec_summary = if (isMac) "HEVC 10-bit 4:4:4 · macOS" else "HEVC 10-bit 4:4:4",
                ssh_user = "",
                media_ready = null,
                media_engine = null,
                updated_at = System.currentTimeMillis() / 1000L,
                online = true,
                link_mode = if (addrs.isEmpty()) "relay" else "direct",
                rtt_ms = null
            )
        }
    }
}

@Serializable
data class ConnectPeerEnvelopeDto(
    val device_id: String,
    val hostname: String,
    val os: String,
    val endpoint_id: String,
    val direct_addrs: List<String> = emptyList(),
    val relay_url: String = "",
    val media_port: Int = 27989,
    val sidecar_port: Int = 27995,
    val codec_summary: String = "",
    val ssh_user: String = "",
    val updated_at: Long = 0,
    val online: Boolean = true,
    val link_mode: String = "direct",
    val rtt_ms: Int? = null,
    val invite_code: String? = null,
    val workspace_relay_url: String? = null
) {
    companion object {
        fun from(peer: PeerDevice, config: WorkspaceConfig): ConnectPeerEnvelopeDto =
            ConnectPeerEnvelopeDto(
                device_id = peer.device_id,
                hostname = peer.hostname,
                os = peer.os,
                endpoint_id = peer.endpoint_id,
                direct_addrs = peer.direct_addrs,
                relay_url = peer.relay_url,
                media_port = peer.media_port,
                sidecar_port = peer.sidecar_port,
                codec_summary = peer.codec_summary,
                ssh_user = peer.ssh_user,
                updated_at = peer.updated_at,
                online = peer.online,
                link_mode = peer.link_mode,
                rtt_ms = peer.rtt_ms,
                invite_code = config.inviteCode.trim().ifEmpty { null },
                workspace_relay_url = config.relayUrl.trim().ifEmpty { null }
            )
    }
}

@Serializable
data class PeersResp(
    val ok: Boolean,
    val peers: List<PeerDevice> = emptyList(),
    val error: String? = null
)

@Serializable
data class TunnelConnectResp(
    val ok: Boolean,
    val session_id: Long = 0,
    val peer_endpoint_id: String = "",
    val link_mode: String = "direct",
    val rtt_ms: Int = 0,
    val local_sidecar_port: Int = 0,
    val local_media_http_port: Int = 0,
    val local_media_https_port: Int = 0,
    val local_rtsp_port: Int = 0,
    val local_video_udp_port: Int = 0,
    val local_control_udp_port: Int = 0,
    val local_audio_udp_port: Int = 0,
    val error: String? = null
) {
    fun sidecarBaseUrl(): String = "http://127.0.0.1:$local_sidecar_port"
}

@Serializable
data class GenericOkResp(
    val ok: Boolean,
    val error: String? = null
)

@Serializable
data class PreviewResp(
    val ok: Boolean,
    val source: String? = null,
    val mime: String? = null,
    val data_base64: String? = null,
    val sha256: String? = null,
    val error: String? = null
)

@Serializable
data class RemoteFileEntry(
    val name: String,
    val path: String,
    val is_dir: Boolean,
    val size: Long,
    val modified_ts: Long
) {
    fun formattedSize(): String {
        if (is_dir) return "文件夹"
        if (size < 1024) return "$size B"
        if (size < 1024 * 1024) return String.format("%.1f KB", size / 1024.0)
        return String.format("%.1f MB", size / (1024.0 * 1024.0))
    }
}

@Serializable
data class RemoteDirListing(
    val ok: Boolean,
    val current_dir: String? = null,
    val parent_dir: String? = null,
    val entries: List<RemoteFileEntry> = emptyList(),
    val error: String? = null
)

@Serializable
data class ClipboardPayloadItem(
    val kind: String,
    val sha256: String,
    val text: String? = null,
    val png_base64: String? = null
)

@Serializable
data class ClipboardGetResp(
    val ok: Boolean,
    val changed: Boolean = false,
    val payload: ClipboardPayloadItem? = null,
    val error: String? = null
)

@Serializable
data class DisplayScaleResp(
    val ok: Boolean,
    val percent: Int = 125,
    val recommended: Int = 150,
    val available: List<Int> = listOf(100, 125, 150, 175, 200),
    val error: String? = null
)

@Serializable
data class TouchPointDto(
    val id: Int,
    val x: Float,
    val y: Float,
    val phase: String
)

@Serializable
data class MoonlightInputEventDto(
    val kind: String,
    val dx: Short = 0,
    val dy: Short = 0,
    val x: Short = 0,
    val y: Short = 0,
    val ref_w: Short = 0,
    val ref_h: Short = 0,
    val action: Int = 0,
    val button: Int = 0,
    val delta_v: Short = 0,
    val delta_h: Short = 0,
    val vk: Short = 0,
    val down: Boolean = false,
    val modifiers: Int = 0,
    val zoom: Float = 1f,
    val pan_x: Float = 0f,
    val pan_y: Float = 0f
)

data class StreamSessionOptions(
    val preset: StreamPreset = StreamPreset.TRUE_COLOR_OFFICE,
    val width: Int = 2560,
    val height: Int = 1600,
    val fps: Int = 120,
    val chroma444: Boolean = true,
    val privacyScreen: Boolean = true,
    val localAudioMuted: Boolean = false,
    val hostAudioMuted: Boolean = false,
    val dpiPercent: Int = 150,
    val touchMode: TouchControlMode = TouchControlMode.DIRECT_TOUCH,
    val dragLock: Boolean = false
) {
    fun bitrateKbps(): Int = when (preset) {
        StreamPreset.TRUE_COLOR_OFFICE -> 60000
        StreamPreset.LOW_LATENCY_GAMING -> 45000
        StreamPreset.SMOOTH_LOW_BANDWIDTH -> 18000
    }
}

@Serializable
data class StreamStartRequestDto(
    val host_ip: String = "127.0.0.1",
    val media_http_port: Int,
    val media_https_port: Int = 0,
    val rtsp_port: Int = 0,
    val sidecar_base_url: String = "",
    val trust_token: String = "",
    val device_name: String = "FastDesk Android",
    val storage_dir: String? = null,
    val width: Int = 2560,
    val height: Int = 1600,
    val fps: Int = 120,
    val bitrate_kbps: Int = 60000,
    val chroma444: Boolean = true,
    val virtual_display: Boolean = true,
    val wire_format: Int = 1
)

@Serializable
data class StreamStatusResp(
    val ok: Boolean = false,
    val running: Boolean = false,
    val connected: Boolean = false,
    val stage: String = "idle",
    val status_text: String = "",
    val last_error: String? = null,
    val codec: String = "",
    val is_hevc: Boolean = true,
    val width: Int = 0,
    val height: Int = 0,
    val target_fps: Int = 60,
    val live_fps: Float = 0f,
    val bitrate_mbps: Float = 0f,
    val rtt_ms: Int = 0,
    val frames_received: Long = 0L,
    val idr_frames: Long = 0L,
    val error: String? = null
)
