package com.fastdesk.mobile

import androidx.compose.runtime.Composable
import androidx.compose.ui.res.stringResource

@Composable
internal fun mobileRouteLabel(mode: String, rttMs: Int?): String {
    val route = stringResource(
        when (mode) {
            "lan" -> R.string.mobile_route_lan
            "campus" -> R.string.mobile_route_campus
            "relay" -> R.string.mobile_route_relay
            else -> R.string.mobile_route_p2p
        }
    )
    return if (rttMs == null) route else stringResource(R.string.mobile_route_latency, route, rttMs)
}
