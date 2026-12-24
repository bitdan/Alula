package io.github.bitdan.alula.protocol

import java.util.Base64

/** Unpadded base64url. */
public fun toBase64Url(bytes: ByteArray): String = Base64.getUrlEncoder().withoutPadding().encodeToString(bytes)

/** Returns null for anything but canonical unpadded base64url. */
public fun fromBase64Url(text: String): ByteArray? {
    val bytes = try {
        Base64.getUrlDecoder().decode(text)
    } catch (_: IllegalArgumentException) {
        return null
    }
    return bytes.takeIf { toBase64Url(it) == text }
}
