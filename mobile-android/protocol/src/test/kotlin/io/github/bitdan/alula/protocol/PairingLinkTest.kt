package io.github.bitdan.alula.protocol

import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Test

class PairingLinkTest {
    private val publicKey = ByteArray(32) { 200.toByte() }
    private val key = toBase64Url(publicKey)
    private val secret = "AAECAwQFBgcICQoLDA0ODw"

    private fun error(text: String) = assertThrows(PairingLinkException::class.java) { parsePairingLink(text) }.error

    @Test
    fun readsAddressesIPv6AndEscapes() {
        val addresses = "192.168.1.5%3A27866%2C%5Bfd7a%3A%3A1%5D%3A27866"
        for (start in listOf("alula://pair", "ALULA://Pair/")) {
            val link = parsePairingLink(" $start?v=3&k=$key&s=$secret&a=$addresses&new=1\n")
            assertArrayEquals(publicKey, link.publicKey)
            assertEquals(secret, link.secret)
            assertEquals(listOf("192.168.1.5:27866", "[fd7a::1]:27866"), link.addresses)
        }
    }

    @Test
    fun tellsApartOtherCodesNewerVersionsAndDamage() {
        assertEquals(PairingLinkError.NotALink, error("https://example.com"))
        assertEquals(PairingLinkError.NotALink, error(""))
        assertEquals(PairingLinkError.NotALink, error("alula://pair?"))
        assertEquals(PairingLinkError.NotALink, error("alula://pairs?v=1"))
        assertEquals(PairingLinkError.OlderVersion, error("alula://pair?v=1&k=$key"))
        assertEquals(PairingLinkError.OlderVersion, error("alula://pair?v=2&k=$key"))
        assertEquals(PairingLinkError.NewerVersion, error("alula://pair?v=4&k=$key"))
        assertEquals(PairingLinkError.Damaged, error("alula://pair?k=$key&s=$secret&a=a:1"))
        assertEquals(PairingLinkError.Damaged, error("alula://pair?v=3&k=${key.drop(1)}&s=$secret&a=a:1"))
        assertEquals(PairingLinkError.Damaged, error("alula://pair?v=3&k=$key&s=${secret.drop(1)}&a=a:1"))
        assertEquals(PairingLinkError.Damaged, error("alula://pair?v=3&k=$key&s=$secret"))
        assertEquals(PairingLinkError.Damaged, error("alula://pair?v=3&k=$key&s=$secret&a=" + List(9) { "a:1" }.joinToString(",")))
        assertEquals(PairingLinkError.Damaged, error("alula://pair?v=3&k=$key&s=$secret&a=%E0%A4%A"))
        assertEquals(PairingLinkError.Damaged, error("alula://pair?v=3&k=$key&s=$secret&a=a:1&new=%FF"))
    }

    @Test
    fun acceptsOnlyHostAndPort() {
        for (address in listOf("pc.local:1", "10.0.0.1:65535", "[::1]:27866", "[fe80::1%wlan0]:27866")) {
            assertTrue(address, isAddress(address))
        }
        for (address in listOf("10.0.0.1", "a@b:1", "a/b:1", "a:0", "a:70000", "::1:5", "a:1/x", "a:1\n", "a:١", "")) {
            assertTrue(address, !isAddress(address))
        }
    }

    @Test
    fun roundTripsBase64Url() {
        assertEquals("AGHC", toBase64Url(byteArrayOf(0, 97, 194.toByte())))
        assertEquals("-_8", toBase64Url(byteArrayOf(251.toByte(), 255.toByte())))
        for (length in 0 until 40) {
            val bytes = ByteArray(length) { (it * 97 + length).toByte() }
            assertArrayEquals(bytes, fromBase64Url(toBase64Url(bytes)))
        }
        for (text in listOf("A", "AB", "AA==", "AA A", "+/8", "中")) assertNull(text, fromBase64Url(text))
    }

    @Test
    fun knowsTailscaleAddresses() {
        val yes = listOf("100.64.0.1:1", "100.127.255.255:1", "[fd7a:115c:a1e0::1]:1", "[FD7A:115C:A1E0:ab12::1]:1")
        val no = listOf("100.63.0.1:1", "100.128.0.1:1", "192.168.1.5:1", "[fd7a:115c:a1e1::1]:1", "[fd00::5]:1", "100.64.example:1", "pc:1")
        assertEquals(yes, (yes + no).filter(::isTailscale))
    }
}
