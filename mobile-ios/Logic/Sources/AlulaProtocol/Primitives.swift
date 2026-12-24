#if canImport(CryptoKit)
import CryptoKit
#else
import Crypto
#endif

// The only file that touches a cryptography library.

let keyLength = 32
let tagLength = 16

func x25519PublicKey(_ privateKey: [UInt8]) throws(ProtocolError) -> [UInt8] {
    guard let key = try? Curve25519.KeyAgreement.PrivateKey(rawRepresentation: privateKey) else { throw .badKey }
    return [UInt8](key.publicKey.rawRepresentation)
}

/// Throws for a public key that makes the secret all zeros, whoever holds the private key.
func x25519(_ privateKey: [UInt8], _ publicKey: [UInt8]) throws(ProtocolError) -> [UInt8] {
    guard let local = try? Curve25519.KeyAgreement.PrivateKey(rawRepresentation: privateKey),
          let remote = try? Curve25519.KeyAgreement.PublicKey(rawRepresentation: publicKey),
          let secret = try? local.sharedSecretFromKeyAgreement(with: remote)
    else { throw .badKey }
    let bytes = secret.withUnsafeBytes { [UInt8]($0) }
    // CryptoKit is not documented to refuse this one.
    guard bytes.contains(where: { $0 != 0 }) else { throw .badKey }
    return bytes
}

/// Returns the ciphertext followed by the tag.
func chaChaPolySeal(key: [UInt8], nonce: [UInt8], plaintext: [UInt8], associated: [UInt8]) -> [UInt8] {
    guard let nonce = try? ChaChaPoly.Nonce(data: nonce),
          let box = try? ChaChaPoly.seal(plaintext, using: SymmetricKey(data: key), nonce: nonce, authenticating: associated)
    else { preconditionFailure("The key has 32 bytes and the nonce 12") }
    return [UInt8](box.ciphertext) + [UInt8](box.tag)
}

/// Throws `ProtocolError.decryptionFailed` when anything does not match.
func chaChaPolyOpen(key: [UInt8], nonce: [UInt8], ciphertext: [UInt8], associated: [UInt8]) throws(ProtocolError) -> [UInt8] {
    guard ciphertext.count >= tagLength,
          let nonce = try? ChaChaPoly.Nonce(data: nonce),
          let box = try? ChaChaPoly.SealedBox(
              nonce: nonce,
              ciphertext: ciphertext.dropLast(tagLength),
              tag: ciphertext.suffix(tagLength)
          ),
          let plaintext = try? ChaChaPoly.open(box, using: SymmetricKey(data: key), authenticating: associated)
    else { throw .decryptionFailed }
    return [UInt8](plaintext)
}

func sha256(_ data: [UInt8]) -> [UInt8] {
    [UInt8](SHA256.hash(data: data))
}

func hmacSha256(key: [UInt8], data: [UInt8]) -> [UInt8] {
    [UInt8](HMAC<SHA256>.authenticationCode(for: data, using: SymmetricKey(data: key)))
}
