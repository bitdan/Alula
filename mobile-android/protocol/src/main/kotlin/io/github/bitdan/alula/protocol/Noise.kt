package io.github.bitdan.alula.protocol

// Noise_IK_25519_ChaChaPoly_SHA256, the initiator only, written from the Noise specification on top
// of a library's primitives. Checked byte for byte against protocol/examples/noise.json.

private val PROTOCOL_NAME = "Noise_IK_25519_ChaChaPoly_SHA256".toByteArray(Charsets.US_ASCII)
private val PROLOGUE = "alula-remote/1".toByteArray(Charsets.US_ASCII)
private val EMPTY = ByteArray(0)

/** The most one encrypted message holds, its tag included. */
internal const val MAX_NOISE_MESSAGE = 65535

public class KeyPair private constructor(internal val privateKey: ByteArray, public val publicKey: ByteArray) {
    public companion object {
        /** [privateKey] must be 32 bytes from the system's secure random source. */
        public fun from(privateKey: ByteArray): KeyPair {
            if (privateKey.size != KEY_LENGTH) throw ProtocolException(ProtocolError.BadKey)
            return KeyPair(privateKey.copyOf(), x25519PublicKey(privateKey))
        }
    }
}

/** One direction of an encrypted connection. Every call uses up a nonce, also a failed one. */
public class CipherState internal constructor(private val key: ByteArray) {
    private var counter = 0L

    public fun encrypt(plaintext: ByteArray): ByteArray = encrypt(plaintext, EMPTY)

    /** Throws when the message was changed, repeated or is out of order. */
    public fun decrypt(ciphertext: ByteArray): ByteArray = decrypt(ciphertext, EMPTY)

    internal fun encrypt(plaintext: ByteArray, associated: ByteArray): ByteArray {
        if (plaintext.size > MAX_NOISE_MESSAGE - TAG_LENGTH) throw ProtocolException(ProtocolError.MessageTooLong)
        return chaChaPolySeal(key, nextNonce(), plaintext, associated)
    }

    internal fun decrypt(ciphertext: ByteArray, associated: ByteArray): ByteArray {
        if (ciphertext.size > MAX_NOISE_MESSAGE) throw ProtocolException(ProtocolError.MessageTooLong)
        val nonce = nextNonce()
        if (ciphertext.size < TAG_LENGTH) throw ProtocolException(ProtocolError.DecryptionFailed)
        return chaChaPolyOpen(key, nonce, ciphertext, associated)
    }

    /** Four zero bytes and the counter, little endian. */
    private fun nextNonce(): ByteArray {
        if (counter == Long.MAX_VALUE) throw ProtocolException(ProtocolError.NoncesUsedUp)
        val value = counter++
        return ByteArray(12) { index -> if (index < 4) 0 else (value ushr (8 * (index - 4))).toByte() }
    }
}

public class Transport internal constructor(
    public val sending: CipherState,
    public val receiving: CipherState,
    public val handshakeHash: ByteArray,
)

/** The app's side of one handshake. Send [message], then call [finish] with the computer's answer. */
public class Handshake(private val local: KeyPair, private val ephemeral: KeyPair, remotePublicKey: ByteArray) {
    private val state: SymmetricState
    private var isFinished = false

    public val message: ByteArray

    init {
        if (remotePublicKey.size != KEY_LENGTH) throw ProtocolException(ProtocolError.BadKey)
        state = SymmetricState(remotePublicKey)
        state.mixHash(ephemeral.publicKey)
        state.mixKey(x25519(ephemeral.privateKey, remotePublicKey))
        val encryptedStatic = state.encryptAndHash(local.publicKey)
        state.mixKey(x25519(local.privateKey, remotePublicKey))
        message = ephemeral.publicKey + encryptedStatic + state.encryptAndHash(EMPTY)
    }

    /** Throws unless the answer comes from the computer that holds the key. Works once. */
    public fun finish(answer: ByteArray): Transport {
        if (isFinished || answer.size != KEY_LENGTH + TAG_LENGTH) throw ProtocolException(ProtocolError.HandshakeFailed)
        isFinished = true
        val remoteEphemeral = answer.copyOf(KEY_LENGTH)
        state.mixHash(remoteEphemeral)
        state.mixKey(x25519(ephemeral.privateKey, remoteEphemeral))
        state.mixKey(x25519(local.privateKey, remoteEphemeral))
        state.decryptAndHash(answer.copyOfRange(KEY_LENGTH, answer.size))
        val (sending, receiving) = state.split()
        return Transport(sending, receiving, state.hash)
    }
}

internal class SymmetricState(responderPublicKey: ByteArray) {
    // The name has exactly 32 bytes, so it is used as it is instead of hashed.
    private var chainingKey = PROTOCOL_NAME
    private var cipher: CipherState? = null

    var hash = PROTOCOL_NAME
        private set

    init {
        mixHash(PROLOGUE)
        mixHash(responderPublicKey)
    }

    fun mixHash(data: ByteArray) {
        hash = sha256(hash + data)
    }

    fun mixKey(input: ByteArray) {
        val (nextChainingKey, key) = deriveTwo(chainingKey, input)
        chainingKey = nextChainingKey
        cipher = CipherState(key)
    }

    fun encryptAndHash(plaintext: ByteArray): ByteArray {
        val ciphertext = checkNotNull(cipher).encrypt(plaintext, hash)
        mixHash(ciphertext)
        return ciphertext
    }

    fun decryptAndHash(ciphertext: ByteArray): ByteArray {
        val plaintext = checkNotNull(cipher).decrypt(ciphertext, hash)
        mixHash(ciphertext)
        return plaintext
    }

    /** First what the initiator sends with, then what it receives with. */
    fun split(): Pair<CipherState, CipherState> {
        val (first, second) = deriveTwo(chainingKey, EMPTY)
        return CipherState(first) to CipherState(second)
    }
}

private fun deriveTwo(chainingKey: ByteArray, input: ByteArray): Pair<ByteArray, ByteArray> {
    val secret = hmacSha256(chainingKey, input)
    val first = hmacSha256(secret, byteArrayOf(1))
    return first to hmacSha256(secret, first + 2)
}
