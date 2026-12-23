package com.fastdesk.mobile

import kotlin.math.hypot

/** The computer does not report selections. Watches the left button for a drag or a double-click. */
internal class SelectionGuess {
    private var down = false
    private var second = false
    private var travel = 0f
    private var lastX = 0f
    private var lastY = 0f
    private var known = false
    private var pressedAt = -1L

    fun reset() {
        down = false
        known = false
        pressedAt = -1L
    }

    /** True when these events finished what probably selected something. */
    fun ended(events: List<MoonlightInputEventDto>, now: Long): Boolean {
        var result = false
        for (event in events) when (event.kind) {
            "mouse_button" -> when {
                event.button != BUTTON_LEFT -> pressedAt = -1L
                event.action == BUTTON_ACTION_PRESS -> {
                    second = pressedAt >= 0 && now - pressedAt < 500
                    pressedAt = now
                    down = true
                    travel = 0f
                }
                down -> {
                    down = false
                    if (travel > 24 || second) result = true
                    if (travel > 24) pressedAt = -1L
                }
            }
            "mouse_move_abs" -> {
                val x = event.x.toFloat()
                val y = event.y.toFloat()
                if (down && known) travel += hypot(x - lastX, y - lastY)
                lastX = x
                lastY = y
                known = true
            }
            "mouse_move_rel" -> if (down) travel += hypot(event.dx.toFloat(), event.dy.toFloat())
        }
        return result
    }
}
