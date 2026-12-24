@testable import AlulaProtocol

/// The computer's side of the handshake. The app never needs it, so it lives with the tests.
public struct Responder {
    public let answer: [UInt8]
    public let remotePublicKey: [UInt8]
    public let transport: Transport

    public init(local: KeyPair, ephemeral: KeyPair, message: [UInt8]) throws {
        precondition(message.count == 2 * keyLength + 2 * tagLength)
        var state = SymmetricState(responderPublicKey: local.publicKey)
        let remoteEphemeral = Array(message[..<keyLength])
        state.mixHash(remoteEphemeral)
        state.mixKey(try x25519(local.privateKey, remoteEphemeral))
        remotePublicKey = try state.decryptAndHash(Array(message[keyLength..<(2 * keyLength + tagLength)]))
        state.mixKey(try x25519(local.privateKey, remotePublicKey))
        _ = try state.decryptAndHash(Array(message[(2 * keyLength + tagLength)...]))

        state.mixHash(ephemeral.publicKey)
        state.mixKey(try x25519(ephemeral.privateKey, remoteEphemeral))
        state.mixKey(try x25519(ephemeral.privateKey, remotePublicKey))
        answer = ephemeral.publicKey + (try state.encryptAndHash([]))
        let (receiving, sending) = state.split()
        transport = Transport(sending: sending, receiving: receiving, handshakeHash: state.hash)
    }
}
