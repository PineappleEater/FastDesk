package com.fastdesk.mobile

import java.util.concurrent.CountDownLatch
import java.util.concurrent.LinkedBlockingQueue
import java.util.concurrent.TimeUnit
import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.async
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class NativeStreamSessionTest {
    private val calls = LinkedBlockingQueue<String>()
    private val entered = CountDownLatch(1)
    private val resume = CountDownLatch(1)
    private val coordinator = NativeStreamSessionCoordinator(
        startNative = {
            calls.add("start $it")
            if (it == "blocked") pauseWorker()
            it
        },
        stopNative = { calls.add("stop") }
    )

    private fun pauseWorker(): String {
        entered.countDown()
        assertTrue(resume.await(5, TimeUnit.SECONDS))
        return "prepared"
    }

    @Test
    fun closingDuringPreparationPreventsNativeStart() = runBlocking {
        val page = coordinator.Session()
        val pending = async(start = CoroutineStart.UNDISPATCHED) {
            page.start(::pauseWorker) { it }
        }
        assertTrue(entered.await(5, TimeUnit.SECONDS))
        page.close({ calls.add("release") }, { calls.add("cleanup") })
        resume.countDown()
        assertNull(pending.await())
        page.stop()
        assertEquals(listOf("release", "cleanup"), calls.toList())
    }

    @Test
    fun cancellingDuringPreparationPreventsNativeStart() = runBlocking {
        val page = coordinator.Session()
        val pending = async(start = CoroutineStart.UNDISPATCHED) {
            page.start(::pauseWorker) { it }
        }
        assertTrue(entered.await(5, TimeUnit.SECONDS))
        pending.cancel()
        resume.countDown()
        pending.join()
        page.stop()
        assertTrue(calls.isEmpty())
    }

    @Test
    fun closeDuringNativeStartStopsTheOldStreamBeforeTheNextStart() = runBlocking {
        val old = coordinator.Session()
        val pending = async(start = CoroutineStart.UNDISPATCHED) {
            old.start({ "blocked" }) { it }
        }
        assertTrue(entered.await(5, TimeUnit.SECONDS))
        old.close({ calls.add("release") }, { calls.add("cleanup") })
        val next = coordinator.Session()
        val starting = async(start = CoroutineStart.UNDISPATCHED) {
            next.start({ "next" }) { it }
        }
        resume.countDown()
        pending.await()
        starting.await()
        old.stop()
        assertEquals(listOf("start blocked", "release", "cleanup", "stop", "start next"), calls.toList())
        next.stop()
    }

    @Test
    fun staleDisposeCannotStopTheReplacementStream() = runBlocking {
        val old = coordinator.Session()
        old.start({ "first" }) { it }
        val next = coordinator.Session()
        next.start({ "next" }) { it }
        old.close({}, { calls.add("cleanup") })
        old.stop()
        assertEquals(listOf("start first", "start next", "cleanup"), calls.toList())
        next.stop()
        assertEquals("stop", calls.last())
    }
}
