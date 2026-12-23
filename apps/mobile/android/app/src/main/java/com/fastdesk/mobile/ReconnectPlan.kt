package com.fastdesk.mobile

import kotlinx.coroutines.delay

/** When to try again after a desktop drops or does not open. `ReconnectPlan.swift` follows the same steps. */
internal class ReconnectPlan {
    private var tries = 0

    /** Milliseconds before the next try, or null to stop trying. */
    fun next(opened: Boolean = true): Long? = if (tries >= (if (opened) LIMIT else FIRST_LIMIT)) null else (STEPS.getOrNull(tries) ?: LONGEST).also { tries++ }

    fun reset() { tries = 0 }

    companion object {
        private val STEPS = listOf(0L, 1_000L, 2_000L, 4_000L)
        private const val LONGEST = 8_000L

        /** Several minutes with the app open and the network up. After that the
         *  computer is most likely off, and the screen offers a manual retry. */
        const val LIMIT = 20

        /** A computer that just started or woke up may need a moment. Do not wait longer for one that is off. */
        const val FIRST_LIMIT = 3

        /** A returning network, a reopened app or Try now ends the wait early.
         *  Without a network, try rarely in case the system reports it wrongly. */
        fun due(waited: Long, delay: Long, online: Boolean, visible: Boolean, nudged: Boolean): Boolean =
            visible && if (online) nudged || waited >= delay else waited >= 30_000L
    }
}

/** Returns true when something changed that makes a fresh series of tries worthwhile. */
internal suspend fun waitToReconnect(delayMs: Long, visible: () -> Boolean): Boolean {
    val seen = NetworkChangeNotifications.nudges.get()
    val start = android.os.SystemClock.elapsedRealtime()
    while (true) {
        val nudged = NetworkChangeNotifications.nudges.get() != seen
        val waited = android.os.SystemClock.elapsedRealtime() - start
        if (ReconnectPlan.due(waited, delayMs, NetworkChangeNotifications.online, visible(), nudged)) return nudged
        delay(200)
    }
}
