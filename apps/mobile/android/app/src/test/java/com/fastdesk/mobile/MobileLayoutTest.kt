package com.fastdesk.mobile

import org.junit.Assert.*
import org.junit.Test
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect

class MobileLayoutTest {
    @Test fun virtualDesktopMatchesTheVideoAreaBeforeKeyboardInsets() {
        assertEquals(DesktopSize(984, 1920), DesktopSize.matching(440f, 860f, false, 1920))
        assertEquals(DesktopSize(1560, 1920), DesktopSize.matching(440f, 860f, true, 1920))
        assertEquals(DesktopSize(1920, 1360), DesktopSize.matching(844f, 420f, true, 1920))
        assertNull(DesktopSize.matching(0f, 0f, false, 1920))
    }

    @Test fun keyboardPreservesReadingSizeAndKeepsAnchorInView() {
        val before = TypingViewport(1f, 0f, 0f)
        val focus = before.focused(592f, 174f, 1920, 1080, 592f / 1920, .6f, .4f)
        val scale = focus.zoom * 174 / 1080
        assertEquals(888f, scale * 1920, 0.01f)
        assertEquals(0f, focus.x + 0.1f * 1920 * scale, 0.01f)
        assertEquals(0f, focus.y - 0.1f * 1080 * scale, 0.01f)
        val pad = TrackpadLayout(780f, 174f, 1920, 1080, 1f, true, true, typing = true)
        assertEquals(188f, pad.right, 0f)
    }

    @Test fun onlySplitWhenOneDesktopFitsBesideSettings() {
        assertFalse(MobileLayout(320, 540, true, false).split)
        assertFalse(MobileLayout(834, 1090, true, false).split)
        assertFalse(MobileLayout(592, 768, true, false).split)
        assertFalse(MobileLayout(1194, 760, true, true).split)
        assertTrue(MobileLayout(1194, 760, true, false).split)
        val landscape = MobileLayout(744, 298, true, false)
        assertTrue(landscape.split)
        assertEquals(218, landscape.previewHeight)
    }

    @Test fun multiDeviceGridsFitTheAvailableWindow() {
        assertEquals(1, MobileLayout(390, 730, false, false).columns)
        assertEquals(2, MobileLayout(834, 1090, false, false).columns)
        assertEquals(3, MobileLayout(1194, 760, false, false).columns)
        assertEquals(2, MobileLayout(1194, 760, false, true).columns)
    }

    @Test fun darwinMustNeverShowWindowsActions() {
        for (os in listOf("darwin", "Darwin 25", "macOS", "Linux")) assertFalse(isWindowsDesktop(os))
        for (os in listOf("Win32", "Windows 11")) assertTrue(isWindowsDesktop(os))
    }

    @Test fun landscapeControlsStayOnTheSidesWhenZoomed() {
        for (zoom in listOf(1f, 1.5f, 3f)) {
            val phone = TrackpadLayout(766f, 420f, 1920, 1080, zoom, true, true)
            assertTrue(phone.right >= 188f && phone.bottom == 0f)
            val tablet = TrackpadLayout(1130f, 790f, 1920, 1080, zoom, true, true)
            assertTrue(tablet.right >= 188f && tablet.bottom == 0f)
            val portrait = TrackpadLayout(390f, 820f, 1920, 1080, zoom, true, false)
            assertEquals(820f * 0.37f, portrait.bottom, 0.01f)
            assertFalse(TrackpadLayout(830f, 420f, 1920, 1080, zoom, false, true).visible)
        }
    }

    @Test fun shortcutRestsAtAnEdgeAndCoversNoOtherControl() {
        for ((w, h) in listOf(360f to 640f, 411f to 860f, 800f to 1180f, 860f to 411f, 1280f to 760f)) {
            for (mode in TouchControlMode.values()) for (bar in listOf(false, true)) {
                val wide = w > h
                val rail = if (wide && mode == TouchControlMode.TRACKPAD_RELATIVE) 64f else 0f
                val pad = TrackpadLayout(w - rail, h, 1920, 1080, 1f, mode == TouchControlMode.TRACKPAD_RELATIVE, wide)
                val controls = StreamControls(w, h, wide, false, mode, pad, bar, 0f)
                assertEquals(mode != TouchControlMode.DIRECT_TOUCH && (wide || pad.visible), controls.leftKey.height > 0f)
                assertEquals(!wide && pad.visible, controls.rightKey.height > 0f)
                val taken = controls.others + controls.leftKey
                var x = 0f
                while (x <= w) {
                    var y = 0f
                    while (y <= h) {
                        val rest = controls.rest(Offset(x, y))
                        assertTrue(rest == controls.slot || rest.x == controls.travel.left || rest.x == controls.travel.right)
                        val button = Rect(rest, 23.9f)
                        assertTrue("$w x $h $mode $rest", taken.none { it.height > 0f && it.overlaps(button) })
                        assertEquals(rest, controls.rest(rest))
                        y += 30f
                    }
                    x += 30f
                }
            }
        }
    }
}
