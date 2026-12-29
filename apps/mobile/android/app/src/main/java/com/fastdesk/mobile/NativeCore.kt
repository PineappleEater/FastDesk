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
    external fun generatePassphrase(): String
    external fun generateDeviceIdentity(): String
    external fun setDeviceIdentity(secretKeyHex: String): Boolean
    external fun deviceGroupAction(requestJson: String): String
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

    external fun rendezvousPeers(
        rendezvousUrl: String,
        inviteCode: String,
        passphrase: String,
        selfDeviceId: String
    ): String

    external fun connectPeer(passphrase: String, peerJson: String): String
    external fun sidecarHealth(baseUrl: String, trustToken: String): String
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

    external fun streamTakeClipboard(sessionGen: Long): String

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
        streamH: Int,
        pixelsPerPoint: Float,
        holdMs: Int,
        slopPx: Int,
        edgePx: Int,
        doubleTapMs: Int,
        doubleTapSlopPx: Int,
        wheelPerPixel: Float
    ): Long

    external fun touchDestroy(handle: Long)
    external fun touchSetMode(handle: Long, mode: Int)
    external fun touchSetModeReleasingJson(handle: Long, mode: Int): String
    external fun touchSetViewport(
        handle: Long,
        viewW: Float,
        viewH: Float,
        streamW: Int,
        streamH: Int,
        inputWidth: Float,
        inputHeight: Float
    )

    external fun touchProcessJson(
        handle: Long,
        pointsJson: String,
        nowMs: Long
    ): String

    external fun touchTickLongPressJson(handle: Long, nowMs: Long): String
    /** Call before a finger begins on the left key (1), the right key (2) or the scroll strip (3). */
    external fun touchLand(handle: Long, id: Int, place: Int)
    /** Bits 0 and 1: the left and right key are down. Bit 2: a finger scrolls on the strip.
     * Bit 3: left-button drag is engaged (double-tap-hold haptic transition).
     * From bit 8: how many fingers move the pointer, the page or the picture. */
    external fun touchState(handle: Long): Int
    /** Swipes with three fingers do what the trackpad of that computer does. */
    external fun touchSetRemoteMac(handle: Long, mac: Boolean)
    external fun touchApplyPinchPanJson(
        handle: Long,
        scaleDelta: Float,
        panDx: Float,
        panDy: Float
    ): String

    external fun touchResetZoomJson(handle: Long): String
    external fun touchSetScrollSpeed(handle: Long, wheelPerPixel: Float)
    external fun touchSetPointerSpeed(handle: Long, speed: Float)
    external fun touchSlidePictureJson(handle: Long, dx: Float, dy: Float): String
    /** Moves an enlarged picture along with the mouse. Unlike fingers this may go past its border. */
    external fun touchFollowJson(handle: Long, panX: Float, panY: Float): String
    external fun touchCoastPictureJson(handle: Long, dx: Float, dy: Float): String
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

    external fun monitorOpen(generation: Long, id: String): Long
    external fun monitorNext(token: Long): ByteArray?
    external fun monitorRefresh(token: Long)
    external fun monitorClose(token: Long)
    external fun resizeVirtualDisplay(generation: Long, width: Int, height: Int): String
    external fun coreSwitchDisplay(generation: Long, displayId: String): String
    external fun coreSetDisplayEnabled(displayId: String, enabled: Boolean): String
    external fun coreSetPrivacy(enabled: Boolean): String
    external fun coreSetBitrate(bitrateKbps: Int): String
    external fun coreForceIdr(): String
    /** "auto", "direct", "tailscale" or "relay". The stream status tells how the switch went. */
    external fun coreSetLine(line: String): Boolean
    external fun coreGetDisplays(): String
    external fun coreUnlockDesktop(password: String): String
    /** While enabled, the host reports where the pointer and the caret are. False when it cannot. */
    external fun coreWatchPointer(enabled: Boolean): Boolean
    /** Ask the host to take over or release its virtual microphone. Returns JSON {ok, active, device_name, message}. */
    external fun coreSetMicrophone(enabled: Boolean): String
    /** Send one chunk of mono 16-bit PCM microphone audio to the connected host. */
    external fun coreSendMicPcm(samples: ShortArray, sampleRate: Int): Boolean
    /** Mouse x and y, then caret x and y, as fractions of the desktop. The caret is -1 when unknown. */
    external fun corePointer(): FloatArray?
    /** The mouse of the computer: x and y as fractions of the desktop, and a number that rises with
     * every change. */
    external fun cursor(): DoubleArray?
    /** Blocks until the mouse moves again, or for [patienceMs]. */
    external fun cursorWait(seen: Long, patienceMs: Int): Long

    // v0.3.0: Encrypted LAN mDNS discovery & Wake-on-LAN
    external fun discoverLanPeers(
        passphrase: String,
        selfDeviceId: String,
        timeoutMs: Long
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
