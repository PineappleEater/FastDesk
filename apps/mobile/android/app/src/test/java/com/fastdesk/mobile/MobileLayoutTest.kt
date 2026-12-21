package com.fastdesk.mobile

import org.junit.Assert.*
import org.junit.Test

class MobileLayoutTest {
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
}
