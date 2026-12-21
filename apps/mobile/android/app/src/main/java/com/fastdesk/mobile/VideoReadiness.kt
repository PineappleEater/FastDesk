package com.fastdesk.mobile

/** Tracks presentation separately from receipt. A static desktop can send just one picture. */
internal class VideoReadiness {
    enum class Action { WAIT, READY, KEYFRAME, COMPATIBLE, NO_VIDEO, NO_RENDER }
    private var started: Long? = null
    private var received: Long? = null
    private var lastRequest: Long? = null
    private var warmupRequests = 0

    private fun reset() {
        started = null
        received = null
        lastRequest = null
        warmupRequests = 0
    }

    fun sample(
        now: Long, connected: Boolean, hasSurface: Boolean, packets: Boolean,
        presented: Boolean, decoderFailed: Boolean, canFallback: Boolean
    ): Action {
        if (!hasSurface || !connected) {
            reset()
            return Action.WAIT
        }
        if (presented && !decoderFailed) {
            // A subsequent display reconfiguration may happen between status polls.
            reset()
            return Action.READY
        }
        if (started == null) started = now
        if (packets && received == null) received = now
        if (decoderFailed || received?.let { now - it >= 4500 } == true) {
            return if (canFallback) Action.COMPATIBLE else Action.NO_RENDER
        }
        if (!packets && now - started!! >= 10000) return Action.NO_VIDEO
        // Some decoders hold two pictures before producing their first output.
        // An idle VFR host needs explicit requests to fill that queue. Limit
        // requests to startup and space them out even after delayed UI polls.
        val first = received
        val needsFrame = if (first == null) {
            lastRequest == null && now - started!! >= 1200
        } else {
            warmupRequests < 3 && now - first >= 350L * (1L shl warmupRequests)
        }
        if (needsFrame && lastRequest?.let { now - it >= 400 } != false) {
            lastRequest = now
            if (first != null) warmupRequests++
            return Action.KEYFRAME
        }
        return Action.WAIT
    }
}
