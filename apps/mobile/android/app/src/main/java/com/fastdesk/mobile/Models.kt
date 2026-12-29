package com.fastdesk.mobile

import android.content.Context
import android.content.SharedPreferences
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.util.Base64
import kotlinx.serialization.SerialName
import kotlinx.serialization.Serializable
import java.security.KeyStore
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

enum class ThemePreference { SYSTEM, LIGHT, DARK }

enum class StreamBackdrop(val wire: String, private val zh: String, private val en: String) {
    GRAY("gray", "灰色", "Gray"),
    BLACK("black", "纯黑", "Black");

    val title: String get() = words(zh, en)

    companion object {
        const val KEY = "remote.backdrop"

        fun saved(prefs: SharedPreferences): StreamBackdrop =
            entries.firstOrNull { it.wire == prefs.getString(KEY, null) } ?: GRAY
    }
}

enum class TouchControlMode(val code: Int) {
    DIRECT_TOUCH(1), TRACKPAD_RELATIVE(0), FULL_TRACKPAD(2);

    /** The pad is below the picture in portrait and beside it in landscape. */
    fun name(landscape: Boolean): String = when (this) {
        DIRECT_TOUCH -> words("直接触控", "Direct touch")
        TRACKPAD_RELATIVE -> if (landscape) words("右侧触控板", "Trackpad") else words("下方触控板", "Trackpad")
        FULL_TRACKPAD -> words("全屏触控板", "Full trackpad")
    }
}

internal object StreamQualityChoices {
    val fpsOptions = listOf(30, 60, 120, 144)
    val bitrateOptions = listOf(0, 8000, 15000, 30000, 50000, 80000, 120000, 200000)

    fun bitrateLabel(kbps: Int): String = if (kbps <= 0) words("自动", "Auto") else "${kbps / 1000} Mbps"
}

enum class StreamPreset(private val zh: String, private val en: String, val fps: Int, val defaultBitrateKbps: Int, val chroma444: Boolean) {
    CUSTOM("自定义", "Custom", 60, 0, false),
    SMOOTH_LOW_BANDWIDTH("流畅", "Smooth", 60, 8000, false),
    BALANCED("均衡", "Balanced", 60, 0, false),
    TRUE_COLOR_OFFICE("清晰", "Sharp", 60, 0, true);

    val title: String get() = words(zh, en)

    companion object {
        fun fromSaved(raw: String?): Pair<StreamPreset, Boolean> {
            if (raw == "LOW_LATENCY_GAMING") return CUSTOM to true
            val found = entries.firstOrNull { it.name == raw } ?: BALANCED
            return found to false
        }
    }
}

enum class DisplayModeOption(val wireValue: String, private val zh: String, private val en: String) {
    SUPER_SCREEN("super_screen", "虚拟显示器", "Virtual"),
    PHYSICAL("physical", "电脑自己的", "Computer’s own"),
    PHYSICAL_PRIVACY("physical_privacy", "电脑自己的，防窥", "Computer’s own, private"),
    VIRTUAL_EXTENDED("virtual_extended", "两种都用", "Both");

    val title: String get() = words(zh, en)

    companion object {
        fun fromWire(raw: String?): DisplayModeOption =
            entries.firstOrNull { it.wireValue.equals(raw?.trim(), ignoreCase = true) }
                ?: SUPER_SCREEN
    }
}

