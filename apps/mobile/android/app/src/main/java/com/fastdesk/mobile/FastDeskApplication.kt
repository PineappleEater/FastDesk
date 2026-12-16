package com.fastdesk.mobile

import android.app.Application
import android.net.ConnectivityManager
import android.net.LinkAddress
import android.net.LinkProperties
import android.net.Network
import android.net.RouteInfo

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

    fun signal() {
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
            NetworkChangeNotifications.signal()
        }
    }

    override fun onLost(network: Network) {
        if (defaultNetwork == network) {
            defaultNetwork = null
            link = null
            NetworkChangeNotifications.signal()
        }
    }

    private data class RouteProperties(
        val interfaceName: String?,
        val addresses: Set<LinkAddress>,
        val routes: Set<RouteInfo>
    )
}
