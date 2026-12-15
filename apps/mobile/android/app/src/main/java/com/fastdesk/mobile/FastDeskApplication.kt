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
        getSystemService(ConnectivityManager::class.java)
            ?.registerDefaultNetworkCallback(DefaultRouteCallback())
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
            NativeCore.notifyNetworkChange()
        }
    }

    override fun onLost(network: Network) {
        if (defaultNetwork == network) {
            defaultNetwork = null
            link = null
            NativeCore.notifyNetworkChange()
        }
    }

    private data class RouteProperties(
        val interfaceName: String?,
        val addresses: Set<LinkAddress>,
        val routes: Set<RouteInfo>
    )
}
