package io.github.bitdan.alula.protocol

import java.security.MessageDigest
import javax.crypto.Mac
import javax.crypto.spec.SecretKeySpec
import org.bouncycastle.crypto.InvalidCipherTextException
import org.bouncycastle.crypto.modes.ChaCha20Poly1305
import org.bouncycastle.crypto.params.AEADParameters
import org.bouncycastle.crypto.params.KeyParameter
import org.bouncycastle.math.ec.rfc7748.X25519

/** The only file that touches a cryptography library, except for the signature of updates in `Release.kt`. */

internal const val KEY_LENGTH = 32
internal const val TAG_LENGTH = 16

internal fun x25519PublicKey(privateKey: ByteArray): ByteArray =
    ByteArray(KEY_LENGTH).also { X25519.generatePublicKey(privateKey, 0, it, 0) }

/** Throws for a public key that makes the secret all zeros, whoever holds the private key. */
internal fun x25519(privateKey: ByteArray, publicKey: ByteArray): ByteArray {
    val secret = ByteArray(KEY_LENGTH)
    if (!X25519.calculateAgreement(privateKey, 0, publicKey, 0, secret, 0)) throw ProtocolException(ProtocolError.BadKey)
    return secret
}

/** Returns the ciphertext followed by the tag. */
internal fun chaChaPolySeal(key: ByteArray, nonce: ByteArray, plaintext: ByteArray, associated: ByteArray): ByteArray =
    chaChaPoly(true, key, nonce, plaintext, associated)

/** Throws [ProtocolError.DecryptionFailed] when anything does not match. */
internal fun chaChaPolyOpen(key: ByteArray, nonce: ByteArray, ciphertext: ByteArray, associated: ByteArray): ByteArray =
    try {
        chaChaPoly(false, key, nonce, ciphertext, associated)
    } catch (_: InvalidCipherTextException) {
        throw ProtocolException(ProtocolError.DecryptionFailed)
    }

private fun chaChaPoly(isSealing: Boolean, key: ByteArray, nonce: ByteArray, input: ByteArray, associated: ByteArray): ByteArray {
    val cipher = ChaCha20Poly1305()
    cipher.init(isSealing, AEADParameters(KeyParameter(key), TAG_LENGTH * 8, nonce, associated))
    val output = ByteArray(cipher.getOutputSize(input.size))
    val written = cipher.processBytes(input, 0, input.size, output, 0)
    cipher.doFinal(output, written)
    return output
}

internal fun sha256(data: ByteArray): ByteArray = MessageDigest.getInstance("SHA-256").digest(data)

internal fun hmacSha256(key: ByteArray, data: ByteArray): ByteArray =
    Mac.getInstance("HmacSHA256").run {
        init(SecretKeySpec(key, "HmacSHA256"))
        doFinal(data)
    }
