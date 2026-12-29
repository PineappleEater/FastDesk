package com.fastdesk.mobile

import com.fastdesk.mobile.VideoReadiness.Action
import org.junit.Assert.*
import org.junit.Test

class VideoReadinessTest {
    private val gate = VideoReadiness()

    private fun sample(
        ms: Long, packets: Boolean = true, shown: Boolean = false,
        failed: Boolean = false, fallback: Boolean = true, surface: Boolean = true
    ) = gate.sample(ms, true, surface, packets, shown, failed, fallback)

    @Test fun onlyAPresentedFrameEnablesInput() {
        assertEquals(Action.WAIT, sample(0))
        assertEquals(Action.KEYFRAME, sample(1200))
        assertEquals(Action.WAIT, sample(1500))
        assertEquals(Action.READY, sample(1700, shown = true))
        assertEquals(Action.READY, sample(90000, shown = true))
        assertEquals(Action.WAIT, sample(90500, shown = false))
    }

    @Test fun aNewSurfaceGetsItsOwnGracePeriod() {
        sample(0)
        assertEquals(Action.WAIT, sample(6000, surface = false))
        assertEquals(Action.WAIT, sample(12000))
        assertEquals(Action.READY, sample(13000, shown = true))
    }

    @Test fun aQuietHostCanPrimeADecoderWithTwoFramesOfDelay() {
        assertEquals(Action.WAIT, sample(0))
        assertEquals(Action.WAIT, sample(300))
        assertEquals(Action.KEYFRAME, sample(450))
        assertEquals(Action.WAIT, sample(750))
        assertEquals(Action.KEYFRAME, sample(900))
        assertEquals(Action.READY, sample(1050, shown = true))
        assertEquals(Action.READY, sample(3000, shown = true))
    }

    @Test fun recoveryRequestsAreBoundedAndDoNotBurstAfterALatePoll() {
        sample(0)
        assertEquals(Action.KEYFRAME, sample(2000))
        assertEquals(Action.WAIT, sample(2020))
        assertEquals(Action.KEYFRAME, sample(2400))
        assertEquals(Action.KEYFRAME, sample(2800))
        assertEquals(Action.WAIT, sample(4000))
        assertEquals(Action.COMPATIBLE, sample(4500))
    }

    @Test fun requestsOneFallbackAndReportsFailureIfItCannotRender() {
        sample(0)
        assertEquals(Action.COMPATIBLE, sample(4500))
        assertEquals(Action.NO_RENDER, sample(5000, fallback = false))
        assertEquals(Action.COMPATIBLE, sample(5001, failed = true, shown = true))
        assertEquals(Action.NO_RENDER, sample(5002, failed = true, fallback = false))
    }

    @Test fun transportDelayIsNotADecoderFailure() {
        sample(0, packets = false)
        assertEquals(Action.KEYFRAME, sample(1500, packets = false))
        assertEquals(Action.WAIT, sample(5000, packets = false))
        assertEquals(Action.NO_VIDEO, sample(10000, packets = false))
        assertEquals(Action.WAIT, sample(10100))
    }

    @Test fun androidDefaultsToEightBitAndDoesNotReplayUnlockDuringRecovery() {
        val standard = StreamSessionOptions()
        assertEquals("h264", standard.videoCodec())
        assertFalse(standard.chroma444)
        assertEquals(2560, standard.width)
        assertEquals(60, standard.fps)
        val high = standard.withPreset(StreamPreset.TRUE_COLOR_OFFICE)
        assertEquals(150, high.dpiPercent)
        // The same 1280 points across, so buttons keep their size on a phone.
        assertEquals(200, standard.withPreset(StreamPreset.TRUE_COLOR_OFFICE, phone = true).dpiPercent)
        assertEquals(200, standard.withPreset(StreamPreset.BALANCED, phone = true).dpiPercent)
        assertEquals(150, standard.withPreset(StreamPreset.SMOOTH_LOW_BANDWIDTH, phone = true).dpiPercent)
        assertTrue(high.chroma444)
        assertEquals("hevc", high.videoCodec())
        val safe = CoreStreamStartRequestDto(
            passphrase = "", peer_endpoint_id = "test", unlock_password = "test",
            target_display_id = "secondary", display_mode = "virtual_extended",
            codec = "hevc", chroma444 = true, ten_bit = true,
            fallback_moonlight = StreamStartRequestDto(media_http_port = 0)
        ).compatibleVideo()
        assertEquals("h264", safe.codec)
        assertEquals(1280, safe.width)
        assertFalse(safe.ten_bit || safe.chroma444)
        assertEquals("secondary", safe.target_display_id)
        assertEquals("virtual_extended", safe.display_mode)
        assertNull(safe.unlock_password)
        assertNull(safe.fallback_moonlight)
    }

    @Test fun profileSelectionUsesReportedCapabilitiesWithoutBlockingUnknownDevices() {
        val high = VideoProfile(2560, 1600, 120, "hevc")
        assertEquals(VideoPlan(false, 60), chooseVideoPlan(high) { true })
        assertEquals(VideoPlan(false, 60), chooseVideoPlan(high) { null })
        assertEquals(VideoPlan(true, 60), chooseVideoPlan(high) { it.codec == "h264" })
        assertEquals(VideoPlan(true, 30), chooseVideoPlan(high) { it.fps <= 30 })
        val slow = VideoProfile(1920, 1080, 30, "h264")
        assertEquals(VideoPlan(false, 30), chooseVideoPlan(slow) { true })
        assertEquals(VideoPlan(true, 30), chooseVideoPlan(slow) { false })
    }
}
