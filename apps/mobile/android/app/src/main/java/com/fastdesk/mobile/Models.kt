package com.fastdesk.mobile

import kotlinx.serialization.Serializable

enum class ThemePreference(val label: String) {
    SYSTEM("跟随系统"),
    LIGHT("浅色"),
    DARK("深色")
}

enum class TouchControlMode(val code: Int, val title: String) {
    TRACKPAD_RELATIVE(0, "触控板模式"),
    DIRECT_TOUCH(1, "直触模式")
}

enum class StreamPreset(val title: String, val fps: Int, val chroma444: Boolean) {
    TRUE_COLOR_OFFICE("真彩办公 (4:4:4 10-bit)", 120, true),
    SMOOTH_LOW_BANDWIDTH("低带宽流畅 (4:2:0)", 60, false),
    LOW_LATENCY_GAMING("低延迟高帧 (120Hz)", 120, false)
}

@Serializable
data class WorkspaceConfig(
    val passphrase: String = "",
    val rendezvousUrl: String = "https://rv.fastdesk.app",
    val relayUrl: String = "https://aps1-1.relay.n0.iroh.link.",
    val inviteCode: String = "",
    val trustToken: String = ""
)

@Serializable
data class QrPayloadModel(
    val v: Int = 1,
    val passphrase: String,
    val rendezvous_url: String = "",
    val relay_url: String = "",
    val invite_code: String = ""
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
            "relay" -> if (rtt_ms != null) "SG 中继 ${rtt_ms}ms" else "SG 中继"
            else -> if (rtt_ms != null) "P2P 直连 ${rtt_ms}ms" else "P2P 直连"
        }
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
    val touchMode: TouchControlMode = TouchControlMode.TRACKPAD_RELATIVE,
    val dragLock: Boolean = false
)
