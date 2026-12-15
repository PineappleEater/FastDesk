package com.fastdesk.mobile

internal enum class FastDeskUriKind { JOIN, RELAY }

internal fun classifyFastDeskUri(uri: String): FastDeskUriKind? {
    // Check the entire route before the payload query or fragment.
    val route = uri.substringBefore('?').substringBefore('#').lowercase()
    return when (route) {
        "fastdesk://join", "fastdesk://join/", "fastdesk:/join" -> FastDeskUriKind.JOIN
        "fastdesk://relay", "fastdesk://relay/", "fastdesk:/relay" -> FastDeskUriKind.RELAY
        else -> null
    }
}
