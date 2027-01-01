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

    @Test fun theKeysAndTheStripAreFoundUnderAFinger() {
        // The same numbers as LayoutTests.swift.
        val upright = TrackpadLayout(440f, 860f, 1920, 1080, 1f, true, false)
        assertTrue(upright.keys > 44f)
        for ((x, y, place) in listOf(
            Triple(20f, 859f, PadPlace.LEFT_KEY), Triple(190f, 859f, PadPlace.LEFT_KEY),
            Triple(195f, 859f, PadPlace.LEFT_KEY), Triple(196f, 859f, PadPlace.RIGHT_KEY),
            Triple(210f, 859f, PadPlace.RIGHT_KEY), Triple(370f, 859f, PadPlace.RIGHT_KEY),
            Triple(379f, 859f, PadPlace.RIGHT_KEY),
            Triple(380f, 859f, PadPlace.STRIP), Triple(380f, 640f, PadPlace.STRIP),
            Triple(390f, 859f, PadPlace.STRIP), Triple(390f, 640f, PadPlace.STRIP),
            Triple(20f, 780f, null), Triple(20f, 100f, null), Triple(430f, 100f, null)
        )) assertEquals("$x $y", place, upright.place(x, y, 440f, 860f))
        val wide = TrackpadLayout(832f, 420f, 1920, 1080, 1f, true, true)
        for ((x, y) in listOf(800f to 40f, 800f to 200f, 800f to 400f)) {
            assertEquals("$x $y", PadPlace.STRIP, wide.place(x, y, 832f, 420f))
        }
        assertNull("775 200", wide.place(775f, 200f, 832f, 420f))
        for ((x, y) in listOf(776f to 8f, 776f to 200f, 776f to 412f, 831f to 412f)) {
            assertEquals("divider $x $y", PadPlace.STRIP, wide.place(x, y, 832f, 420f))
        }
        for ((x, y) in listOf(740f to 419f, 100f to 419f)) assertNull(wide.place(x, y, 832f, 420f))
        assertEquals(0f, TrackpadLayout(440f, 860f, 1920, 1080, 1f, true, false, typing = true).keys, 0f)
        assertNull(TrackpadLayout(440f, 860f, 1920, 1080, 1f, false, false).place(20f, 859f, 440f, 860f))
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
            TypingViewport.carried(from, .5f, to, .5f, 400f, 300f, 1600f, 900f, pan, 0f, 1f).first
        fun seen(x: Float, pan: Float) = (x - .5f) * 1600f + pan + 200f
        // At the edge of the desktop the mouse still has its margin.
        fun across(x: Float) = 72f + x * 256f
        for (i in 0..20) assertEquals(across(i / 20f), seen(i / 20f, carry(.5f, i / 20f, 0f)), .01f)
        // Two fingers put the picture elsewhere. On the way back the mouse never turns around, stays in
        // view, and the picture rests whenever the mouse does.
        for (start in listOf(-190f, -60f, 40f, 185f)) for ((from, to) in listOf(.3f to .95f, .7f to .05f)) {
            var x = from
            val at = across(from) - 200f
            var pan = at - (from - .5f) * 1600f + start.coerceIn(-184f - at, 184f - at)
            assertEquals(pan, carry(x, x, pan), .01f)
            val step = (to - from) / 200
            repeat(200) {
                val next = carry(x, x + step, pan)
                assertTrue((seen(x + step, next) - seen(x, pan)) * (if (step > 0) 1 else -1) > -.01f)
                x += step
                pan = next
                assertTrue(seen(x, pan) in 0f..400f)
            }
            assertTrue(abs(seen(x, pan) - across(x)) < abs(start) / 2 + .1f)
        }
    }

    @Test
    fun onlyTheMouseGetsAMargin() {
        val mouse = TypingViewport.following(1f, 0f, 400f, 300f, 1600f, 900f, 0f, 0f, 1f)!!
        assertEquals(400f - 72f, 800f + mouse.first + 200f, .01f)
        assertEquals(60f, -450f + mouse.second + 150f, .01f)
        val caret = TypingViewport.following(1f, 0f, 400f, 300f, 1600f, 900f, 0f, 0f)!!
        assertEquals(-600f to 300f, caret)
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
            assertTrue(portrait.keys >= 44f && phone.keys == 0f)
            assertFalse(TrackpadLayout(830f, 420f, 1920, 1080, zoom, false, true).visible)
        }
    }

    /** Multi-device invariant check matching LayoutTests.swift. */
    @Test fun dockNeverCoversThePicture() {
        fun Rect.holds(other: Rect) = left <= other.left + 0.01f && top <= other.top + 0.01f &&
            right >= other.right - 0.01f && bottom >= other.bottom - 0.01f
        // Portrait
        for ((w, h) in listOf(320f to 548f, 360f to 740f, 411f to 860f, 800f to 1180f)) {
            val screen = Rect(0f, 0f, w, h)
            for (mouseKey in listOf(false, true)) {
                val dock = DockLayout(w, h, false, 0f, 24f, mouseKey)
                val bar = dock.bar!!
                assertNull(dock.fold)
                assertNull(dock.leftKey)
                assertNull(dock.rightScroll)
                assertTrue(screen.holds(bar) && ((bar.width - 8f) / 5f) >= 44f && bar.height >= 44f)
                assertEquals(w / 2f, bar.center.x, 0.01f)
                assertFalse(bar.overlaps(dock.panel) || bar.overlaps(dock.canvas))
                assertTrue(screen.holds(dock.panel) && screen.holds(dock.canvas))
            }
        }
        // Landscape multi-device matrix
        val devices = listOf(
            Triple(852f, 393f, 59f),
            Triple(874f, 402f, 62f),
            Triple(956f, 440f, 62f),
            Triple(844f, 390f, 47f),
            Triple(667f, 375f, 0f),
            Triple(891f, 411f, 28f),
            Triple(780f, 360f, 36f),
            Triple(640f, 336f, 48f),
            Triple(840f, 700f, 0f),
            Triple(744f, 660f, 0f),
            Triple(1133f, 744f, 0f),
            Triple(1194f, 834f, 0f),
            Triple(1366f, 1024f, 0f),
            Triple(1280f, 760f, 0f),
            Triple(560f, 380f, 0f)
        )
        val orbGrid = listOf(
            null to null,
            0f to 0f, 0f to 0.5f, 0f to 1f,
            0.5f to 0f, 0.5f to 0.5f, 0.5f to 1f,
            1f to 0f, 1f to 0.5f, 1f to 1f
        )
        for ((w, h, depth) in devices) {
            val screen = Rect(0f, 0f, w, h)
            val sides = if (depth > 0f) listOf(depth to 0f, 0f to depth) else listOf(0f to 0f)
            for ((hl, hr) in sides) for (mouseKey in listOf(false, true)) {
                for (rightScrollBezel in listOf(false, true)) {
                    val base = DockLayout(
                        w, h, true, hl, 21f, mouseKey,
                        housingRight = hr, rightScrollBezel = rightScrollBezel
                    )
                    if (rightScrollBezel) {
                        if (mouseKey) {
                            assertEquals("$w x $h", base.leftBezel, base.rightBezel, 0.01f)
                        } else {
                            val expectedLeft = if (hr > 0f && hl == 0f) base.rightBezel else hl
                            assertEquals("$w x $h directTouch leftBezel", expectedLeft, base.leftBezel, 0.01f)
                            assertTrue("$w x $h directTouch rightBezel", base.rightBezel >= minOf(maxOf(maxOf(hl, hr), 54f), w * 0.14f) - 0.01f)
                        }
                        assertTrue(base.rightScroll != null && base.rightScroll!!.left >= base.canvas.right - 0.01f)
                    } else {
                        assertNull(base.rightScroll)
                    }
                    if (mouseKey) {
                        val lkey = base.leftKey!!
                        val rkey = base.rightKey!!
                        assertTrue("$w x $h leftKey not upper-left: $lkey", lkey.top == 0f && lkey.bottom <= h * 0.5f + 0.5f)
                        assertTrue("$w x $h leftKey overlaps canvas", lkey.right <= base.canvas.left + 0.01f)
                        assertTrue("$w x $h rightKey not lower-left: $rkey", rkey.top >= h * 0.5f - 0.5f && abs(rkey.bottom - h) < 0.01f)
                        assertTrue("$w x $h rightKey overlaps canvas", rkey.right <= base.canvas.left + 0.01f)
                        assertFalse("$w x $h leftKey overlaps rightKey", lkey.overlaps(rkey))
                    } else {
                        assertNull(base.leftKey)
                        assertNull(base.rightKey)
                    }
                    for ((fx, fy) in orbGrid) for (folded in listOf(false, true)) {
                        val d = DockLayout(
                            w, h, true, hl, 21f, mouseKey, folded = folded,
                            housingRight = hr, rightScrollBezel = rightScrollBezel,
                            orbXFraction = fx, orbYFraction = fy,
                            showAllDisplays = true
                        )
                        assertEquals("$w x $h canvas invariant", base.canvas, d.canvas)
                        assertTrue(screen.holds(d.canvas) && screen.holds(d.panel))
                        val nonCutout = listOfNotNull(d.bar, d.fold, d.leftKey, d.rightKey, d.rightScroll)
                        val quickButtons = listOfNotNull(d.allDisplays, d.rotateKey, d.keyboardKey)
                        for (p in nonCutout + quickButtons + listOfNotNull(d.cutoutRect)) {
                            assertTrue("$w x $h out of bounds: $p", screen.holds(p))
                        }
                        nonCutout.forEach { a ->
                            assertFalse("$w x $h overlaps panel: $a vs ${d.panel}", a.overlaps(d.panel))
                        }
                        val allBtn = d.allDisplays!!
                        val rot = d.rotateKey!!
                        val kb = d.keyboardKey!!
                        assertEquals(44f, rot.width, 0.01f)
                        assertEquals(44f, rot.height, 0.01f)
                        assertEquals(44f, kb.width, 0.01f)
                        assertEquals(44f, kb.height, 0.01f)
                        assertFalse("$w x $h rotateKey overlaps keyboardKey", rot.overlaps(kb))
                        assertFalse("$w x $h rotateKey overlaps allDisplays", rot.overlaps(allBtn))
                        assertFalse("$w x $h keyboardKey overlaps allDisplays", kb.overlaps(allBtn))
                        assertFalse("$w x $h rotateKey overlaps fold", rot.overlaps(d.fold!!))
                        assertFalse("$w x $h keyboardKey overlaps fold", kb.overlaps(d.fold!!))
                        assertFalse("$w x $h allDisplays overlaps fold", allBtn.overlaps(d.fold!!))
                        d.bar?.let { bar ->
                            assertFalse("$w x $h rotateKey overlaps bar", rot.overlaps(bar))
                            assertFalse("$w x $h keyboardKey overlaps bar", kb.overlaps(bar))
                            assertFalse("$w x $h allDisplays overlaps bar", allBtn.overlaps(bar))
                        }
                        if (d.rightScroll != null) {
                            if (d.leftKey != null) assertFalse("$w x $h bezels overlap", d.leftKey.overlaps(d.rightScroll))
                            if (d.rightKey != null) assertFalse("$w x $h bezels overlap", d.rightKey.overlaps(d.rightScroll))
                        }
                        d.cutoutRect?.let { cutout ->
                            listOfNotNull(d.bar, d.fold, d.panel, d.allDisplays, d.rotateKey, d.keyboardKey).forEach { a ->
                                assertFalse("$w x $h overlaps cutout: $a vs $cutout", a.overlaps(cutout))
                            }
                        }
                        val expectedTabH = DockLayout.landscapeTabHeight(h)
                        if (folded) {
                            assertNull(d.bar)
                            assertTrue(d.fold != null && d.fold!!.width == 44f && d.fold!!.height == expectedTabH)
                        } else {
                            val bar = d.bar!!
                            val fold = d.fold!!
                            val foldedMatch = DockLayout(
                                w, h, true, hl, 21f, mouseKey, folded = true,
                                housingRight = hr, rightScrollBezel = rightScrollBezel,
                                orbXFraction = fx, orbYFraction = fy,
                                showAllDisplays = true
                            )
                            assertEquals("$w x $h fold moved on expand", foldedMatch.fold, fold)
                            assertFalse("$w x $h bar overlaps fold", bar.overlaps(fold))
                            assertTrue("$w x $h bar=$bar", bar.height > bar.width && bar.width >= 44f && bar.height <= 165f && bar.height / 3f >= 38f)
                        }
                        assertEquals(44f, allBtn.width, 0.01f)
                        assertEquals(expectedTabH, allBtn.height, 0.01f)
                    }
                }
            }
        }
        // Default right-edge column guarantees matching LayoutTests.swift (all 3 touch modes + canvas clearance)
        val rightColumnDevices = listOf(
            listOf(956f, 440f, 62f, 0f),
            listOf(956f, 440f, 0f, 62f),
            listOf(852f, 393f, 59f, 0f),
            listOf(852f, 393f, 0f, 59f),
            listOf(667f, 375f, 0f, 0f),
            listOf(1194f, 834f, 0f, 0f)
        )
        val allTouchModes = listOf(true to true, true to false, false to false)
        for (spec in rightColumnDevices) {
            val (w, h, hl, hr) = spec
            val expectedTabH = DockLayout.landscapeTabHeight(h)
            for ((mouseKey, rightScrollBezel) in allTouchModes) {
                for (folded in listOf(true, false)) {
                    val d = DockLayout(
                        w, h, true, hl, 21f, mouseKey = mouseKey, folded = folded,
                        housingRight = hr, rightScrollBezel = rightScrollBezel,
                        showAllDisplays = true, avoidTopTrailing = false
                    )
                    val allBtn = d.allDisplays!!
                    val rot = d.rotateKey!!
                    val kb = d.keyboardKey!!
                    val fold = d.fold!!
                    assertEquals(expectedTabH, allBtn.height, 0.01f)
                    assertEquals(expectedTabH, fold.height, 0.01f)
                    assertTrue(
                        "$w x $h hl=$hl hr=$hr allDisplays not top-right: $allBtn",
                        allBtn.top <= DockLayout.TOP_PAD + 0.5f
                    )
                    val rightControls = listOfNotNull(allBtn, rot, kb, fold, d.bar)
                    if (hr == 0f) {
                        val minRightX = rightControls.minOf { it.left }
                        assertTrue(
                            "$w x $h hl=$hl hr=$hr mk=$mouseKey scroll=$rightScrollBezel folded=$folded canvas overlaps right controls: ${d.canvas.right} > $minRightX",
                            d.canvas.right <= minRightX + 0.01f
                        )
                        for (r in rightControls) {
                            assertTrue("$w x $h hl=$hl hr=$hr control not on right: $r", r.center.x > w * 0.5f)
                            if (d.leftKey != null && d.rightKey != null) {
                                assertFalse("$w x $h leftKey obstructed by $r", r.overlaps(d.leftKey))
                                assertFalse("$w x $h rightKey obstructed by $r", r.overlaps(d.rightKey))
                            }
                        }
                        assertEquals(allBtn.center.x, rot.center.x, 0.01f)
                        assertEquals(allBtn.center.x, kb.center.x, 0.01f)
                        assertEquals(allBtn.center.x, fold.center.x, 0.01f)
                        assertEquals(10f, rot.top - allBtn.bottom, 0.5f)
                    } else {
                        for (r in listOfNotNull(fold, kb, d.bar)) {
                            assertFalse("$w x $h hr=$hr mk=$mouseKey folded=$folded orb stack overlaps canvas: $r vs ${d.canvas}", r.overlaps(d.canvas))
                        }
                        for (r in listOf(allBtn, rot)) {
                            assertFalse("$w x $h hr=$hr mk=$mouseKey folded=$folded right bezel button overlaps canvas: $r vs ${d.canvas}", r.overlaps(d.canvas))
                        }
                    }
                    val controlTopY = if (d.bar != null && abs(d.bar.center.x - fold.center.x) <= 8f) {
                        assertEquals(fold.center.x, d.bar.center.x, 0.01f)
                        assertTrue("$w x $h bar should expand above fold", d.bar.bottom <= fold.top + 0.1f)
                        minOf(fold.top, d.bar.top)
                    } else {
                        fold.top
                    }
                    if (hr == 0f) {
                        assertTrue(
                            "$w x $h folded=$folded keyboard not directly above control: kb=$kb top=$controlTopY",
                            kb.bottom <= controlTopY + 0.1f && controlTopY - kb.bottom <= 14.1f
                        )
                    }
                }
            }
        }

        // Tall-tab drag & anti-collision checks matching LayoutTests.swift
        val pmTabH = DockLayout.landscapeTabHeight(440f)
        val pmDock = DockLayout(
            956f, 440f, true, 62f, 21f, mouseKey = true, folded = true,
            housingRight = 0f, rightScrollBezel = true, showAllDisplays = true
        )
        val pmAll = pmDock.allDisplays!!
        val pmRot = pmDock.rotateKey!!
        val fixedAvoid = listOf(pmAll, pmRot)
        val snappedClear = DockLayout.snapOrbOrigin(
            projectedX = pmAll.left, projectedY = 40f,
            width = 956f, height = 440f, bottom = 21f,
            leftBezel = 62f, rightBezel = 62f,
            cutoutRect = pmDock.cutoutRect, orbHeight = pmTabH, avoidRects = fixedAvoid
        )
        val snappedRect = Rect(snappedClear.x, snappedClear.y, snappedClear.x + 44f, snappedClear.y + pmTabH)
        assertTrue("tall tab should bounce below rotateKey: $snappedRect", snappedRect.top >= pmRot.bottom + 6f)
        for (r in fixedAvoid) assertFalse("tall tab collided with fixed control", snappedRect.overlaps(r))

        val pmIslandSnap = DockLayout.snapOrbOrigin(
            projectedX = 9f, projectedY = 190f,
            width = 956f, height = 440f, bottom = 21f,
            leftBezel = 62f, rightBezel = 62f,
            cutoutRect = pmDock.cutoutRect, orbHeight = pmTabH, avoidRects = fixedAvoid
        )
        val pmIslandRect = Rect(pmIslandSnap.x, pmIslandSnap.y, pmIslandSnap.x + 44f, pmIslandSnap.y + pmTabH)
        assertFalse("tall tab overlapped cutout", pmIslandRect.overlaps(pmDock.cutoutRect!!))

        val pmBottomSnap = DockLayout.snapOrbOrigin(
            projectedX = 480f, projectedY = 430f,
            width = 956f, height = 440f, bottom = 21f,
            leftBezel = 62f, rightBezel = 62f,
            cutoutRect = pmDock.cutoutRect, orbHeight = pmTabH, avoidRects = fixedAvoid
        )
        assertEquals(DockLayout.orbBounds(956f, 440f, 21f, pmTabH).maxY, pmBottomSnap.y, 0.01f)

        // Explicit placement guarantees matching LayoutTests.swift
        val rightTop = DockLayout(
            852f, 393f, true, 59f, 21f, mouseKey = true, folded = false,
            housingRight = 0f, rightScrollBezel = true, orbXFraction = 1f, orbYFraction = 0f
        )
        assertTrue("right top jumped inward", abs(rightTop.bar!!.center.x - rightTop.fold!!.center.x) <= 4f)
        assertTrue("right top should expand straight below", rightTop.bar!!.top >= rightTop.fold!!.bottom)

        val leftPocketFolded = DockLayout(
            852f, 393f, true, 59f, 21f, mouseKey = true, folded = true,
            housingRight = 0f, rightScrollBezel = true, orbXFraction = 0f, orbYFraction = 0f
        )
        val leftPocketOpen = DockLayout(
            852f, 393f, true, 59f, 21f, mouseKey = true, folded = false,
            housingRight = 0f, rightScrollBezel = true, orbXFraction = 0f, orbYFraction = 0f
        )
        assertEquals(leftPocketFolded.fold, leftPocketOpen.fold)
        assertFalse(leftPocketOpen.bar!!.overlaps(leftPocketOpen.cutoutRect!!))

        // Magnetic edge snapping checks matching LayoutTests.swift (shared 48dp bar centerline).
        val snapLeftDock = maxOf(DockLayout.EDGE_PAD + DockLayout.LANDSCAPE_BAR_WIDTH * 0.5f, 59f * 0.5f) - DockLayout.ORB_SIZE * 0.5f
        val snapRightDock = minOf(852f - DockLayout.EDGE_PAD - DockLayout.LANDSCAPE_BAR_WIDTH * 0.5f, 852f - 59f * 0.5f) - DockLayout.ORB_SIZE * 0.5f
        val sLeft = DockLayout.snapOrbOrigin(220f, 180f, 852f, 393f, 21f, 59f, 59f, leftPocketOpen.cutoutRect)
        assertEquals(snapLeftDock, sLeft.x, 0.01f)
        assertFalse(Rect(sLeft.x, sLeft.y, sLeft.x + 44f, sLeft.y + 44f).overlaps(leftPocketOpen.cutoutRect!!))
        val sRight = DockLayout.snapOrbOrigin(640f, 180f, 852f, 393f, 21f, 59f, 59f, leftPocketOpen.cutoutRect)
        assertEquals(snapRightDock, sRight.x, 0.01f)
        val sIsland = DockLayout.snapOrbOrigin(15f, 170f, 852f, 393f, 21f, 59f, 59f, leftPocketOpen.cutoutRect)
        assertEquals(snapLeftDock, sIsland.x, 0.01f)
        assertFalse(Rect(sIsland.x, sIsland.y, sIsland.x + 44f, sIsland.y + 44f).overlaps(leftPocketOpen.cutoutRect!!))
        val sTop = DockLayout.snapOrbOrigin(420f, 14f, 852f, 393f, 21f, 59f, 59f, leftPocketOpen.cutoutRect)
        assertEquals(DockLayout.TOP_PAD, sTop.y, 0.01f)
        val sBottom = DockLayout.snapOrbOrigin(420f, 360f, 852f, 393f, 21f, 59f, 59f, leftPocketOpen.cutoutRect)
        assertEquals(DockLayout.orbBounds(852f, 393f, 21f).maxY, sBottom.y, 0.01f)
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

    @Test fun tutorialCardNeverCoversTargetsOrArrows() {
        fun Rect.holds(other: Rect) = left <= other.left + 0.01f && top <= other.top + 0.01f &&
            right >= other.right - 0.01f && bottom >= other.bottom - 0.01f

        val portraitSizes = listOf(
            Triple(360f to 740f, 24f, 24f),
            Triple(393f to 852f, 48f, 24f),
            Triple(411f to 915f, 36f, 24f),
            Triple(800f to 1180f, 24f, 20f)
        )
        for ((dims, top, bottom) in portraitSizes) {
            val (w, h) = dims
            val screen = Rect(0f, 0f, w, h)
            for (showAll in listOf(false, true)) {
                val d = DockLayout(w, h, false, 0f, bottom, mouseKey = true, folded = false, top = top, showAllDisplays = showAll)
                for (idx in 0..4) {
                    val slot = d.barItemRect(idx, false)!!
                    assertTrue("portrait slot $idx outside bar", d.bar!!.holds(slot))
                }
                val stripH = minOf(58f, maxOf(42f, d.canvas.height * 0.13f))
                val stripY = maxOf(d.canvas.top + 12f, d.canvas.bottom - stripH - 4f)
                val halfW = maxOf(48f, (d.canvas.width - 24f - 8f) * 0.5f)
                val scrollH = minOf(220f, maxOf(120f, d.canvas.height * 0.36f))
                val sx = maxOf(12f, d.canvas.right - 42f)
                val sy = maxOf(d.canvas.top + 20f, d.canvas.bottom - scrollH - 12f)
                val scrollRect = Rect(sx, sy, sx + 34f, sy + scrollH)
                val allRect = d.allDisplays ?: Rect(maxOf(10f, w - 54f), maxOf(top, 8f) + 6f, maxOf(10f, w - 10f), maxOf(top, 8f) + 50f)
                val stepTargets = listOf(
                    listOf(d.barItemRect(3, false)!!.let { Rect(it.left - 3f, it.top - 3f, it.right + 3f, it.bottom + 3f) } to 0f),
                    listOf(
                        Rect(12f, stripY, 12f + halfW, stripY + stripH) to -20f,
                        Rect(12f + halfW + 8f, stripY, 12f + halfW * 2f + 8f, stripY + stripH) to 20f
                    ),
                    listOf(scrollRect to 0f),
                    listOf(
                        d.bar!!.let { Rect(it.left - 4f, it.top - 4f, it.right + 4f, it.bottom + 4f) } to 0f,
                        allRect.let { Rect(it.left - 5f, it.top - 5f, it.right + 5f, it.bottom + 5f) } to 12f
                    ),
                    listOf(d.barItemRect(0, false)!!.let { Rect(it.left - 3f, it.top - 3f, it.right + 3f, it.bottom + 3f) } to 0f),
                    listOf(d.barItemRect(2, false)!!.let { Rect(it.left - 3f, it.top - 3f, it.right + 3f, it.bottom + 3f) } to 0f)
                )
                stepTargets.forEachIndexed { stepIdx, targets ->
                    val prefH = minOf(if (stepIdx == 0 || stepIdx == 4 || stepIdx == 5) 316f else 264f, maxOf(206f, h * 0.39f))
                    val card = TutorialCardLayout.place(w, h, top, bottom, 0f, 0f, false, targets.map { it.first }, minOf(410f, w - 30f), prefH)
                    assertTrue("portrait $dims step $stepIdx out of bounds: $card", screen.holds(card))
                    targets.forEach { (t, offset) ->
                        assertFalse("portrait $dims step $stepIdx overlap: $card vs $t", card.overlaps(t))
                        val arrow = TutorialCardLayout.arrowAnchor(card, t, offset)
                        assertFalse("portrait $dims step $stepIdx arrow.from inside card", card.contains(arrow.from))
                        assertFalse("portrait $dims step $stepIdx arrow.midpoint inside card", card.contains(arrow.midpoint))
                    }
                }
            }
        }

        val landscapeSizes = listOf(
            Triple(852f, 393f, 59f),
            Triple(874f, 402f, 62f),
            Triple(891f, 411f, 28f),
            Triple(640f, 336f, 48f),
            Triple(840f, 700f, 0f),
            Triple(1194f, 834f, 0f),
            Triple(1280f, 760f, 0f),
            Triple(560f, 380f, 0f)
        )
        for ((w, h, depth) in landscapeSizes) {
            val screen = Rect(0f, 0f, w, h)
            val sides = if (depth > 0f) listOf(depth to 0f, 0f to depth) else listOf(0f to 0f)
            for ((hl, hr) in sides) for (folded in listOf(false, true)) {
                val d = DockLayout(w, h, true, hl, 21f, mouseKey = true, folded = folded, housingRight = hr, rightScrollBezel = true, showAllDisplays = true)
                if (!folded) {
                    for (idx in 0..2) {
                        val slot = d.barItemRect(idx, true)!!
                        assertTrue("landscape slot $idx outside bar", d.bar!!.holds(slot))
                    }
                    assertNull("landscape slot 3 must be null", d.barItemRect(3, true))
                    assertTrue("landscape bar compact height", d.bar!!.height <= 165f)
                }
                val rot = d.rotateKey!!
                val kb = d.keyboardKey!!
                assertTrue("rotateKey in screen", screen.holds(rot))
                assertTrue("keyboardKey in screen", screen.holds(kb))
                assertFalse("rotateKey overlaps keyboardKey", rot.overlaps(kb))
                assertFalse("rotateKey overlaps fold", rot.overlaps(d.fold!!))
                assertFalse("keyboardKey overlaps fold", kb.overlaps(d.fold!!))
                d.allDisplays?.let { all ->
                    assertFalse("rotateKey overlaps allDisplays", rot.overlaps(all))
                    assertFalse("keyboardKey overlaps allDisplays", kb.overlaps(all))
                }
                val allRect = d.allDisplays ?: Rect(maxOf(10f, w - maxOf(hr, 8f) - 46f), 8f, maxOf(10f, w - maxOf(hr, 8f) - 2f), 52f)
                val foldPad = d.fold!!.let { Rect(it.left - 5f, it.top - 5f, it.right + 5f, it.bottom + 5f) }
                val a0 = d.barItemRect(2, true)?.let { Rect(it.left - 3f, it.top - 3f, it.right + 3f, it.bottom + 3f) } ?: foldPad
                val a4 = d.barItemRect(0, true)?.let { Rect(it.left - 3f, it.top - 3f, it.right + 3f, it.bottom + 3f) } ?: foldPad
                val a5 = d.barItemRect(1, true)?.let { Rect(it.left - 3f, it.top - 3f, it.right + 3f, it.bottom + 3f) } ?: foldPad
                val stepTargets = listOf(
                    listOf(a0 to 0f),
                    listOf(d.leftKey!! to -18f, d.rightKey!! to 18f),
                    listOf(d.rightScroll!! to 0f),
                    listOf(foldPad to -12f, allRect.let { Rect(it.left - 5f, it.top - 5f, it.right + 5f, it.bottom + 5f) } to 12f),
                    listOf(a4 to 0f),
                    listOf(a5 to 0f)
                )
                stepTargets.forEachIndexed { stepIdx, targets ->
                    val prefW = minOf(392f, maxOf(252f, w * 0.45f))
                    val prefH = minOf(if (stepIdx == 0 || stepIdx == 4 || stepIdx == 5) 278f else 238f, maxOf(195f, h * 0.72f))
                    val card = TutorialCardLayout.place(w, h, 0f, 21f, hl, hr, true, targets.map { it.first }, prefW, prefH)
                    assertTrue("landscape $w x $h step $stepIdx out of bounds: $card", screen.holds(card))
                    targets.forEach { (t, offset) ->
                        assertFalse("landscape $w x $h step $stepIdx overlap: $card vs $t", card.overlaps(t))
                        val arrow = TutorialCardLayout.arrowAnchor(card, t, offset)
                        assertFalse("landscape $w x $h step $stepIdx arrow.from inside card", card.contains(arrow.from))
                        assertFalse("landscape $w x $h step $stepIdx arrow.midpoint inside card", card.contains(arrow.midpoint))
                    }
                }
            }
        }
        for ((dims, top, bottom) in portraitSizes) {
            val (w, h) = dims
            val screen = Rect(0f, 0f, w, h)
            val d = DockLayout(w, h, false, 0f, bottom, mouseKey = true, folded = false, top = top, showAllDisplays = true)
            for ((isDisplay, isInput) in listOf(false to true, true to false, false to false)) {
                val pRect = TutorialCardLayout.estimatedOpenPanelRect(d, false, h, isDisplay, isInput)
                val prefH = minOf(210f, maxOf(150f, h * 0.30f))
                val card = TutorialCardLayout.place(w, h, top, bottom, 0f, 0f, false, listOf(pRect), minOf(296f, w - 60f), prefH)
                assertTrue("portrait $dims openPanel out of bounds: $card", screen.holds(card))
                assertFalse("portrait $dims openPanel overlap: $card vs $pRect", card.overlaps(pRect))
                val arrow = TutorialCardLayout.arrowAnchor(card, pRect)
                assertFalse("portrait $dims openPanel arrow.from inside card", card.contains(arrow.from))
                assertFalse("portrait $dims openPanel arrow.midpoint inside card", card.contains(arrow.midpoint))
            }
        }
        for ((w, h, depth) in landscapeSizes) {
            val screen = Rect(0f, 0f, w, h)
            val sides = if (depth > 0f) listOf(depth to 0f, 0f to depth) else listOf(0f to 0f)
            for ((hl, hr) in sides) {
                val d = DockLayout(w, h, true, hl, 21f, mouseKey = true, folded = false, housingRight = hr, rightScrollBezel = true, showAllDisplays = true)
                for ((isDisplay, isInput) in listOf(false to true, true to false, false to false)) {
                    val pRect = TutorialCardLayout.estimatedOpenPanelRect(d, true, h, isDisplay, isInput)
                    val prefW = minOf(278f, maxOf(226f, w * 0.30f))
                    val prefH = minOf(236f, maxOf(160f, h * 0.68f))
                    val card = TutorialCardLayout.place(w, h, 0f, 21f, hl, hr, true, listOf(pRect), prefW, prefH)
                    assertTrue("landscape $w x $h openPanel out of bounds: $card", screen.holds(card))
                    val safeMinX = maxOf(12f, hl + 8f)
                    val safeMaxX = maxOf(safeMinX + 120f, w - maxOf(12f, hr + 8f))
                    val safeMinY = 56f
                    val safeMaxY = maxOf(safeMinY + 100f, h - 29f)
                    val hasCorridor = maxOf(pRect.left - safeMinX, safeMaxX - pRect.right) >= 136f ||
                        maxOf(pRect.top - safeMinY, safeMaxY - pRect.bottom) >= 84f
                    if (hasCorridor) {
                        assertFalse("landscape $w x $h openPanel overlap: $card vs $pRect", card.overlaps(pRect))
                        val arrow = TutorialCardLayout.arrowAnchor(card, pRect)
                        assertFalse("landscape $w x $h openPanel arrow.from inside card", card.contains(arrow.from))
                        assertFalse("landscape $w x $h openPanel arrow.midpoint inside card", card.contains(arrow.midpoint))
                    }
                }
            }
        }
        for ((dims, top, bottom) in portraitSizes) {
            val (w, h) = dims
            val d = DockLayout(w, h, false, 0f, bottom, mouseKey = true, folded = false, top = top, showAllDisplays = true)
            val emptyCard = TutorialCardLayout.place(w, h, top, bottom, 0f, 0f, false, emptyList(), minOf(316f, w - 48f), 150f, preferTop = true)
            assertEquals("portrait preferTop empty should dock at top", maxOf(top + 10f, 12f), emptyCard.top, 0.01f)
            assertTrue("portrait preferTop should leave center clear: $emptyCard", emptyCard.bottom <= h * 0.5f)
            val barCard = TutorialCardLayout.place(w, h, top, bottom, 0f, 0f, false, listOf(d.bar!!), minOf(316f, w - 48f), 150f, preferTop = true)
            assertFalse("portrait preferTop bar overlap", barCard.overlaps(d.bar!!))
            assertTrue("portrait preferTop bar card blocked center: $barCard", barCard.bottom <= h * 0.5f)
        }
        for ((w, h, depth) in landscapeSizes) {
            val d = DockLayout(w, h, true, depth, 21f, mouseKey = true, folded = false, housingRight = 0f, rightScrollBezel = true, showAllDisplays = true)
            val emptyCard = TutorialCardLayout.place(w, h, 0f, 21f, depth, 0f, true, emptyList(), minOf(284f, maxOf(226f, w * 0.31f)), 150f, preferTop = true)
            assertEquals("landscape preferTop empty should dock at top", 12f, emptyCard.top, 0.01f)
            val lkCard = TutorialCardLayout.place(w, h, 0f, 21f, depth, 0f, true, listOf(d.leftKey!!), minOf(284f, maxOf(226f, w * 0.31f)), 150f, preferTop = true)
            assertFalse("landscape preferTop leftKey overlap", lkCard.overlaps(d.leftKey!!))
            assertTrue("landscape preferTop leftKey card drifted down: $lkCard", lkCard.top <= 120f)
        }
    }

    @Test fun allDeviceMatrixFoldablesCutoutsAndMultiWindow() {
        fun Rect.holds(other: Rect) = left <= other.left + 0.01f && top <= other.top + 0.01f &&
            right >= other.right - 0.01f && bottom >= other.bottom - 0.01f

        val portraitMatrix = listOf(
            // (w, h, top, bottom)
            listOf(320f, 840f, 24f, 48f),   // narrow cover + 3-button nav
            listOf(344f, 882f, 28f, 24f),   // Z Fold6 cover
            listOf(360f, 640f, 24f, 48f),   // compact phone + 3-button nav
            listOf(360f, 350f, 0f, 0f),     // split-screen short
            listOf(412f, 380f, 0f, 0f),     // foldable half-open
            listOf(500f, 400f, 0f, 0f),     // freeform window
            listOf(674f, 841f, 24f, 24f),   // unfolded foldable portrait
            listOf(600f, 960f, 24f, 24f),   // small tablet portrait
            listOf(800f, 1280f, 24f, 24f),  // 10" tablet portrait
            listOf(1000f, 1600f, 24f, 24f)  // large tablet portrait
        )
        for (spec in portraitMatrix) {
            val (w, h, top, bot) = spec
            val screen = Rect(0f, 0f, w, h)
            val d = DockLayout(w, h, false, 0f, bot, mouseKey = true, folded = false, top = top, showAllDisplays = true)
            val bar = d.bar!!
            assertTrue("portrait $w x $h bar out of bounds: $bar", screen.holds(bar))
            assertTrue("portrait $w x $h panel out of bounds: ${d.panel}", screen.holds(d.panel))
            assertFalse("portrait $w x $h bar overlaps panel", bar.overlaps(d.panel))
            assertFalse("portrait $w x $h bar overlaps canvas", bar.overlaps(d.canvas))
            d.allDisplays?.let { allBtn ->
                assertTrue("portrait $w x $h allDisplays out of bounds: $allBtn", screen.holds(allBtn))
                assertFalse("portrait $w x $h allDisplays overlaps bar", allBtn.overlaps(bar))
            }
            val card = TutorialCardLayout.place(
                w, h, top, bot, 0f, 0f, false, listOf(bar), minOf(334f, w - 36f), minOf(220f, h * 0.42f)
            )
            assertTrue("portrait $w x $h tutorial out of bounds: $card", screen.holds(card))
            assertFalse("portrait $w x $h tutorial overlaps bar: $card vs $bar", card.overlaps(bar))
        }

        // Landscape matrix including cover, 3-button nav, multi-window, foldables, tablets, left/right/corner punch-holes
        data class LSpec(val w: Float, val h: Float, val hl: Float, val hr: Float, val ct: Float?, val cb: Float?)
        val landscapeMatrix = listOf(
            LSpec(792f, 320f, 28f, 0f, 140f, 180f),
            LSpec(792f, 320f, 0f, 28f, 140f, 180f),
            LSpec(882f, 344f, 32f, 0f, 148f, 196f),
            LSpec(882f, 344f, 0f, 32f, 148f, 196f),
            LSpec(592f, 360f, 32f, 0f, 156f, 204f),
            LSpec(592f, 360f, 0f, 32f, 156f, 204f),
            // Corner punch-hole (top-left / top-right)
            LSpec(852f, 393f, 38f, 0f, 8f, 44f),
            LSpec(852f, 393f, 0f, 38f, 8f, 44f),
            // Unfolded foldable & tablets
            LSpec(841f, 701f, 0f, 0f, null, null),
            LSpec(960f, 600f, 0f, 0f, null, null),
            LSpec(1280f, 800f, 0f, 0f, null, null),
            LSpec(1600f, 1000f, 0f, 0f, null, null),
            // Compact freeform/split landscape
            LSpec(500f, 400f, 0f, 0f, null, null)
        )
        for (s in landscapeMatrix) {
            val screen = Rect(0f, 0f, s.w, s.h)
            for (folded in listOf(false, true)) {
                val d = DockLayout(
                    s.w, s.h, true, s.hl, 21f, mouseKey = true, folded = folded,
                    housingRight = s.hr, cutoutTop = s.ct, cutoutBottom = s.cb,
                    rightScrollBezel = true, showAllDisplays = true
                )
                val allBtn = d.allDisplays!!
                val rot = d.rotateKey!!
                val kb = d.keyboardKey!!
                val fold = d.fold!!
                val controls = listOfNotNull(allBtn, rot, kb, fold, d.bar)
                for (r in controls) {
                    assertTrue("landscape $s folded=$folded out of bounds: $r", screen.holds(r))
                }
                for (i in controls.indices) for (j in i + 1 until controls.size) {
                    assertFalse(
                        "landscape $s folded=$folded overlap: ${controls[i]} vs ${controls[j]}",
                        controls[i].overlaps(controls[j])
                    )
                }
                d.cutoutRect?.let { c ->
                    for (r in controls + listOf(d.panel)) {
                        assertFalse("landscape $s folded=$folded cutout overlap: $r vs $c", r.overlaps(c))
                    }
                }
                // Default right-cutout orb stack should sit on leftBezel instead of covering canvas
                if (s.hr > 0f && s.hl == 0f && d.leftBezel >= DockLayout.LANDSCAPE_BAR_WIDTH) {
                    for (r in listOfNotNull(d.bar, d.fold, d.keyboardKey)) {
                        assertFalse(
                            "landscape $s folded=$folded default control overlaps canvas: $r vs ${d.canvas}",
                            r.overlaps(d.canvas)
                        )
                    }
                }
            }
            // Top-center and bottom-center dragged orb should yield wide centered panel
            for (fy in listOf(0f, 1f)) {
                val d = DockLayout(
                    s.w, s.h, true, s.hl, 21f, mouseKey = true, folded = false,
                    housingRight = s.hr, cutoutTop = s.ct, cutoutBottom = s.cb,
                    rightScrollBezel = true, orbXFraction = 0.5f, orbYFraction = fy, showAllDisplays = true
                )
                val minExpectedPanelW = minOf(260f, s.w - 24f)
                assertTrue(
                    "landscape $s fy=$fy panel too narrow: ${d.panel}",
                    d.panel.width >= minExpectedPanelW - 0.5f
                )
                assertTrue("landscape $s fy=$fy panel out of bounds: ${d.panel}", screen.holds(d.panel))
                d.bar?.let { assertFalse("landscape $s fy=$fy panel overlaps bar", d.panel.overlaps(it)) }
            }
        }
    }
}