@Serializable
data class WorkspaceConfig(
    val passphrase: String = "",
    val rendezvousUrl: String = "",
    val relayUrl: String = "",
    val inviteCode: String = "",
    val trustToken: String = "",
    val groupId: String = ""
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
    @SerialName("mac_addrs")
    val macAddrs: List<String> = emptyList(),
    val updated_at: Long = 0,
    val online: Boolean = true,
    val link_mode: String = "direct",
    val rtt_ms: Int? = null
) {
    fun isWindows(): Boolean = isWindowsDesktop(os)

    fun isMacOs(): Boolean = os.contains("mac", ignoreCase = true) || os.contains("darwin", ignoreCase = true)

    fun linkBadgeText(): String {
        if (!online) return words("离线", "Offline")
        return when (link_mode) {
            "lan" -> if (rtt_ms != null) words("局域网直连 ${rtt_ms}ms", "LAN ${rtt_ms} ms") else words("局域网直连", "LAN")
            "campus" -> if (rtt_ms != null) words("校园网直连 ${rtt_ms}ms", "Campus ${rtt_ms} ms") else words("校园网直连", "Campus")
            "relay" -> if (rtt_ms != null) words("加密中继 ${rtt_ms}ms", "Relay ${rtt_ms} ms") else words("加密中继", "Relay")
            else -> if (rtt_ms != null) words("P2P 直连 ${rtt_ms}ms", "P2P ${rtt_ms} ms") else words("P2P 直连", "P2P")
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
                macAddrs = emptyList(),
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
    val mac_addrs: List<String> = emptyList(),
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
                mac_addrs = peer.macAddrs,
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
    val message: String? = null,
    val error: String? = null
)

@Serializable
data class StreamStartResp(
    val ok: Boolean = false,
    val session_gen: Long = 0L,
    val error: String? = null
)

@Serializable
data class UnlockDesktopResp(
    val ok: Boolean = false,
    val message: String? = null,
    val error: String? = null
)

@Serializable
data class WolResp(
    val ok: Boolean = false,
    val bytes_sent: Int = 0,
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
        if (is_dir) return words("文件夹", "Folder")
        return formatByteSize(size)
    }
}

fun formatByteSize(bytes: Long): String {
    if (bytes < 1024L) return "$bytes B"
    if (bytes < 1024L * 1024L) return String.format("%.1f KB", bytes / 1024.0)
    if (bytes < 1024L * 1024L * 1024L) return String.format("%.1f MB", bytes / (1024.0 * 1024.0))
    return String.format("%.2f GB", bytes / (1024.0 * 1024.0 * 1024.0))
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
data class RemoteDisplayInfo(
    val id: String = "",
    val name: String = "",
    val width: Int = 0,
    val height: Int = 0,
    val fps: Int = 60,
    val left: Int = 0,
    val top: Int = 0,
    val bounds_width: Int = 0,
    val bounds_height: Int = 0,
    val is_primary: Boolean = false,
    val is_virtual: Boolean = false,
    val enabled: Boolean = true
)

@Serializable
data class CoreDisplaysSnapshotResp(
    val ok: Boolean = false,
    val active: Boolean = false,
    // The host session ID is an unsigned 64-bit value. Selection uses the local generation.
    val host_name: String = "",
    val host_os: String = "",
    val displays: List<RemoteDisplayInfo> = emptyList(),
    val active_display_id: String = "",
    val display_mode: String = "super_screen",
    val codec: String = "",
    val width: Int = 0,
    val height: Int = 0,
    val fps: Int = 60,
    val dpi_percent: Int? = null,
    val privacy_screen: Boolean = false,
    val supports_virtual_display: Boolean = false,
    val supports_privacy_screen: Boolean = false,
    val supports_microphone: Boolean = false,
    val mic_active: Boolean = false,
    val mic_device: String = "",
    val mic_message: String = "",
    val desktop_state: String = "normal",
    val last_unlock_ok: Boolean? = null,
    val last_unlock_message: String? = null,
    val error: String? = null
)

@Serializable
data class CoreMicResp(
    val ok: Boolean = false,
    val active: Boolean = false,
    val device_name: String = "",
    val message: String = "",
    val error: String? = null
)

@Serializable
data class TerminalSessionInfo(
    val id: String = "",
    val title: String = "",
    val shell: String = "",
    val cwd: String = "",
    val cols: Int = 80,
    val rows: Int = 24,
    val alive: Boolean = true,
    val exit_code: Int? = null,
    val created_at_ms: Long = 0L,
    val last_activity_ms: Long = 0L,
    val attached_clients: Int = 0,
    val total_bytes: Long = 0L
)

@Serializable
data class TerminalListResp(
    val ok: Boolean = false,
    val host_os: String = "",
    val default_shell: String = "",
    val available_shells: List<String> = emptyList(),
    val sessions: List<TerminalSessionInfo> = emptyList(),
    val error: String? = null
)

@Serializable
data class TerminalCreateResp(
    val ok: Boolean = false,
    val id: String? = null,
    val session: TerminalSessionInfo? = null,
    val error: String? = null
)

@Serializable
data class TerminalOutputPage(
    val ok: Boolean = false,
    val data: String = "",
    val data_b64: String = "",
    val data_base64: String = "",
    val next_offset: Long = 0L,
    val truncated: Boolean = false,
    val alive: Boolean = true,
    val exit_code: Int? = null,
    val cols: Int = 80,
    val rows: Int = 24,
    val error: String? = null
)

@Serializable
data class CustomMacro(
    val id: String,
    val label: String,
    val command: String = "",
    val keys: List<String> = emptyList()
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
    val preset: StreamPreset = StreamPreset.BALANCED,
    val width: Int = 2560,
    val height: Int = 1600,
    val fps: Int = 60,
    val bitrateKbps: Int = 0,
    val chroma444: Boolean = false,
    val privacyScreen: Boolean = true,
    val displayMode: DisplayModeOption = DisplayModeOption.SUPER_SCREEN,
    val activeDisplayId: String = "",
    val localAudioMuted: Boolean = false,
    val hostAudioMuted: Boolean = false,
    val dpiPercent: Int = 150,
    val touchMode: TouchControlMode = TouchControlMode.DIRECT_TOUCH
) {
    fun videoCodec(): String = if (chroma444 || fps > 60) "hevc" else "h264"

    fun withPreset(value: StreamPreset, phone: Boolean = false): StreamSessionOptions {
        if (value == StreamPreset.CUSTOM) return copy(preset = StreamPreset.CUSTOM)
        val (w, h) = when (value) {
            StreamPreset.TRUE_COLOR_OFFICE -> 3024 to 1890
            StreamPreset.SMOOTH_LOW_BANDWIDTH -> 1280 to 720
            StreamPreset.CUSTOM, StreamPreset.BALANCED -> 2560 to 1600
        }
        // On a phone, a sharper picture must not make the buttons smaller.
        return copy(
            preset = value,
            width = w,
            height = h,
            fps = value.fps,
            bitrateKbps = value.defaultBitrateKbps,
            chroma444 = value.chroma444,
            dpiPercent = if (w > 1920 && phone) 200 else 150
        )
    }

    /** The connection sets the limit by itself. Mobile data also costs money. */
    fun effectiveBitrateKbps(mobileData: Boolean): Int {
        if (bitrateKbps > 0) return bitrateKbps
        return when {
            preset == StreamPreset.SMOOTH_LOW_BANDWIDTH -> 8000
            !mobileData -> 200000
            preset == StreamPreset.TRUE_COLOR_OFFICE -> 60000
            preset == StreamPreset.CUSTOM && fps >= 120 -> 45000
            else -> 20000
        }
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
    val width: Int = 1920,
    val height: Int = 1080,
    val fps: Int = 60,
    val bitrate_kbps: Int = 20000,
    val chroma444: Boolean = false,
    val virtual_display: Boolean = true,
    val wire_format: Int = 1
)

@Serializable
data class CoreStreamStartRequestDto(
    val passphrase: String,
    val peer_endpoint_id: String,
    val direct_addrs: List<String> = emptyList(),
    val relay_url: String? = null,
    val invite_code: String? = null,
    val secret_key_hex: String? = null,
    val client_name: String = "FastDesk Android",
    val client_os: String = "android",
    val width: Int = 1920,
    val height: Int = 1080,
    val fps: Int = 60,
    val bitrate_kbps: Int = 200000,
    val codec: String = "h264",
    val chroma444: Boolean = false,
    val ten_bit: Boolean = false,
    val color_full_range: Boolean = true,
    val display_mode: String = "super_screen",
    val virtual_display: Boolean = true,
    val privacy_screen: Boolean = true,
    val dpi_percent: Int? = null,
    val target_display_id: String? = null,
    val vfr_enabled: Boolean = true,
    val fec_group_size: Int = 4,
    val unlock_password: String? = null,
    val wire_format: Int = 1,
    val automatic: Boolean = false,
    /** Only for the note about a lost connection in the computer's log. */
    val network: String? = null,
    val line: String = "auto",
    val fallback_moonlight: StreamStartRequestDto? = null
) {
    // Preserve the chosen display and privacy settings. A decode retry must
    // not resubmit the unlock password or change the transport.
    fun compatibleVideo() = copy(
        width = 1280, height = 720, fps = 60, bitrate_kbps = 8000,
        codec = "h264", chroma444 = false, ten_bit = false,
        unlock_password = null, fallback_moonlight = null
    )
}

@Serializable
data class StreamStatusResp(
    val connection_events: List<ConnectionEvent> = emptyList(),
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
    val engine: String? = null,
    @SerialName("link_mode")
    val linkMode: String? = null,
    @SerialName("display_mode")
    val displayMode: String? = null,
    @SerialName("active_display_id")
    val activeDisplayId: String? = null,
    @SerialName("desktop_state")
    val desktopState: String? = null,
    @SerialName("core_fallback_recommended")
    val coreFallbackRecommended: Boolean = false,
    @SerialName("host_refused")
    val hostRefused: Boolean = false,
    @SerialName("taken_over_by")
    val takenOverBy: String? = null,
    @SerialName("clipboard_waiting")
    val clipboardWaiting: Boolean = false,
    val line: LineStatus? = null,
    val error: String? = null
) {
    fun isCoreEngine(): Boolean = engine.equals("core", ignoreCase = true)

    fun engineBadgeLabel(): String = when (engine?.lowercase()) {
        "core" -> "Core"
        "moonlight", "apollo", "sunshine" -> "Apollo"
        else -> if (connected) "Core" else ""
    }
}

typealias StreamStatusModel = StreamStatusResp

/**
 * Local per-host unlock password store backed by Android Keystore AES-256-GCM
 * (with automatic fallback to private SharedPreferences on emulators without Keystore).
 */
object SecurePasswordStore {
    private const val PREFS_NAME = "fastdesk_secure_unlock"
    private const val KEY_ALIAS = "fastdesk_unlock_aes_key"
    private const val PREFIX_ENC = "enc:"
    private const val PREFIX_RAW = "raw:"

    private fun getOrCreateKey(): SecretKey? = runCatching {
        val ks = KeyStore.getInstance("AndroidKeyStore").apply { load(null) }
        (ks.getKey(KEY_ALIAS, null) as? SecretKey)?.let { return@runCatching it }
        val gen = KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, "AndroidKeyStore")
        val spec = KeyGenParameterSpec.Builder(
            KEY_ALIAS,
            KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT
        )
            .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
            .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
            .setKeySize(256)
            .build()
        gen.init(spec)
        gen.generateKey()
    }.getOrNull()

    fun savePassword(context: Context, peerKey: String, password: String) {
        if (peerKey.isBlank()) return
        val prefs = context.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)
        if (password.isEmpty()) {
            prefs.edit().remove("pw_$peerKey").apply()
            return
        }
        val stored = runCatching {
            val key = getOrCreateKey() ?: error("keystore unavailable")
            val cipher = Cipher.getInstance("AES/GCM/NoPadding")
            cipher.init(Cipher.ENCRYPT_MODE, key)
            val iv = cipher.iv
            val ct = cipher.doFinal(password.toByteArray(Charsets.UTF_8))
            val combined = ByteArray(1 + iv.size + ct.size)
            combined[0] = iv.size.toByte()
            System.arraycopy(iv, 0, combined, 1, iv.size)
            System.arraycopy(ct, 0, combined, 1 + iv.size, ct.size)
            PREFIX_ENC + Base64.encodeToString(combined, Base64.NO_WRAP)
        }.getOrElse {
            PREFIX_RAW + Base64.encodeToString(password.toByteArray(Charsets.UTF_8), Base64.NO_WRAP)
        }
        prefs.edit().putString("pw_$peerKey", stored).apply()
    }

    fun getPassword(context: Context, peerKey: String): String? {
        if (peerKey.isBlank()) return null
        val prefs = context.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)
        val raw = prefs.getString("pw_$peerKey", null) ?: return null
        return when {
            raw.startsWith(PREFIX_ENC) -> runCatching {
                val key = getOrCreateKey() ?: return null
                val combined = Base64.decode(raw.removePrefix(PREFIX_ENC), Base64.NO_WRAP)
                if (combined.size < 14) return null
                val ivLen = combined[0].toInt() and 0xFF
                if (ivLen <= 0 || combined.size <= 1 + ivLen) return null
                val iv = combined.copyOfRange(1, 1 + ivLen)
                val ct = combined.copyOfRange(1 + ivLen, combined.size)
                val cipher = Cipher.getInstance("AES/GCM/NoPadding")
                cipher.init(Cipher.DECRYPT_MODE, key, GCMParameterSpec(128, iv))
                String(cipher.doFinal(ct), Charsets.UTF_8)
            }.getOrNull()

            raw.startsWith(PREFIX_RAW) -> runCatching {
                String(Base64.decode(raw.removePrefix(PREFIX_RAW), Base64.NO_WRAP), Charsets.UTF_8)
            }.getOrNull()

            else -> null
        }
    }

    fun clearPassword(context: Context, peerKey: String) {
        if (peerKey.isBlank()) return
        context.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)
            .edit()
            .remove("pw_$peerKey")
            .apply()
    }
}

internal fun isWindowsDesktop(os: String): Boolean =
    os.contains("win", ignoreCase = true) && !os.contains("darwin", ignoreCase = true)

internal fun DisplayModeOption.isVirtualMode() =
    this == DisplayModeOption.SUPER_SCREEN || this == DisplayModeOption.VIRTUAL_EXTENDED

/** The displays of the computer go dark in these modes. */
internal fun DisplayModeOption.hidesPhysicalDisplays() =
    this == DisplayModeOption.SUPER_SCREEN || this == DisplayModeOption.PHYSICAL_PRIVACY

/** For keyboards connected to this device. Set in Settings. */
internal object KeyMapping {
    const val CAPS_LOCK = "remote.keys.capsLockAsEsc"
    const val META = "remote.keys.commandAsControl"
}
