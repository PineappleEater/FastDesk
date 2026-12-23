package com.fastdesk.mobile

import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class PictureGlideTest {
    private val whole = floatArrayOf(0f, 0f, 400f, 300f)
    private val large = floatArrayOf(-200f, -150f, 600f, 450f)

    @Test fun glidesToANewPlaceWithoutPassingIt() {
        val glide = PictureGlide { true }
        assertArrayEquals(whole, glide.place(whole, 1), 0f)
        assertArrayEquals(whole, glide.place(large, 1), 0f)
        assertTrue(glide.moving)
        var last = 0f
        var steps = 0
        while (glide.moving && steps++ < 120) {
            glide.advance(1f / 60)
            val left = glide.place(large, 1)[0]
            assertTrue(left <= last && left >= -200f)
            last = left
        }
        assertTrue(steps in 15..60)
        assertEquals(-200f, last, 0f)
    }

    @Test fun staysUnderAFinger() {
        val glide = PictureGlide { true }
        glide.place(whole, 1)
        glide.hold()
        assertArrayEquals(large, glide.place(large, 1), 0f)
        assertFalse(glide.moving)
    }

    @Test fun startsAfreshForAnotherScreenAndWithoutAnimations() {
        val glide = PictureGlide { true }
        glide.place(whole, 1)
        assertArrayEquals(large, glide.place(large, 2), 0f)
        assertFalse(glide.moving)
        val still = PictureGlide { false }
        still.place(whole, 1)
        assertArrayEquals(large, still.place(large, 1), 0f)
    }
}
