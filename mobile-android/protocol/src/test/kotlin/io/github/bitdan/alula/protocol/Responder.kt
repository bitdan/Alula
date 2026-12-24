package io.github.bitdan.alula.protocol

/** The computer's side of the handshake. The app never needs it, so it lives with the tests. */
class Responder(local: KeyPair, ephemeral: KeyPair, message: ByteArray) {
    val answer: ByteArray
    val remotePublicKey: ByteArray
    val transport: Transport

    init {
        check(message.size == 2 * KEY_LENGTH + 2 * TAG_LENGTH)
        val state = SymmetricState(local.publicKey)
        val remoteEphemeral = message.copyOf(KEY_LENGTH)
        state.mixHash(remoteEphemeral)
        state.mixKey(x25519(local.privateKey, remoteEphemeral))
        remotePublicKey = state.decryptAndHash(message.copyOfRange(KEY_LENGTH, 2 * KEY_LENGTH + TAG_LENGTH))
        state.mixKey(x25519(local.privateKey, remotePublicKey))
        state.decryptAndHash(message.copyOfRange(2 * KEY_LENGTH + TAG_LENGTH, message.size))

        state.mixHash(ephemeral.publicKey)
        state.mixKey(x25519(ephemeral.privateKey, remoteEphemeral))
        state.mixKey(x25519(ephemeral.privateKey, remotePublicKey))
        answer = ephemeral.publicKey + state.encryptAndHash(ByteArray(0))
        val (receiving, sending) = state.split()
        transport = Transport(sending, receiving, state.hash)
    }
}
