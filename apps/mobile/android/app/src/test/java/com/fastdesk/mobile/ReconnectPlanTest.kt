package com.fastdesk.mobile

import org.junit.Assert.*
import org.junit.Test

class ReconnectPlanTest {
    @Test fun slowsDownThenStops() {
        val plan = ReconnectPlan()
        val delays = generateSequence { plan.next() }.toList()
        assertEquals(ReconnectPlan.LIMIT, delays.size)
        assertEquals(listOf(0L, 1_000L, 2_000L, 4_000L, 8_000L, 8_000L), delays.take(6))
        assertNull(plan.next())
        plan.reset()
        assertEquals(0L, plan.next())
        plan.reset()
        assertEquals(listOf(0L, 1_000L, 2_000L), generateSequence { plan.next(opened = false) }.toList())
    }

    @Test fun waitsForTheAppAndTheNetwork() {
        fun due(waited: Long, online: Boolean = true, visible: Boolean = true, nudged: Boolean = false) =
            ReconnectPlan.due(waited, 8_000L, online, visible, nudged)
        assertFalse(due(7_900L))
        assertTrue(due(8_000L))
        assertTrue(due(0L, nudged = true))
        assertFalse(due(100_000L, visible = false, nudged = true))
        assertFalse(due(29_000L, online = false, nudged = true))
        assertTrue(due(30_000L, online = false))
    }
}
