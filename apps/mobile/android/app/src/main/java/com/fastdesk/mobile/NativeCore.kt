package com.fastdesk.mobile

import kotlinx.serialization.json.Json

object NativeCore {
    init {
        System.loadLibrary("fastdesk_mobile_core")
    }

    val json = Json {
        ignoreUnknownKeys = true
        encodeDefaults = true
    }

    init {
        // The application may receive route callbacks before a user opens a session.
        NetworkChangeNotifications.notifyNativeCore = ::notifyNetworkChange
    }

    private external fun notifyNetworkChange()

    external fun deriveWorkspaceJson(passphrase: String): String
    external fun deriveWorkspaceJsonWithKdf(passphrase: String, kdfVersion: Int): String
    external fun generatePassphrase(): String
    external fun parseQrUri(uri: String): String
    external fun parseRelayUri(uri: String): String
    external fun buildQrUri(payloadJson: String): String

    external fun rendezvousAnnounce(
        rendezvousUrl: String,
        inviteCode: String,
        passphrase: String,
        announcementJson: String,
        ttlSecs: Long
    ): String
    external fun rendezvousAnnounceWithKdf(
        rendezvousUrl: String,
        inviteCode: String,
        passphrase: String,
        announcementJson: String,
        ttlSecs: Long,
        kdfVersion: Int
    ): String

    external fun rendezvousPeers(
        rendezvousUrl: String,
        inviteCode: String,
        passphrase: String,
        selfDeviceId: String
    ): String
    external fun rendezvousPeersWithKdf(
        rendezvousUrl: String,
        inviteCode: String,
        passphrase: String,
        selfDeviceId: String,
        kdfVersion: Int
    ): String

    external fun connectPeer(passphrase: String, peerJson: String): String
    external fun connectPeerWithKdf(passphrase: String, peerJson: String, kdfVersion: Int): String
    external fun sidecarHealth(baseUrl: String, trustToken: String): String
    external fun agentGeneration(): String
    external fun agentIdentity(secret: String): String
    external fun mobileAction(baseUrl: String, trustToken: String, operation: String, payload: String): String
    external fun precisionCreate(): Long
    external fun precisionDestroy(handle: Long)
    external fun precisionProcess(handle: Long, payload: String): String
    external fun tunnelStatus(sessionId: Long): String
    external fun disconnectPeer(sessionId: Long): Boolean

    external fun sidecarPreview(
        baseUrl: String,
        trustToken: String,
        refresh: Boolean,
        maxWidth: Int
    ): String

    external fun sidecarGetClipboard(
        baseUrl: String,
        trustToken: String,
        sinceSha: String
    ): String

    external fun streamPushClipboardText(
        sessionGen: Long,
        baseUrl: String,
        trustToken: String,
        text: String
    ): String

    external fun sidecarPushClipboardText(
        baseUrl: String,
        trustToken: String,
        text: String
    ): String

    external fun sidecarListFiles(
        baseUrl: String,
        trustToken: String,
        path: String
    ): String

    external fun sidecarUploadFile(
        baseUrl: String,
        trustToken: String,
        remoteDir: String,
        filename: String,
        bytes: ByteArray
    ): String

    external fun sidecarDownloadFile(
        baseUrl: String,
        trustToken: String,
        remotePath: String
    ): ByteArray?

    external fun sidecarSystemAction(
        baseUrl: String,
        trustToken: String,
        action: String,
        enabledTri: Int
    ): String

    external fun sidecarSetPrivacy(
        baseUrl: String,
        trustToken: String,
        enabled: Boolean
    ): String

    external fun sidecarGetDisplayScale(
        baseUrl: String,
        trustToken: String
    ): String

    external fun sidecarSetDisplayScale(
        baseUrl: String,
        trustToken: String,
        percent: Int
    ): String

    external fun touchCreate(
        mode: Int,
        viewW: Float,
        viewH: Float,
        streamW: Int,
        streamH: Int
    ): Long

    external fun touchDestroy(handle: Long)
    external fun touchSetMode(handle: Long, mode: Int)
    external fun touchSetModeReleasingJson(handle: Long, mode: Int): String
    external fun touchSetViewport(
        handle: Long,
        viewW: Float,
        viewH: Float,
        streamW: Int,
        streamH: Int
    )

    external fun touchProcessJson(
        handle: Long,
        pointsJson: String,
        nowMs: Long
    ): String

