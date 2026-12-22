package com.fastdesk.mobile

import org.junit.Assert.*
import org.junit.Test

class MobileLayoutTest {
    @Test fun virtualDesktopMatchesTheVideoAreaBeforeKeyboardInsets() {
        assertEquals(DesktopSize(984, 1920), DesktopSize.matching(440f, 860f, false, 1920))
        assertEquals(DesktopSize(1608, 1920), DesktopSize.matching(440f, 860f, true, 1920))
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
            assertTrue(portrait.right == 0f && portrait.bottom > 0f)
            assertFalse(TrackpadLayout(830f, 420f, 1920, 1080, zoom, false, true).visible)
        }
    }
}
