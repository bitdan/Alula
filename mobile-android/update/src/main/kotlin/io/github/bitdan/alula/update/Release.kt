package io.github.bitdan.alula.update

import io.github.bitdan.alula.protocol.ProtocolException
import io.github.bitdan.alula.protocol.count
import io.github.bitdan.alula.protocol.fields
import io.github.bitdan.alula.protocol.parseJson
import io.github.bitdan.alula.protocol.textOrNull
import java.util.Base64
import org.bouncycastle.math.ec.rfc8032.Ed25519

/** What `mobile-latest` says about the newest release. */
public data class Release(
    val versionCode: Long,
    val version: String,
    val notesZh: String,
    val notesEn: String,
    /** Of the APK, under the tag of its version: it never changes once published. */
    val url: String,
    val size: Long,
    val sha256: String,
)

/** The computer app is signed with the same key. This keeps one from passing for the other. */
private const val PURPOSE = "alula-mobile-update/1\n"
private const val MAX_LENGTH = 64 * 1024
private val WebAddress = Regex("https?://.*", RegexOption.DOT_MATCHES_ALL)
private val Sha256 = Regex("[0-9a-f]{64}")

/**
 * Null unless it is signed with the key and complete. The payload is a string in there, so that what is
 * signed is exactly what is read.
 */
public fun openManifest(text: String, publicKey: String): Release? {
    if (text.length > MAX_LENGTH) return null
    val envelope = read(text)
    val payload = envelope["payload"].textOrNull() ?: return null
    val signature = envelope["signature"].textOrNull()?.let(::fromBase64)?.takeIf { it.size == Ed25519.SIGNATURE_SIZE } ?: return null
    val key = fromBase64(publicKey)?.takeIf { it.size == Ed25519.PUBLIC_KEY_SIZE } ?: return null
    val signed = (PURPOSE + payload).toByteArray()
    if (!Ed25519.verify(signature, 0, key, 0, signed, 0, signed.size)) return null
    return releaseOf(payload)
}

private fun releaseOf(payload: String): Release? {
    val fields = read(payload)
    val notes = fields["notes"].fields()
    return Release(
        versionCode = fields["versionCode"].count().takeIf { it > 0 } ?: return null,
        version = fields["version"].textOrNull() ?: return null,
        notesZh = notes["zh"].textOrNull() ?: return null,
        notesEn = notes["en"].textOrNull() ?: return null,
        url = fields["url"].textOrNull()?.takeIf(WebAddress::matches) ?: return null,
        size = fields["size"].count().takeIf { it > 0 } ?: return null,
        sha256 = fields["sha256"].textOrNull()?.takeIf(Sha256::matches) ?: return null,
    )
}

private fun read(text: String) = try {
    parseJson(text.toByteArray()).fields()
} catch (_: ProtocolException) {
    emptyMap()
}

private fun fromBase64(text: String): ByteArray? = try {
    Base64.getDecoder().decode(text)
} catch (_: IllegalArgumentException) {
    null
}
