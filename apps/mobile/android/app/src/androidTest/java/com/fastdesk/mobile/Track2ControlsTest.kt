package com.fastdesk.mobile

import androidx.compose.foundation.layout.size
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.mutableStateOf
import androidx.compose.ui.Modifier
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.click
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.unit.dp
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test

class Track2ControlsTest {
    @get:Rule
    val compose = createComposeRule()

    @Test
    fun navigationRoutesBackAndCameraResetIndependently() {
        val intents = mutableListOf<String>()
        compose.setContent {
            MaterialTheme {
                StreamNavigation("Test host", "本地", "返回多窗", true, false,
                    onBack = { intents += "back" }, onAi = { intents += "ai" },
                    onReset = { intents += "reset" }, onHelp = { intents += "help" },
                    onFullscreen = { intents += "fullscreen" })
            }
        }

        compose.onNodeWithContentDescription("返回多窗").performClick()
        compose.onNodeWithContentDescription("复位镜头").performClick()
        compose.runOnIdle { assertEquals(listOf("back", "reset"), intents) }
    }

    @Test
    fun precisionDoubleTapUsesTheConnectionEstablishedAfterComposition() {
        val connected = mutableStateOf(false)
        val events = mutableListOf<String>()
        compose.setContent {
            val ready = connected.value
            fun dispatch(event: PrecisionEvent) {
                if (ready && event.kind != "none") events += event.kind
            }
            MaterialTheme {
                PrecisionPad(
                    Modifier.size(290.dp, 210.dp),
                    adjustable = true, single = false, magnetic = false, dragLocked = false,
                    onDragHeight = {}, onBegin = { false }, onResult = { dispatch(it) },
                    onLeft = {}, onRight = {}, onScroll = { _, _ -> }, onDragLock = {},
                    onCancelInput = {}
                )
            }
        }
        compose.runOnIdle { connected.value = true }
        compose.onNodeWithText("双指轻移选择窗口").performTouchInput {
            click(center)
            advanceEventTime(100)
            click(center)
        }
        compose.runOnIdle { assertEquals(listOf("tap", "double"), events) }
    }

    @Test
    fun precisionPadSuppressesTakeoverTouchBeforeSendingTheNextTap() {
        var takeOver = true
        val events = mutableListOf<PrecisionEvent>()
        compose.setContent {
            MaterialTheme {
                PrecisionPad(
                    Modifier.size(290.dp, 210.dp),
                    adjustable = true, single = false, magnetic = false, dragLocked = false,
                    onDragHeight = {}, onBegin = { takeOver }, onResult = { events += it },
                    onLeft = {}, onRight = {}, onScroll = { _, _ -> }, onDragLock = {},
                    onCancelInput = {}
                )
            }
        }
        compose.onNodeWithText("双指轻移选择窗口").performTouchInput { click(center) }
        compose.runOnIdle {
            assertTrue(events.isEmpty())
            takeOver = false
        }
        compose.onNodeWithText("双指轻移选择窗口").performTouchInput { click(center) }
        compose.runOnIdle { assertEquals(listOf("tap"), events.map { it.kind }.filter { it != "none" }) }
    }
}
