package com.fastdesk.mobile

import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.input.TextFieldValue
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class Track2SessionTest {
    @Test
    fun deletingSentinelRepeatsRemoteBackspaceWithoutAffectingComposition() {
        var value = emptyRemoteDraft()
        repeat(3) {
            val update = updateRemoteDraft(value, TextFieldValue())
            assertTrue(update.remoteBackspace)
            value = update.value
            assertEquals(emptyRemoteDraft(), value)
        }
        val composition = TextFieldValue(REMOTE_IME_SENTINEL + "ni",
            TextRange(3), composition = TextRange(1, 3))
        val composing = updateRemoteDraft(value, composition)
        assertFalse(composing.remoteBackspace)
        assertEquals(composition, composing.value)
        val cancelled = updateRemoteDraft(composition, TextFieldValue())
        assertFalse(cancelled.remoteBackspace)
        assertEquals(emptyRemoteDraft(), cancelled.value)
    }

    @Test
    fun multilineDraftPreservesChineseWhitespaceAndNewlines() {
        val draft = " 你好\n第二行\n"
        val entry = TextFieldValue(REMOTE_IME_SENTINEL + draft, TextRange(draft.length + 1))
        val update = updateRemoteDraft(emptyRemoteDraft(), entry)
        assertEquals(draft, update.value.text.removePrefix(REMOTE_IME_SENTINEL))
        assertFalse(update.remoteBackspace)
        val imeReplacement = updateRemoteDraft(entry, TextFieldValue(draft, TextRange(2)))
        assertEquals(entry.text, imeReplacement.value.text)
        assertEquals(TextRange(3), imeReplacement.value.selection)
    }

    @Test
    fun croppedWindowCenterMapsBetweenTheStageAndHostScreen() {
        val viewport = MobileViewport(Size(420f, 680f), Size(1920f, 1080f))
        val window = MobileBounds(0.56f, 0.18f, 0.38f, 0.7f)
        val camera = viewport.crop(window)
        assertTrue(camera.zoom > 1f)
        val inStage = viewport.project(window.center, camera)
        assertEquals(210f, inStage.x, 0.002f)
        assertEquals(340f, inStage.y, 0.002f)
        val inStream = viewport.unproject(inStage, camera)
        assertEquals(window.center.x, inStream.x, 0.002f)
        assertEquals(window.center.y, inStream.y, 0.002f)
        assertEquals(0f, viewport.unproject(Offset(-10000f, -10000f), camera).x)
        assertEquals(1f, viewport.unproject(Offset(10000f, 10000f), camera).y)
    }

    @Test
    fun selectionQueuePreservesActionsWhileCoalescingHandleMoves() = runBlocking {
        val pending = MobileSelectionQueue()
        pending.add(MobileSelectionRequest("word", Offset(0.1f, 0.1f), 1))
        pending.add(MobileSelectionRequest("start", Offset(0.11f, 0.15f), 1))
        pending.add(MobileSelectionRequest("start", Offset(0.12f, 0.15f), 1))
        pending.add(MobileSelectionRequest("copy", null, 1))
        pending.add(MobileSelectionRequest("clear", null, 2))

        assertEquals("word", pending.next().action)
        assertEquals(Offset(0.12f, 0.15f), pending.next().point)
        assertEquals("copy", pending.next().action)
        assertEquals("clear", pending.next().action)
    }

    @Test
    fun agentPollsAnalysisAndKeepsTheCurrentConfirmationId() {
        val state = MobileAgentState()
        state.update(MobileResponse(id = "analysis", state = "thinking"), true)
        assertTrue(state.polling)
        assertFalse(state.running)
        state.update(MobileResponse(id = "proposal", state = "ready"), true)
        assertFalse(state.polling)
        state.starting = true
        assertTrue(state.running)
        state.starting = false
        state.update(MobileResponse(id = "consent", seq = 5, state = "confirm", confirmation = "Allow?"), true)
        state.update(MobileResponse(id = "consent", seq = 4, state = "running"), true)
        assertEquals("consent", state.response.id)
        assertFalse(state.running)
        state.update(MobileResponse(id = "paused", seq = 6, state = "paused"), true)
        assertEquals("paused", state.response.id)
    }

    @Test
    fun backgroundAndUnacknowledgedTakeoverCannotRenewTheAgentLease() {
        val state = MobileAgentState()
        state.update(MobileResponse(id = "task", state = "running"), false)
        assertTrue(state.canPoll(foreground = true))
        assertFalse(state.canPoll(foreground = false))

        state.pauseRequired = true
        assertTrue(state.needsTakeover)
        assertFalse(state.canPoll(foreground = true))
        state.update(MobileResponse(id = "paused", state = "paused"), false)
        state.pauseRequired = false
        assertFalse(state.canPoll(foreground = true))
        assertFalse(state.needsTakeover)

        state.update(MobileResponse(id = "review", state = "confirm"), false)
        assertTrue(state.needsTakeover)
    }

    @Test
    fun desktopActionsIdentifyTunnelSessionsIndependentlyOfTheForwardingPort() {
        val first = TunnelConnectResp(
            ok = true, session_id = 17, peer_endpoint_id = "desktop-one", local_sidecar_port = 27995
        )
        val second = first.copy(session_id = 18, peer_endpoint_id = "desktop-two")
        assertEquals("fastdesk-tunnel://17", desktopActionBaseUrl(first, ""))
        assertEquals("fastdesk-tunnel://18", desktopActionBaseUrl(second, "explicit token"))
        val legacy = first.copy(session_id = 0, peer_endpoint_id = "")
        assertEquals(null, desktopActionBaseUrl(legacy, ""))
        assertEquals("http://127.0.0.1:27995", desktopActionBaseUrl(legacy, "legacy token"))
    }
}
