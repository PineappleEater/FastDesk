package com.fastdesk.mobile

import kotlin.math.hypot

/** What a finger on a mouse key means. A key on glass cannot be felt, so resting a thumb on it,
 * brushing over it or swiping up from the edge of the screen must not click.
 * Keep it the same as `KeyTouch.swift`. Lengths are in dp. */
internal class KeyTouch {
    enum class Step { NOTHING, PRESS, RELEASE, CLICK }

    private var start: Pair<Float, Float>? = null
    var held = false
        private set

    /** On the key and not sliding away: worth showing. */
    val touched get() = held || start != null

    fun began(x: Float, y: Float) {
        start = x to y
        held = false
    }

    fun moved(x: Float, y: Float) {
        val from = start ?: return
        if (!held && hypot(x - from.first, y - from.second) > SLOP) start = null
    }

    fun rested(): Step {
        if (start == null || held) return Step.NOTHING
        held = true
        return Step.PRESS
    }

    fun ended(): Step = (if (held) Step.RELEASE else if (start != null) Step.CLICK else Step.NOTHING).also { clear() }

    /** The system took the finger away, for example to go to the home screen. */
    fun cancelled(): Step = (if (held) Step.RELEASE else Step.NOTHING).also { clear() }

    private fun clear() {
        start = null
        held = false
    }

    companion object {
        /** A still finger holds the button down after this long, for dragging with another finger. */
        const val HOLD_AFTER_MS = 250L
        /** How long a click keeps the button down. Some programs look at the button only once per picture. */
        const val CLICK_MS = 50L
        /** A finger that slides further than this did not mean the key. */
        const val SLOP = 10f
    }
}
