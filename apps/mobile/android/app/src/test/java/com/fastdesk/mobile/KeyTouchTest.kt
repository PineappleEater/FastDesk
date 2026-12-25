package com.fastdesk.mobile

import com.fastdesk.mobile.KeyTouch.Step
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class KeyTouchTest {
    private val key = KeyTouch()

    @Test fun aTapClicksWhenTheFingerLifts() {
        assertFalse(key.touched)
        key.began(40f, 20f)
        assertTrue(key.touched && !key.held)
        key.moved(46f, 26f)
        assertEquals(Step.CLICK, key.ended())
        assertFalse(key.touched)
    }

    @Test fun aFingerThatSlidesDoesNothing() {
        key.began(40f, 20f)
        key.moved(40f, 31f)
        assertFalse(key.touched)
        key.moved(40f, 20f)
        assertEquals(Step.NOTHING, key.rested())
        assertEquals(Step.NOTHING, key.ended())
    }

    @Test fun aFingerThatRestsHoldsTheButtonAndMayMoveThen() {
        key.began(40f, 20f)
        assertEquals(Step.PRESS, key.rested())
        assertEquals(Step.NOTHING, key.rested())
        key.moved(90f, 90f)
        assertTrue(key.touched)
        assertEquals(Step.RELEASE, key.ended())
        assertFalse(key.held)
    }

    @Test fun aGestureOfTheSystemNeverClicks() {
        key.began(40f, 20f)
        assertEquals(Step.NOTHING, key.cancelled())
        key.began(40f, 20f)
        key.rested()
        assertEquals(Step.RELEASE, key.cancelled())
        assertEquals(Step.NOTHING, key.ended())
    }
}
