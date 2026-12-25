package com.fastdesk.mobile

import org.junit.Assert.*
import org.junit.Test
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.Size
import kotlin.math.abs

class MobileLayoutTest {
    @Test fun virtualDesktopMatchesTheVideoAreaBeforeKeyboardInsets() {
        // The same numbers as LayoutTests.swift.
        assertEquals(DesktopSize(984, 1920), DesktopSize.matching(440f, 860f, false, false, 1920))
        assertEquals(DesktopSize(1408, 1920), DesktopSize.matching(440f, 860f, false, true, 1920))
        assertEquals(DesktopSize(1920, 1240), DesktopSize.matching(832f, 420f, true, true, 1920))
        assertNull(DesktopSize.matching(0f, 0f, false, true, 1920))
    }

    @Test fun keyboardPreservesReadingSizeAndKeepsAnchorInView() {
        val before = TypingViewport(1f, 0f, 0f)
        val focus = before.focused(592f, 174f, 1920, 1080, 592f / 1920, .6f, .4f)
        val scale = focus.zoom * 174 / 1080
        assertEquals(888f, scale * 1920, 0.01f)
        assertEquals(0f, focus.x + 0.1f * 1920 * scale, 0.01f)
        assertEquals(0f, focus.y - 0.1f * 1080 * scale, 0.01f)
        val pad = TrackpadLayout(780f, 174f, 1920, 1080, 1f, true, true, typing = true)
        assertEquals(180f, pad.right, 0f)
    }

    @Test fun typingFollowsThePointerOnlyWhenItLeavesTheMiddle() {
        // The same numbers as LayoutTests.swift.
        assertNull(TypingViewport.following(.5f, .5f, 400f, 300f, 1600f, 900f, 0f, 0f))
        assertNull(TypingViewport.following(.57f, .59f, 400f, 300f, 1600f, 900f, 0f, 0f))
        assertEquals(-280f to 0f, TypingViewport.following(.75f, .5f, 400f, 300f, 1600f, 900f, 0f, 0f))
        assertEquals(600f to 300f, TypingViewport.following(0f, 0f, 400f, 300f, 1600f, 900f, 0f, 0f))
        assertNull(TypingViewport.following(0f, 0f, 400f, 300f, 1600f, 900f, 600f, 300f))
        assertNull(TypingViewport.following(0f, .5f, 400f, 300f, 400f, 900f, 0f, 0f))
    }

    @Test fun theMouseIsAsFarAcrossTheViewAsAcrossTheDesktop() {
        // The same numbers as LayoutTests.swift.
        fun carry(from: Float, to: Float, pan: Float) =
            TypingViewport.carried(from, .5f, to, .5f, 400f, 300f, 1600f, 900f, pan, 0f).first
        fun seen(x: Float, pan: Float) = (x - .5f) * 1600f + pan + 200f
        for (i in 0..20) assertEquals(i * 20f, seen(i / 20f, carry(.5f, i / 20f, 0f)), .01f)
        // Two fingers put the picture elsewhere. On the way back the mouse never turns around, stays in
        // view, and the picture rests whenever the mouse does.
        for (start in listOf(-190f, -60f, 40f, 185f)) for ((from, to) in listOf(.3f to .95f, .7f to .05f)) {
            var x = from
            val at = (from - .5f) * 400f
            var pan = (.5f - from) * 1200f + start.coerceIn(-184f - at, 184f - at)
            assertEquals(pan, carry(x, x, pan), .01f)
            val step = (to - from) / 200
            repeat(200) {
                val next = carry(x, x + step, pan)
                assertTrue((seen(x + step, next) - seen(x, pan)) * (if (step > 0) 1 else -1) > -.01f)
                x += step
                pan = next
                assertTrue(seen(x, pan) in 0f..400f)
            }
            assertTrue(abs(seen(x, pan) - x * 400f) < abs(start) / 2 + .1f)
        }
    }

    @Test fun theMouseIsNeverTooSmallToFindAndItsTipStaysOnTheSpot() {
        val small = CursorPlacement.frame(Size(24f, 38f), Offset(2f, 3f), 24f / 3840, .5f, .2f,
            Rect(Offset(-100f, -50f), Size(440f, 275f)), 1f)
        assertEquals(24f, small.height, .01f)
        assertEquals(120f - 48f / 38, small.left, .01f)
        assertEquals(5f - 72f / 38, small.top, .01f)
        val near = CursorPlacement.frame(Size(24f, 38f), Offset.Zero, 24f / 3840, 0f, 0f, Rect(0f, 0f, 4400f, 2750f), 1f)
        assertEquals(27.5f, near.width, .01f)
    }

