package com.fastdesk.mobile

import android.app.Application
import android.net.ConnectivityManager
import android.net.LinkAddress
import android.net.LinkProperties
import android.net.Network
import android.net.NetworkCapabilities
import android.net.RouteInfo
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import java.util.concurrent.atomic.AtomicInteger

class FastDeskApplication : Application() {
    override fun onCreate() {
        super.onCreate()
        // One registration for the process, including activity recreation.
        try {
            getSystemService(ConnectivityManager::class.java)
                ?.registerDefaultNetworkCallback(DefaultRouteCallback())
        } catch (_: RuntimeException) {
            // Android may reject registration, for example when the callback quota is full.
        }
    }
}

internal object NetworkChangeNotifications {
    @Volatile
    var notifyNativeCore: (() -> Unit)? = null

    var online by mutableStateOf(true)
        internal set

    /** The network in use, without its name. */
    @Volatile
    var kind = ""
        internal set

    /** Also true for a VPN over mobile data. */
    var mobileData by mutableStateOf(false)
        internal set

    /** Counts reasons for the reconnect loop to try again now. */
    val nudges = AtomicInteger()

    fun signal() {
        nudges.incrementAndGet()
        try {
            notifyNativeCore?.invoke()
        } catch (_: UnsatisfiedLinkError) {
            // Optional hint when a locally installed native library predates this JNI method.
            notifyNativeCore = null
        }
    }
}

private class DefaultRouteCallback : ConnectivityManager.NetworkCallback() {
    private var defaultNetwork: Network? = null
    private var link: RouteProperties? = null

    override fun onAvailable(network: Network) {
        NetworkChangeNotifications.online = true
        if (defaultNetwork != network) {
            defaultNetwork = network
            link = null
        }
        // API 26+ delivers link properties immediately after onAvailable.
    }

    override fun onLinkPropertiesChanged(network: Network, linkProperties: LinkProperties) {
        if (defaultNetwork != network) return
        val updated = RouteProperties(
            linkProperties.interfaceName,
            linkProperties.linkAddresses.toSet(),
            linkProperties.routes.toSet()
        )
        if (link != updated) {
            link = updated
            val name = linkProperties.interfaceName.orEmpty()
            NetworkChangeNotifications.kind = when {
                name.startsWith("wlan") -> "wifi"
                name.startsWith("eth") -> "wired"
                name.startsWith("tun") -> "vpn"
                else -> "cellular"
            }
            NetworkChangeNotifications.signal()
        }
    }

    override fun onCapabilitiesChanged(network: Network, capabilities: NetworkCapabilities) {
        if (defaultNetwork != network) return
        NetworkChangeNotifications.mobileData = capabilities.hasTransport(NetworkCapabilities.TRANSPORT_CELLULAR) &&
            !capabilities.hasTransport(NetworkCapabilities.TRANSPORT_WIFI)
    }

    override fun onLost(network: Network) {
        if (defaultNetwork == network) {
            defaultNetwork = null
            link = null
            NetworkChangeNotifications.online = false
            NetworkChangeNotifications.signal()
        }
    }

    private data class RouteProperties(
        val interfaceName: String?,
        val addresses: Set<LinkAddress>,
        val routes: Set<RouteInfo>
    )
}
