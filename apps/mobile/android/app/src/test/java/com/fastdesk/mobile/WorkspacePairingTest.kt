package com.fastdesk.mobile

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class WorkspacePairingTest {
    private val saved = WorkspaceConfig(
        passphrase = "workspace test",
        relayUrl = "http://127.0.0.1:3340",
        rendezvousUrl = "http://127.0.0.1:3341",
        inviteCode = "test invite",
        trustToken = "test token"
    )

    @Test
    fun kdfChangeCreatesANewWorkspaceWithoutInheritingCredentials() {
        val next = saved.importPairing(ParseQrResp(ok = true, v = 2, passphrase = saved.passphrase))
        assertEquals(2, next.kdfVersion)
        assertFalse(saved.sameWorkspace(next))
        assertEquals("", next.relayUrl)
        assertEquals("", next.rendezvousUrl)
        assertEquals("", next.inviteCode)
        assertEquals("", next.trustToken)
    }

    @Test
    fun workspaceOnlyV1PairingKeepsTheConfiguredRoutes() {
        val next = saved.importPairing(ParseQrResp(ok = true, passphrase = saved.passphrase))
        assertTrue(saved.sameWorkspace(next))
        assertEquals(saved.relayUrl, next.relayUrl)
        assertEquals(saved.rendezvousUrl, next.rendezvousUrl)
        assertEquals(saved.inviteCode, next.inviteCode)
    }

    @Test
    fun pairingADeviceKeepsAnExplicitDraftRouteWithoutReusingSavedCredentials() {
        val draft = saved.copy(relayUrl = "http://127.0.0.1:4340")
        val pairing = ParseQrResp(ok = true, passphrase = saved.passphrase, peer_endpoint_id = "endpoint")
        val next = draft.importPairing(pairing, saved)
        assertEquals(draft.relayUrl, next.relayUrl)
        assertEquals("", next.rendezvousUrl)
        assertEquals("", next.inviteCode)
    }

    @Test
    fun replacingConfiguredRelayDoesNotTransferThePreviousInvite() {
        val next = saved.importRelay(ParseRelayResp(ok = true, relay_url = "http://127.0.0.1:4340"))
        assertEquals("", next.inviteCode)
        assertEquals("", next.rendezvousUrl)
        assertEquals(saved.trustToken, next.trustToken)
    }

    @Test
    fun replacingPassphraseClearsInheritedCredentialsButKeepsExplicitRouteEdits() {
        val edited = saved.copy(passphrase = "different workspace", relayUrl = "http://127.0.0.1:4340")
        val next = saved.editingWorkspace(edited, saved)
        assertEquals(edited.relayUrl, next.relayUrl)
        assertEquals("", next.inviteCode)
        assertEquals("", next.rendezvousUrl)
        assertEquals("", next.trustToken)
    }

    @Test
    fun pairingReplacesEndpointCandidatesAndDiscoveryDoesNotEraseThePairing() {
        val old = PeerDevice(
            device_id = "qr-host", hostname = "Test desktop", os = "win", endpoint_id = "endpoint",
            direct_addrs = listOf("127.0.0.1:19001"), relay_url = saved.relayUrl
        )
        val other = old.copy(device_id = "qr-other", endpoint_id = "other")
        val pairing = old.copy(direct_addrs = emptyList(), relay_url = "")
        val updated = mergeWorkspacePeers(listOf(old, other), listOf(pairing), paired = true)
        assertEquals(listOf(pairing, other), updated)
        val discovered = old.copy(device_id = "advertisement")
        assertEquals(updated, mergeWorkspacePeers(updated, listOf(discovered)))
        assertEquals("endpoint", workspaceUnlockKey("legacy", "legacy", old))
        assertEquals("workspace/new/endpoint", workspaceUnlockKey("new", "legacy", old))
    }
}
