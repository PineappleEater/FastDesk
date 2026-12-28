package com.fastdesk.mobile

import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class MobileVersionTest {
    @Test fun comparesNumericVersionsAndIgnoresLocalBuildSuffix() {
        assertFalse(isNewerMobileVersion("0.3.18-preview", "0.3.18"))
        assertFalse(isNewerMobileVersion("0.3.18", "0.3.9"))
        assertTrue(isNewerMobileVersion("0.3.9", "0.3.10"))
        assertTrue(isNewerMobileVersion("0.3.18", "0.4.0"))
        assertTrue(isNewerMobileVersion("0.3.18", "1.0.0"))
    }

    @Test fun rejectsUnexpectedReleaseTags() {
        for (value in listOf("dev", "0.3", "0.3.19-rc", "1.2.3.4", "0.3.9999999999999999")) {
            assertTrue(runCatching { isNewerMobileVersion("0.3.18", value) }.isFailure)
        }
    }

    @Test fun restrictsDownloadsToOfficialReleaseAssets() {
        val hash = "e".repeat(64)
        assertTrue(AndroidRelease("0.3.19", 100, hash).url ==
            "https://github.com/PineappleEater/FastDesk/releases/download/v0.3.19/FastDesk-Android-universal.apk")
        assertTrue(runCatching { AndroidRelease("../other", 100, hash) }.isFailure)
        assertTrue(runCatching { AndroidRelease("0.3.19", Long.MAX_VALUE, hash) }.isFailure)
        assertTrue(runCatching { AndroidRelease("0.3.19", 100, "invalid") }.isFailure)
    }

    @Test fun parsesManifestReleaseNotesByLanguage() {
        val hash = "a".repeat(64)
        val manifest = """
            {
              "version": "0.3.29",
              "notes": "Fallback notes",
              "notes_by_lang": { "zh": "中文更新说明", "en": "English release notes" },
              "assets": [
                { "name": "FastDesk-Android-universal.apk", "size": 24000000, "sha256": "$hash" }
              ]
            }
        """.trimIndent()
        val parsed = parseAndroidManifest(manifest)
        assertTrue(parsed.version == "0.3.29")
        assertTrue(parsed.bytes == 24000000L)
        assertTrue(parsed.localizedNotes(true) == "中文更新说明")
        assertTrue(parsed.localizedNotes(false) == "English release notes")
    }
}
