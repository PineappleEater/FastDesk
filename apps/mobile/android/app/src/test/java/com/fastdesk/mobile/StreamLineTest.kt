package com.fastdesk.mobile

import java.util.Locale
import kotlinx.serialization.json.Json
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Before
import org.junit.Test

class StreamLineTest {
    private val system = Locale.getDefault()

    @Before fun english() = Locale.setDefault(Locale.ENGLISH)
    @After fun restore() = Locale.setDefault(system)

    @Test fun tailscaleIsOnlyOfferedWhereItExists() {
        val home = listOf("192.168.1.4:51820", "100.128.0.1:51820", "[fe80::1]:51820")
        assertEquals(listOf(StreamLine.AUTO, StreamLine.DIRECT, StreamLine.RELAY), StreamLine.choices(home))
        for (address in listOf("100.64.0.9:51820", "100.127.255.1:1", "[fd7a:115c:a1e0::5]:51820"))
            assertEquals(address, StreamLine.entries, StreamLine.choices(home + address))
    }

    @Test fun theNoteSaysWhatTheRouteDoesNot() {
        val auto = LineStatus("auto", relay_ms = 90)
        assertNull(auto.note)
        assertEquals("trying a direct route…", auto.copy(direct = "trying").note)
        assertEquals("no direct route", auto.copy(direct = "none").note)
        assertEquals("direct route loses 41%", auto.copy(direct = "poor", direct_ms = 68, direct_lost_percent = 41).note)
        assertEquals("direct route is slower", auto.copy(direct = "poor", direct_ms = 180, direct_lost_percent = 0).note)
        assertNull(auto.copy(direct = "good").note)
        // What the user asked for comes before what the phone core tries by itself.
        assertEquals("Direct did not connect", auto.copy(failed = "direct", direct = "none").note)
        assertEquals("switching to Relay…", LineStatus("relay", switching = true, direct = "poor").note)
        assertNull(LineStatus("relay", direct = "poor", direct_lost_percent = 41).note)
        // The user stays on a direct route that drops packets, and is told so.
        assertEquals("direct route loses 41%", LineStatus("direct", direct = "poor", direct_lost_percent = 41).note)
    }

    @Test fun theStatusOfThePhoneCoreIsRead() {
        val json = """{"ok":true,"line":{"chosen":"direct","switching":true,"failed":"","relay_ms":90,"direct":"","direct_ms":null,"direct_lost_percent":null}}"""
        assertEquals(LineStatus("direct", switching = true, relay_ms = 90), Json.decodeFromString(StreamStatusResp.serializer(), json).line)
    }
}
