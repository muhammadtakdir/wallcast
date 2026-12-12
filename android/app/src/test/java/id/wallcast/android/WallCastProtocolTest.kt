package id.wallcast.android

import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class WallCastProtocolTest {

    @Test
    fun parseServerUrl_handlesHttpsBareIpAndPath() {
        val ep1 = WallCastUrl.parseServerUrl("https://192.168.1.10:8443").getOrThrow()
        assertEquals("192.168.1.10", ep1.host)
        assertEquals(8443, ep1.port)
        assertEquals("wss://192.168.1.10:8443/ws", ep1.wsUrl)
        assertEquals("https://192.168.1.10:8443", ep1.originUrl)
        assertTrue(ep1.isPrivateLan)

        val ep2 = WallCastUrl.parseServerUrl("10.0.5.22").getOrThrow()
        assertEquals("10.0.5.22", ep2.host)
        assertEquals(8443, ep2.port)
        assertTrue(ep2.isPrivateLan)

        val ep3 = WallCastUrl.parseServerUrl("https://172.16.4.9:9443/receiver").getOrThrow()
        assertEquals("172.16.4.9", ep3.host)
        assertEquals(9443, ep3.port)
        assertEquals("wss://172.16.4.9:9443/ws", ep3.wsUrl)
        assertTrue(ep3.isPrivateLan)
        assertEquals(null, ep3.expectedCertSha256)

        val validFp = "a".repeat(64)
        val ep4 = WallCastUrl.parseServerUrl("https://192.168.1.10:8443/#fp=$validFp").getOrThrow()
        assertEquals(validFp, ep4.expectedCertSha256)
        assertEquals("192.168.1.10:8443", ep4.hostPortKey)

        val epInvalidFp = WallCastUrl.parseServerUrl("https://192.168.1.10:8443/#fp=nothex").getOrThrow()
        assertEquals(null, epInvalidFp.expectedCertSha256)

        assertEquals(
            "EC:B9:06:8D:05:69:4E:8D",
            WallCastUrl.formatShortFingerprint(
                "ecb9068d05694e8d22737b15fc6af3c1669a64bbfb5858a9c40ba7dea0e92f28"
            )
        )

        assertTrue(WallCastUrl.parseServerUrl("").isFailure)
        assertTrue(WallCastUrl.parseServerUrl("https://").isFailure)
    }

    @Test
    fun certPinVerifier_enforcesQrPinAndTofuRules() {
        val fpA = "a".repeat(64)
        val fpB = "b".repeat(64)
        val fpAUpper = "A".repeat(64)

        val qrMatch = CertPinVerifier.evaluate(fpA, fpAUpper, fpB)
        assertTrue(qrMatch is PinCheckOutcome.Matched)

        val qrMismatch = CertPinVerifier.evaluate(fpB, fpA, null) as PinCheckOutcome.Mismatch
        assertTrue(qrMismatch.fromQrOrLink)
        assertEquals(fpA, qrMismatch.expectedSha256)
        assertEquals(fpB, qrMismatch.actualSha256)

        val storedMatch = CertPinVerifier.evaluate(fpB, null, fpB)
        assertTrue(storedMatch is PinCheckOutcome.Matched)

        val storedMismatch = CertPinVerifier.evaluate(fpA, null, fpB) as PinCheckOutcome.Mismatch
        assertFalse(storedMismatch.fromQrOrLink)
        assertEquals(fpB, storedMismatch.expectedSha256)
        assertEquals(fpA, storedMismatch.actualSha256)

        val tofu = CertPinVerifier.evaluate(fpA, null, null)
        assertTrue(tofu is PinCheckOutcome.FirstUseTrusted)
    }

    @Test
    fun isPrivateLanHost_allowsOnlyRfc1918AndLoopback() {
        assertTrue(WallCastUrl.isPrivateLanHost("192.168.0.1"))
        assertTrue(WallCastUrl.isPrivateLanHost("10.255.0.1"))
        assertTrue(WallCastUrl.isPrivateLanHost("172.16.0.1"))
        assertTrue(WallCastUrl.isPrivateLanHost("172.31.255.254"))
        assertTrue(WallCastUrl.isPrivateLanHost("127.0.0.1"))
        assertTrue(WallCastUrl.isPrivateLanHost("localhost"))

        assertFalse(WallCastUrl.isPrivateLanHost("172.15.0.1"))
        assertFalse(WallCastUrl.isPrivateLanHost("172.32.0.1"))
        assertFalse(WallCastUrl.isPrivateLanHost("8.8.8.8"))
        assertFalse(WallCastUrl.isPrivateLanHost("example.com"))
    }

    @Test
    fun computeScaledDimensions_preservesAspectAndAlignsTo16() {
        val (pw, ph) = WallCastUrl.computeScaledDimensions(1080, 2400, 1280)
        assertTrue(pw >= 256 && ph >= 256)
        assertEquals(0, pw % 16)
        assertEquals(0, ph % 16)
        assertTrue(ph == 1280)

        val (lw, lh) = WallCastUrl.computeScaledDimensions(2560, 1440, 1920)
        assertEquals(1920, lw)
        assertEquals(1072, lh) // 1080 floored to multiple of 16 -> 1072
        assertEquals(0, lw % 16)
        assertEquals(0, lh % 16)
    }

    @Test
    fun signalingBuildersAndParsers_matchWallCastProtocol() {
        val joinObj = JSONObject(SignalingClient.buildJoinPresenter("246810", "HP Budi", false))
        assertEquals("join_presenter", joinObj.getString("type"))
        assertEquals("246810", joinObj.getString("pin"))
        assertEquals("HP Budi", joinObj.getString("name"))
        assertFalse(joinObj.getBoolean("has_audio"))

        val welcome = SignalingClient.parseServerMessage(
            """{"type":"welcome_presenter","peer_id":"tx-1","active":true,"receivers":["rx-1","rx-2"]}"""
        ) as ServerEvent.WelcomePresenter
        assertEquals("tx-1", welcome.peerId)
        assertTrue(welcome.active)
        assertEquals(listOf("rx-1", "rx-2"), welcome.receivers)

        val activate = SignalingClient.parseServerMessage(
            """{"type":"stream_activate","receivers":["rx-3"]}"""
        ) as ServerEvent.StreamActivate
        assertEquals(listOf("rx-3"), activate.receivers)

        val answer = SignalingClient.parseServerMessage(
            """{"type":"answer","from_id":"rx-1","sdp":"v=0-ans"}"""
        ) as ServerEvent.Answer
        assertEquals("rx-1", answer.fromId)
        assertEquals("v=0-ans", answer.sdp)

        val ice = SignalingClient.parseServerMessage(
            """{"type":"ice_candidate","from_id":"rx-1","candidate":{"sdpMid":"0","sdpMLineIndex":0,"candidate":"candidate:1"}}"""
        ) as ServerEvent.IceCandidate
        assertEquals("rx-1", ice.fromId)
        assertEquals("0", ice.sdpMid)
        assertEquals("candidate:1", ice.candidate)

        val kicked = SignalingClient.parseServerMessage(
            """{"type":"kicked","reason":"Dihentikan"}"""
        ) as ServerEvent.Kicked
        assertEquals("Dihentikan", kicked.reason)

        val authErr = SignalingClient.parseServerMessage(
            """{"type":"auth_error","message":"PIN salah"}"""
        ) as ServerEvent.AuthError
        assertEquals("PIN salah", authErr.message)
    }
}
