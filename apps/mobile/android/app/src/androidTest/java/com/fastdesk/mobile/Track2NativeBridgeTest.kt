package com.fastdesk.mobile

import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.input.TextFieldValue
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class Track2NativeBridgeTest {
    @Test
    fun sharedRecognizerLocksTheFirstAxisAndCancelsThePair() {
        val handle = NativeCore.precisionCreate()
        assertTrue(handle != 0L)
        try {
            fun sample(phase: String, x: Int, y: Int, t: Int): JSONObject {
                val input = JSONObject().put("phase", phase).put("x", x).put("y", y)
                    .put("fingers", 2).put("time_ms", t).put("single", true)
                return JSONObject(NativeCore.precisionProcess(handle, input.toString()))
            }
            sample("begin", 0, 0, 1)
            assertEquals("none", sample("move", 9, 5, 10).getString("kind"))
            assertEquals("switch", sample("move", 10, 5, 18).getString("kind"))
            assertEquals("switch", sample("move", 12, 90, 24).getString("kind"))
            assertEquals("cancel", sample("cancel", 12, 90, 25).getString("kind"))
            assertEquals("none", sample("end", 12, 90, 26).getString("kind"))
        } finally {
            NativeCore.precisionDestroy(handle)
        }
    }

    @Test
    fun disconnectedAssistantCannotFallBackToLocalHttp() {
        val response = NativeCore.mobileAction("", "", "agent", """{"action":"ask","text":"检查"}""")
        assertTrue(JSONObject(response).has("error"))
    }

    @Test
    fun repeatedBackspacePreservesSentinelAndComposition() {
        var value = emptyRemoteDraft()
        repeat(3) {
            val change = updateRemoteDraft(value, TextFieldValue(""))
            assertTrue(change.remoteBackspace)
            value = change.value
        }
        val composing = TextFieldValue("pin", TextRange(3), TextRange(0, 3))
        assertFalse(updateRemoteDraft(value, composing).remoteBackspace)
        assertFalse(updateRemoteDraft(composing, TextFieldValue("")).remoteBackspace)
        val lines = updateRemoteDraft(value, TextFieldValue("甲\n乙"))
        assertEquals("甲\n乙", lines.value.text.removePrefix(REMOTE_IME_SENTINEL))
    }
}