    @Test fun oneDesktopKeepsOneReadableColumn() {
        for ((w, h) in listOf(320 to 540, 834 to 1090, 1194 to 760, 744 to 298)) {
            val layout = MobileLayout(w, h, true, false)
            assertEquals(1, layout.columns)
            assertEquals(minOf(720, w), layout.contentWidth)
        }
        assertEquals(148, MobileLayout(744, 298, true, false).previewHeight)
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
            assertTrue(phone.right >= 180f && phone.bottom == 0f)
            val tablet = TrackpadLayout(1130f, 790f, 1920, 1080, zoom, true, true)
            assertTrue(tablet.right >= 180f && tablet.bottom == 0f)
            val portrait = TrackpadLayout(390f, 820f, 1920, 1080, zoom, true, false)
            assertEquals(260f, portrait.bottom, 0.01f)
            assertEquals(600f * 0.34f, TrackpadLayout(390f, 600f, 1920, 1080, zoom, true, false).bottom, 0.01f)
            val (left, right) = portrait.mouseKeys(390f, 820f)!!
            assertTrue(left.right == right.left && left.width == right.width && left.height >= 44f)
            assertFalse(TrackpadLayout(830f, 420f, 1920, 1080, zoom, false, true).visible)
        }
    }

    /** The controls stay on screen, apart from each other and off the picture. */
    @Test fun dockNeverCoversThePicture() {
        fun Rect.holds(other: Rect) = left <= other.left && top <= other.top && right >= other.right && bottom >= other.bottom
        for ((w, h) in listOf(320f to 548f, 360f to 740f, 411f to 860f, 800f to 1180f,
            640f to 336f, 780f to 360f, 891f to 411f, 1280f to 760f)) {
            val wide = w > h
            val screen = Rect(0f, 0f, w, h)
            for (housing in if (wide) listOf(0f, 48f) else listOf(0f)) for (mouseKey in listOf(false, true)) {
                val dock = DockLayout(w, h, wide, housing, 24f, mouseKey)
                val bar = dock.bar!!
                val parts = listOfNotNull(bar, dock.leftKey, dock.fold)
                assertEquals(wide, dock.fold != null)
                // Phones 360 dp wide still get their mouse key.
                assertEquals(mouseKey && wide && h >= 360f, dock.leftKey != null)
                parts.forEachIndexed { index, part ->
                    assertTrue("$w x $h $part", screen.holds(part) && part.width >= 44f && part.height >= 44f)
                    assertFalse("$w x $h $part", part.overlaps(dock.canvas) || part.overlaps(dock.panel))
                    parts.drop(index + 1).forEach { assertFalse("$w x $h", part.overlaps(it)) }
                }
                assertTrue(((if (wide) bar.height else bar.width) - 8f) / 5 >= if (wide && h < 400f) 44f else 48f)
                if (!wide) assertEquals(w / 2, bar.center.x, 0.01f)
                assertTrue(bar.left >= housing && screen.holds(dock.panel) && screen.holds(dock.canvas))

                val folded = DockLayout(w, h, wide, housing, 24f, mouseKey, folded = true)
                assertEquals(wide, folded.canvas == screen)
                assertTrue(folded.leftKey == null && folded.fold.let { it == null || screen.holds(it) })
                val typing = DockLayout(w, h, wide, housing, 24f, mouseKey, typing = true)
                assertTrue(typing.bar == null && typing.fold == null && typing.canvas == screen)
            }
        }
    }

    @Test fun theTopOfThePictureGoesOnBehindTheCamera() {
        val whole = PictureTop.place(Rect(0f, 0f, 1080f, 1900f), 1080f, 3f)!!
        assertEquals(PictureTop.Place(0f, 1080f, 0f, 0f, 1f, 0f), whole)
        // Enlarged and moved: the row at the top of the view, not the first row of the picture.
        val enlarged = PictureTop.place(Rect(-540f, -950f, 1620f, 2850f), 1080f, 3f)!!
        assertEquals(PictureTop.Place(0f, 1080f, 0f, .25f, .75f, .25f), enlarged)
        // Narrower than the view: only above the picture.
        assertEquals(PictureTop.Place(100f, 340f, 0f, 0f, 1f, 0f), PictureTop.place(Rect(100f, 0f, 340f, 1900f), 1080f, 3f))
        // A picture that is a little too short: the strip reaches down to it.
        assertEquals(2f, PictureTop.place(Rect(0f, 2f, 1080f, 1898f), 1080f, 3f)!!.gap)
        // A bar above the picture stays a bar.
        assertNull(PictureTop.place(Rect(0f, 600f, 1080f, 1200f), 1080f, 3f))
        assertNull(PictureTop.place(Rect(0f, -1900f, 1080f, 0f), 1080f, 3f))

        val row = IntArray(PictureTop.PARTS * 2) { 0xff shl 24 or (it shl 16) or (200 shl 8) or 7 }
        val means = PictureTop.means(row)
        assertEquals(PictureTop.PARTS, means.size)
        assertEquals(0xff shl 24 or (200 shl 8) or 7, means.first())
        assertEquals(row[row.size - 2], means.last())
        assertEquals(List(PictureTop.PARTS) { -1 }, PictureTop.means(intArrayOf(-1)))
        assertTrue(PictureTop.means(intArrayOf()).isEmpty())
    }
}
