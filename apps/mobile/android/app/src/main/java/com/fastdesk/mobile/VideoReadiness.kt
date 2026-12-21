package com.fastdesk.mobile

/** Tracks presentation separately from receipt. A static desktop can send just one picture. */
internal class VideoReadiness {
    enum class Action { WAIT, READY, KEYFRAME, COMPATIBLE, NO_VIDEO, NO_RENDER }
    private var started: Long? = null
    private var received: Long? = null
    private var requested = false

    fun sample(
        now: Long, connected: Boolean, hasSurface: Boolean, packets: Boolean,
        presented: Boolean, decoderFailed: Boolean, canFallback: Boolean
    ): Action {
        if (!hasSurface || !connected) {
            started = null
            received = null
            requested = false
            return Action.WAIT
        }
        if (presented && !decoderFailed) {
            // A subsequent display reconfiguration may happen between status polls.
            started = null
            received = null
            requested = false
            return Action.READY
        }
        if (started == null) started = now
        if (packets && received == null) received = now
        if (decoderFailed || received?.let { now - it >= 4500 } == true) {
            return if (canFallback) Action.COMPATIBLE else Action.NO_RENDER
        }
        if (!packets && now - started!! >= 10000) return Action.NO_VIDEO
        if (!requested && now - started!! >= 1200) {
            requested = true
            return Action.KEYFRAME
        }
        return Action.WAIT
    }
}