    external fun touchTickLongPressJson(handle: Long, nowMs: Long): String
    external fun touchSetDragLockJson(handle: Long, enabled: Boolean): String
    external fun touchApplyPinchPanJson(
        handle: Long,
        scaleDelta: Float,
        panDx: Float,
        panDy: Float
    ): String

    external fun touchResetZoomJson(handle: Long): String
    external fun shortcutEventsJson(shortcutName: String): String

    external fun streamStart(requestJson: String): String
    external fun streamStop()
    external fun streamRequestIdr()
    external fun streamStatusJson(): String
    external fun streamSendInputJson(eventsJson: String): Int
    external fun streamNextFrame(sessionGen: Long, timeoutMs: Long): ByteArray?
    external fun streamAudioGeneration(): Long
    external fun streamNextAudioPacket(generation: Long, timeoutMs: Long): ByteArray?

    // v0.3.0: Native FastDesk Core (fastdesk-core/1) streaming & live controls
    external fun coreStartStream(requestJson: String): String
    external fun coreConnect(requestJson: String): String
    external fun coreSetDisplay(
        displayMode: String,
        targetDisplayId: String,
        width: Int,
        height: Int,
        fps: Int,
        dpiPercent: Int
    ): String
    external fun coreSetDisplayForGeneration(
        expectedGen: Long,
        displayMode: String,
        targetDisplayId: String,
        width: Int,
        height: Int,
        fps: Int,
        dpiPercent: Int
    ): String

    external fun coreSetDisplayEnabled(displayId: String, enabled: Boolean): String
    external fun coreSetPrivacy(enabled: Boolean): String
    external fun coreSetBitrate(bitrateKbps: Int): String
    external fun coreForceIdr(): String
    external fun coreGetDisplays(): String
    external fun coreUnlockDesktop(password: String): String

    // v0.3.14: Low-latency 10ms Opus microphone uplink & gamepad passthrough
    external fun coreMicHasNativeOpus(): Boolean
    external fun coreMicSetEnabled(enabled: Boolean): String
    external fun coreMicPushPcm(samples: ShortArray, count: Int): Int
    external fun coreMicSendOpus(payload: ByteArray, length: Int, flags: Int, captureTsUs: Int): Int
    external fun coreGamepadArrive(slot: Int, kind: Int, capabilities: Int): String
    external fun coreGamepadDisconnect(slot: Int): String
    external fun coreGamepadRefresh(slot: Int): Int
    external fun coreGamepadSendState(
        slot: Int,
        seq: Int,
        buttons: Int,
        lt: Int,
        rt: Int,
        lx: Int,
        ly: Int,
        rx: Int,
        ry: Int,
        tsMs: Long
    ): Int
    external fun coreGamepadPollRumble(): String

    // v0.3.0: Encrypted LAN mDNS discovery & Wake-on-LAN
    external fun discoverLanPeers(
        passphrase: String,
        selfDeviceId: String,
        timeoutMs: Long
    ): String
    external fun discoverLanPeersWithKdf(
        passphrase: String,
        selfDeviceId: String,
        timeoutMs: Long,
        kdfVersion: Int
    ): String

    external fun sendWol(macAddr: String, broadcastAddr: String): String

    // v0.3.0: Sidecar shared persistent terminal, Unicode IME input, Win11 unlock & remote WoL
    external fun terminalListSessions(baseUrl: String, trustToken: String): String
    external fun terminalCreateSession(
        baseUrl: String,
        trustToken: String,
        shell: String,
        title: String,
        cols: Int,
        rows: Int
    ): String

    external fun terminalSendInput(
        baseUrl: String,
        trustToken: String,
        sessionId: String,
        data: String
    ): String

    external fun terminalResize(
        baseUrl: String,
        trustToken: String,
        sessionId: String,
        cols: Int,
        rows: Int
    ): String

    external fun terminalPollOutput(
        baseUrl: String,
        trustToken: String,
        sessionId: String,
        offset: Long
    ): String

    external fun terminalDeleteSession(
        baseUrl: String,
        trustToken: String,
        sessionId: String
    ): String

    external fun sidecarInputText(
        baseUrl: String,
        trustToken: String,
        text: String
    ): String

    external fun sidecarUnlockDesktop(
        baseUrl: String,
        trustToken: String,
        password: String
    ): String

    external fun sidecarWol(
        baseUrl: String,
        trustToken: String,
        macAddrsJson: String
    ): String
}
