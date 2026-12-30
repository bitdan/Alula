package io.github.bitdan.alula.protocol

import java.io.ByteArrayOutputStream
import java.nio.ByteBuffer
import java.nio.charset.CharacterCodingException

private const val PREFIX = "alula://pair"
/** As many as a pairing link may have, and as many as are kept. */
public const val MAX_ADDRESSES: Int = 8
private val ADDRESS = Regex("(\\[[0-9A-Fa-f:.]+(?:%[0-9A-Za-z_.-]+)?]|[0-9A-Za-z](?:[0-9A-Za-z.-]*[0-9A-Za-z])?):([1-9][0-9]{0,4})")

public class PairingLink(public val publicKey: ByteArray, public val secret: String, public val addresses: List<String>)

public enum class PairingLinkError { NotALink, OlderVersion, NewerVersion, Damaged }

public class PairingLinkException(public val error: PairingLinkError) : Exception(error.name)

/** Reads `alula://pair?v=3&k=…&s=…&a=…`, or throws [PairingLinkException]. */
public fun parsePairingLink(text: String): PairingLink {
    val link = text.trim()
    val query = link.drop(PREFIX.length).removePrefix("/")
    if (link.take(PREFIX.length).lowercase() != PREFIX || !query.startsWith("?") || query.length == 1) {
        throw PairingLinkException(PairingLinkError.NotALink)
    }
    val values = mutableMapOf<String, String>()
    for (pair in query.drop(1).split("&")) {
        val equals = pair.indexOf('=')
        if (equals < 0) continue
        values[pair.take(equals)] = percentDecode(pair.drop(equals + 1)) ?: throw PairingLinkException(PairingLinkError.Damaged)
    }
    val version = values["v"]
    if ((version?.toIntOrNull() ?: Int.MAX_VALUE) < RemoteWire.VERSION) throw PairingLinkException(PairingLinkError.OlderVersion)
    if (version != null && version != RemoteWire.VERSION.toString()) throw PairingLinkException(PairingLinkError.NewerVersion)
    val publicKey = values["k"]?.let(::fromBase64Url)
    val secret = values["s"].orEmpty()
    val addresses = values["a"].orEmpty().split(",").filter { it.isNotEmpty() }
    val isValid = version != null &&
        fromBase64Url(secret)?.size == 16 &&
        addresses.size in 1..MAX_ADDRESSES &&
        addresses.all(::isAddress)
    if (!isValid || publicKey?.size != KEY_LENGTH) throw PairingLinkException(PairingLinkError.Damaged)
    return PairingLink(publicKey, secret, addresses)
}

/** `host:port`, IPv6 in brackets. Nothing that could smuggle a path or user name into the URL. */
public fun isAddress(address: String): Boolean {
    val port = ADDRESS.matchEntire(address)?.groupValues?.get(2) ?: return false
    return port.toInt() <= 65535
}

/** Whether the [address] is one that Tailscale gives out: 100.64.0.0/10 or fd7a:115c:a1e0::/48. */
public fun isTailscale(address: String): Boolean {
    if (address.startsWith("[")) return address.drop(1).lowercase().startsWith("fd7a:115c:a1e0:")
    val parts = address.substringBeforeLast(':').split(".").map { it.toIntOrNull() ?: return false }
    return parts.size == 4 && parts[0] == 100 && parts[1] in 64..127
}

/** By hand, because `URLDecoder` turns `+` into a space and repairs what is broken. */
private fun percentDecode(text: String): String? {
    val bytes = ByteArrayOutputStream()
    val encoded = text.toByteArray()
    var index = 0
    while (index < encoded.size) {
        if (encoded[index] == '%'.code.toByte()) {
            val high = encoded.getOrNull(index + 1)?.let { Character.digit(it.toInt(), 16) } ?: -1
            val low = encoded.getOrNull(index + 2)?.let { Character.digit(it.toInt(), 16) } ?: -1
            if (high < 0 || low < 0) return null
            bytes.write(high * 16 + low)
            index += 3
        } else {
            bytes.write(encoded[index].toInt())
            index += 1
        }
    }
    return try {
        Charsets.UTF_8.newDecoder().decode(ByteBuffer.wrap(bytes.toByteArray())).toString()
    } catch (_: CharacterCodingException) {
        null
    }
}
