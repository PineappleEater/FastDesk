package com.fastdesk.mobile

internal fun WorkspaceConfig.sameWorkspace(other: WorkspaceConfig): Boolean =
    kdfVersion == other.kdfVersion && passphrase.workspacePassphrase() == other.passphrase.workspacePassphrase()

// Match Rust str::trim, which uses the Unicode White_Space property.
private fun String.workspacePassphrase(): String = trim {
    it == '\u0085' || (it.isWhitespace() && it !in '\u001c'..'\u001f')
}

internal fun WorkspaceConfig.importPairing(
    pairing: ParseQrResp,
    saved: WorkspaceConfig? = null
): WorkspaceConfig {
    val incoming = WorkspaceConfig(
        kdfVersion = pairing.v ?: 1,
        passphrase = pairing.passphrase.orEmpty(),
        rendezvousUrl = pairing.rendezvous_url.orEmpty(),
        relayUrl = pairing.relay_url.orEmpty(),
        inviteCode = pairing.invite_code.orEmpty()
    )
    val sameWorkspace = sameWorkspace(incoming)
    val workspaceOnly = pairing.peer_endpoint_id.isNullOrBlank()
    val keepRouting = passphrase.isBlank() || (sameWorkspace && workspaceOnly)
    fun existingRoute(value: String, savedValue: String?): String =
        value.takeIf { keepRouting || (sameWorkspace && savedValue != null && it != savedValue) }.orEmpty()
    return incoming.copy(
        rendezvousUrl = incoming.rendezvousUrl.ifBlank { existingRoute(rendezvousUrl, saved?.rendezvousUrl) },
        relayUrl = incoming.relayUrl.ifBlank { existingRoute(relayUrl, saved?.relayUrl) },
        inviteCode = incoming.inviteCode.ifBlank { existingRoute(inviteCode, saved?.inviteCode) }
    )
}

internal fun WorkspaceConfig.importRelay(relay: ParseRelayResp): WorkspaceConfig {
    val nextUrl = relay.relay_url.orEmpty().ifBlank { relayUrl }
    val sameRelay = nextUrl == relayUrl
    return copy(
        relayUrl = nextUrl,
        rendezvousUrl = relay.rendezvous_url.orEmpty().ifBlank { if (sameRelay) rendezvousUrl else "" },
        inviteCode = relay.access_token.orEmpty().ifBlank { if (sameRelay) inviteCode else "" }
    )
}

internal fun WorkspaceConfig.editingWorkspace(
    next: WorkspaceConfig,
    saved: WorkspaceConfig
): WorkspaceConfig {
    if (saved.passphrase.isBlank() || !sameWorkspace(saved) || sameWorkspace(next)) return next
    return next.copy(
        rendezvousUrl = next.rendezvousUrl.takeUnless { it == saved.rendezvousUrl }.orEmpty(),
        relayUrl = next.relayUrl.takeUnless { it == saved.relayUrl }.orEmpty(),
        inviteCode = next.inviteCode.takeUnless { it == saved.inviteCode }.orEmpty(),
        trustToken = next.trustToken.takeUnless { it == saved.trustToken }.orEmpty()
    )
}

internal val PeerDevice.discoveryId: String
    get() = endpoint_id.ifBlank { device_id }

internal val PeerDevice.isPaired: Boolean
    get() = device_id.startsWith("qr-")

internal fun mergeWorkspacePeers(
    known: List<PeerDevice>,
    incoming: List<PeerDevice>,
    paired: Boolean = false
): List<PeerDevice> {
    val byId = known.associateByTo(LinkedHashMap(), PeerDevice::discoveryId)
    for (peer in incoming) {
        val previous = byId[peer.discoveryId]
        val macs = (peer.macAddrs + previous?.macAddrs.orEmpty()).filter(String::isNotBlank).distinct()
        byId[peer.discoveryId] = when {
            paired -> peer.copy(macAddrs = macs)
            previous?.isPaired == true -> previous.copy(macAddrs = macs)
            else -> peer.copy(
                direct_addrs = peer.direct_addrs.ifEmpty { previous?.direct_addrs.orEmpty() },
                relay_url = peer.relay_url.ifBlank { previous?.relay_url.orEmpty() },
                macAddrs = macs
            )
        }
    }
    return byId.values.toList()
}

internal fun workspaceUnlockKey(namespaceId: String, legacyNamespaceId: String?, peer: PeerDevice): String =
    if (namespaceId == legacyNamespaceId) peer.discoveryId else "workspace/$namespaceId/${peer.discoveryId}"
