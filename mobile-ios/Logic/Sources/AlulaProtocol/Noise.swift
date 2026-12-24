// Noise_IK_25519_ChaChaPoly_SHA256, the initiator only, written from the Noise specification on top
// of a library's primitives. Checked byte for byte against protocol/examples/noise.json.

private let protocolName = [UInt8]("Noise_IK_25519_ChaChaPoly_SHA256".utf8)
private let prologue = [UInt8]("alula-remote/1".utf8)

/// The most one encrypted message holds, its tag included.
let maxNoiseMessage = 65535

public struct KeyPair: Sendable, CustomStringConvertible {
    let privateKey: [UInt8]
    public let publicKey: [UInt8]

    /// `privateKey` must be 32 bytes from the system's secure random source.
    public init(privateKey: [UInt8]) throws(ProtocolError) {
        guard privateKey.count == keyLength else { throw .badKey }
        self.privateKey = privateKey
        publicKey = try x25519PublicKey(privateKey)
    }

    /// Without the private key, which must not end up in a log.
    public var description: String { "KeyPair(\(toBase64Url(publicKey)))" }
}

/// One direction of an encrypted connection. Every call uses up a nonce, also a failed one.
public final class CipherState {
    private let key: [UInt8]
    private var counter: UInt64 = 0

    init(key: [UInt8]) {
        self.key = key
    }

    public func encrypt(_ plaintext: [UInt8]) throws(ProtocolError) -> [UInt8] {
        try encrypt(plaintext, associated: [])
    }

    /// Throws when the message was changed, repeated or is out of order.
    public func decrypt(_ ciphertext: [UInt8]) throws(ProtocolError) -> [UInt8] {
        try decrypt(ciphertext, associated: [])
    }

    func encrypt(_ plaintext: [UInt8], associated: [UInt8]) throws(ProtocolError) -> [UInt8] {
        guard plaintext.count <= maxNoiseMessage - tagLength else { throw .messageTooLong }
        return chaChaPolySeal(key: key, nonce: try nextNonce(), plaintext: plaintext, associated: associated)
    }

    func decrypt(_ ciphertext: [UInt8], associated: [UInt8]) throws(ProtocolError) -> [UInt8] {
        guard ciphertext.count <= maxNoiseMessage else { throw .messageTooLong }
        return try chaChaPolyOpen(key: key, nonce: try nextNonce(), ciphertext: ciphertext, associated: associated)
    }

    /// Four zero bytes and the counter, little endian.
    private func nextNonce() throws(ProtocolError) -> [UInt8] {
        guard counter < UInt64.max else { throw .noncesUsedUp }
        let value = counter
        counter += 1
        return (0..<12).map { index in index < 4 ? 0 : UInt8(truncatingIfNeeded: value >> UInt64(8 * (index - 4))) }
    }
}

public struct Transport {
    public let sending: CipherState
    public let receiving: CipherState
    public let handshakeHash: [UInt8]
}

/// The app's side of one handshake. Send `message`, then call `finish` with the computer's answer.
public final class Handshake {
    private let local: KeyPair
    private let ephemeral: KeyPair
    private var state: SymmetricState
    private var isFinished = false

    public let message: [UInt8]

    public init(local: KeyPair, ephemeral: KeyPair, remotePublicKey: [UInt8]) throws(ProtocolError) {
        guard remotePublicKey.count == keyLength else { throw .badKey }
        var state = SymmetricState(responderPublicKey: remotePublicKey)
        state.mixHash(ephemeral.publicKey)
        state.mixKey(try x25519(ephemeral.privateKey, remotePublicKey))
        let encryptedStatic = try state.encryptAndHash(local.publicKey)
        state.mixKey(try x25519(local.privateKey, remotePublicKey))
        message = ephemeral.publicKey + encryptedStatic + (try state.encryptAndHash([]))
        self.local = local
        self.ephemeral = ephemeral
        self.state = state
    }

    /// Throws unless the answer comes from the computer that holds the key. Works once.
    public func finish(_ answer: [UInt8]) throws(ProtocolError) -> Transport {
        guard !isFinished, answer.count == keyLength + tagLength else { throw .handshakeFailed }
        isFinished = true
        let remoteEphemeral = [UInt8](answer.prefix(keyLength))
        state.mixHash(remoteEphemeral)
        state.mixKey(try x25519(ephemeral.privateKey, remoteEphemeral))
        state.mixKey(try x25519(local.privateKey, remoteEphemeral))
        _ = try state.decryptAndHash([UInt8](answer.dropFirst(keyLength)))
        let (sending, receiving) = state.split()
        return Transport(sending: sending, receiving: receiving, handshakeHash: state.hash)
    }
}

struct SymmetricState {
    // The name has exactly 32 bytes, so it is used as it is instead of hashed.
    private var chainingKey = protocolName
    private var cipher: CipherState?

    private(set) var hash = protocolName

    init(responderPublicKey: [UInt8]) {
        mixHash(prologue)
        mixHash(responderPublicKey)
    }

    mutating func mixHash(_ data: [UInt8]) {
        hash = sha256(hash + data)
    }

    mutating func mixKey(_ input: [UInt8]) {
        let (nextChainingKey, key) = deriveTwo(chainingKey, input)
        chainingKey = nextChainingKey
        cipher = CipherState(key: key)
    }

    mutating func encryptAndHash(_ plaintext: [UInt8]) throws(ProtocolError) -> [UInt8] {
        guard let cipher else { preconditionFailure("No key yet") }
        let ciphertext = try cipher.encrypt(plaintext, associated: hash)
        mixHash(ciphertext)
        return ciphertext
    }

    mutating func decryptAndHash(_ ciphertext: [UInt8]) throws(ProtocolError) -> [UInt8] {
        guard let cipher else { preconditionFailure("No key yet") }
        let plaintext = try cipher.decrypt(ciphertext, associated: hash)
        mixHash(ciphertext)
        return plaintext
    }

    /// First what the initiator sends with, then what it receives with.
    func split() -> (CipherState, CipherState) {
        let (first, second) = deriveTwo(chainingKey, [])
        return (CipherState(key: first), CipherState(key: second))
    }
}

private func deriveTwo(_ chainingKey: [UInt8], _ input: [UInt8]) -> ([UInt8], [UInt8]) {
    let secret = hmacSha256(key: chainingKey, data: input)
    let first = hmacSha256(key: secret, data: [1])
    return (first, hmacSha256(key: secret, data: first + [2]))
}
