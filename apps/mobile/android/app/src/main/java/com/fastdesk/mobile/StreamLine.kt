package com.fastdesk.mobile

import android.content.SharedPreferences
import kotlinx.serialization.Serializable

/** The way to the computer that the user picked. The phone core uses the same names. */
internal enum class StreamLine(val wire: String, private val zh: String, private val en: String) {
    AUTO("auto", "自动", "Auto"), DIRECT("direct", "直连", "Direct"),
    TAILSCALE("tailscale", "Tailscale", "Tailscale"), RELAY("relay", "中继", "Relay");

    val title: String get() = words(zh, en)

    companion object {
        fun of(wire: String?) = entries.firstOrNull { it.wire == wire }

        /** Tailscale is only a choice for a computer that has it. */
        fun choices(addresses: List<String>) = entries.filter { it != TAILSCALE || addresses.any(::isTailscale) }

        /** 100.64.0.0/10 and fd7a:115c:a1e0::/48, with a port. */
        fun isTailscale(address: String): Boolean {
            if (address.startsWith("[fd7a:115c:a1e0:", ignoreCase = true)) return true
            val parts = address.split('.')
            return parts.size == 4 && parts[0] == "100" && parts[1].toIntOrNull() in 64..127
        }

        /** The last one that worked with this computer. */
        fun saved(prefs: SharedPreferences, computer: String) = of(prefs.getString(key(computer), null)) ?: AUTO

        fun save(prefs: SharedPreferences, computer: String, line: StreamLine) {
            if (saved(prefs, computer) != line) prefs.edit().putString(key(computer), line.wire).apply()
        }

        private fun key(computer: String) = "remote.line.$computer"
    }
}

@Serializable
data class LineStatus(
    val chosen: String = "",
    val switching: Boolean = false,
    val failed: String = "",
    val relay_ms: Int? = null,
    /** Empty, "trying", "good", "poor" or "none". */
    val direct: String = "",
    val direct_ms: Int? = null,
    val direct_lost_percent: Int? = null
) {
    internal val line: StreamLine get() = StreamLine.of(chosen) ?: StreamLine.AUTO

    /** What to add to the route in use. Null when there is nothing to explain. */
    internal val note: String? get() {
        if (switching) return words("正在切换到${line.title}…", "switching to ${line.title}…")
        StreamLine.of(failed)?.let { return words("${it.title}没有接通", "${it.title} did not connect") }
        val auto = line == StreamLine.AUTO
        return when {
            auto && direct == "trying" -> words("正在尝试直连…", "trying a direct route…")
            auto && direct == "none" -> words("无法直连", "no direct route")
            direct != "poor" || !auto && line != StreamLine.DIRECT -> null
            // The phone core puts up with 3 percent.
            (direct_lost_percent ?: 0) > 3 -> words("直连丢包 $direct_lost_percent%", "direct route loses $direct_lost_percent%")
            auto -> words("直连更慢", "direct route is slower")
            else -> null
        }
    }
}
