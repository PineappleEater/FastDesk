package com.fastdesk.mobile

import org.junit.Assert.*
import org.junit.Test

class SelectionGuessTest {
    private val down = MoonlightInputEventDto("mouse_button", action = BUTTON_ACTION_PRESS, button = BUTTON_LEFT)
    private val up = MoonlightInputEventDto("mouse_button", action = BUTTON_ACTION_RELEASE, button = BUTTON_LEFT)
    private fun at(x: Int, y: Int = 0) = MoonlightInputEventDto("mouse_move_abs", x = x.toShort(), y = y.toShort(), ref_w = 1920, ref_h = 1080)

    @Test fun aTapSelectsNothing() {
        assertFalse(SelectionGuess().ended(listOf(at(900, 500), down, at(905, 503), up), 0))
    }

    @Test fun aDragOrADoubleTapOffersCopy() {
        val drag = SelectionGuess()
        assertFalse(drag.ended(listOf(at(100), down), 0))
        assertFalse(drag.ended(listOf(at(130)), 20))
        assertTrue(drag.ended(listOf(up), 40))
        // The next tap right after a drag is not a double tap.
        assertFalse(drag.ended(listOf(down, up), 200))
        assertTrue(drag.ended(listOf(down, up), 500))
        assertFalse(drag.ended(listOf(down, up), 2_000))
    }

    @Test fun aPadAndTheRightButton() {
        val pad = SelectionGuess()
        assertFalse(pad.ended(listOf(down), 0))
        assertFalse(pad.ended(List(5) { MoonlightInputEventDto("mouse_move_rel", dx = 6) }, 10))
        assertTrue(pad.ended(listOf(up), 20))
        val right = MoonlightInputEventDto("mouse_button", action = BUTTON_ACTION_PRESS, button = BUTTON_RIGHT)
        assertFalse(pad.ended(listOf(right, at(0), at(500), right.copy(action = BUTTON_ACTION_RELEASE)), 600))
        // A reset while the button is down forgets the drag.
        assertFalse(pad.ended(listOf(down, at(0), at(400)), 3_000))
        pad.reset()
        assertFalse(pad.ended(listOf(up), 3_010))
    }
}
