import AlulaTestSupport
import Testing

@testable import AlulaProtocol

struct NoiseTests {
    private let vector: [String: JSONValue]
    private let app: KeyPair
    private let computer: KeyPair

    init() throws {
        vector = JSONValue?(try Examples.read("noise")).fields
        app = try KeyPair(privateKey: hex(vector["app"].fields["private"].text))
        computer = try KeyPair(privateKey: hex(vector["computer"].fields["private"].text))
    }

    private func field(_ side: String, _ name: String) -> String {
        vector[side].fields[name].text
    }

    private func newHandshake() throws -> Handshake {
        let ephemeral = try KeyPair(privateKey: hex(field("app", "ephemeral_private")))
        return try Handshake(local: app, ephemeral: ephemeral, remotePublicKey: computer.publicKey)
    }

    private func respond(_ handshake: Handshake) throws -> Responder {
        let ephemeral = try KeyPair(privateKey: hex(field("computer", "ephemeral_private")))
        return try Responder(local: computer, ephemeral: ephemeral, message: handshake.message)
    }

    @Test func reproducesKeysHandshakeAndEverySegment() throws {
        #expect(toHex(app.publicKey) == field("app", "public"))
        #expect(toHex(computer.publicKey) == field("computer", "public"))
        let handshake = try self.newHandshake()
        let messages = vector["handshake"].list.map { JSONValue?($0).text }
        #expect(toHex(handshake.message) == messages[0])
        let responder = try respond(handshake)
        #expect(toHex(responder.answer) == messages[1])
        #expect(responder.remotePublicKey == app.publicKey)
        let transport = try handshake.finish(hex(messages[1]))
        #expect(toHex(transport.handshakeHash) == vector["handshake_hash"].text)

        let examples = vector["messages"].list.map { JSONValue?($0).fields }
        #expect(!examples.isEmpty)
        for example in examples {
            let isFromApp = example["from"].text == "app"
            let sender = isFromApp ? transport.sending : responder.transport.sending
            let receiver = isFromApp ? responder.transport.receiving : transport.receiving
            let expected = example["segments"].list.map { JSONValue?($0).text }
            let opened = try expected.map { try receiver.decrypt(hex($0)) }
            let text = example["json"].text
            #expect(opened.flatMap { $0.dropFirst() } == Array(text.utf8))
            let joiner = MessageJoiner()
            #expect(try opened.map { try joiner.add($0) }.last == json(text))
            let segments = try splitMessage(Array(text.utf8), contentSize: opened[0].count - 1)
            #expect(try segments.map { toHex(try sender.encrypt($0)) } == expected)
        }
    }

    @Test func refusesAChangedOrShortenedHandshake() throws {
        let answer = try respond(newHandshake()).answer
        for index in [0, 31, 32, 40, answer.count - 1] {
            var changed = answer
            changed[index] ^= 1
            #expect(throws: ProtocolError.decryptionFailed) { try newHandshake().finish(changed) }
        }
        #expect(throws: ProtocolError.handshakeFailed) { try newHandshake().finish(answer.dropLast()) }
        #expect(throws: ProtocolError.handshakeFailed) { try newHandshake().finish(answer + [0]) }
        #expect(throws: ProtocolError.handshakeFailed) { try newHandshake().finish([]) }
        #expect(throws: ProtocolError.badKey) { try newHandshake().finish([UInt8](repeating: 0, count: answer.count)) }
    }

    @Test func refusesAnotherComputerAndASecondAnswer() throws {
        let stranger = try randomKeyPair()
        #expect(throws: ProtocolError.decryptionFailed) {
            try Responder(local: stranger, ephemeral: randomKeyPair(), message: newHandshake().message)
        }
        let toStranger = try Handshake(local: app, ephemeral: randomKeyPair(), remotePublicKey: stranger.publicKey)
        let foreign = try respond(newHandshake()).answer
        #expect(throws: ProtocolError.decryptionFailed) { try toStranger.finish(foreign) }
        let handshake = try self.newHandshake()
        let answer = try respond(handshake).answer
        _ = try handshake.finish(answer)
        #expect(throws: ProtocolError.handshakeFailed) { try handshake.finish(answer) }
    }

    /// What the computer sends with and the app receives with.
    private func connect() throws -> (CipherState, CipherState) {
        let handshake = try self.newHandshake()
        let responder = try respond(handshake)
        return (responder.transport.sending, try handshake.finish(responder.answer).receiving)
    }

    @Test func refusesChangedShortenedLongRepeatedAndReorderedMessages() throws {
        let content: [UInt8] = [0, 1, 2]

        for index in 0..<(content.count + tagLength) {
            let (sending, receiving) = try connect()
            var changed = try sending.encrypt(content)
            changed[index] ^= 1
            #expect(throws: ProtocolError.decryptionFailed) { try receiving.decrypt(changed) }
        }
        for length in 0..<(content.count + tagLength) {
            let (sending, receiving) = try connect()
            let shortened = Array(try sending.encrypt(content).prefix(length))
            #expect(throws: ProtocolError.decryptionFailed) { try receiving.decrypt(shortened) }
        }

        let (sending, receiving) = try connect()
        let longest = (0..<(maxNoiseMessage - tagLength)).map { UInt8(truncatingIfNeeded: $0) }
        let sealed = try sending.encrypt(longest)
        #expect(sealed.count == maxNoiseMessage)
        #expect(try receiving.decrypt(sealed) == longest)
        #expect(throws: ProtocolError.decryptionFailed) { try receiving.decrypt(sealed) }
        #expect(throws: ProtocolError.messageTooLong) { try sending.encrypt(longest + [0]) }
        #expect(throws: ProtocolError.messageTooLong) { try receiving.decrypt(sealed + [0]) }

        let (sender, receiver) = try connect()
        _ = try sender.encrypt(content)
        let second = try sender.encrypt(content)
        #expect(throws: ProtocolError.decryptionFailed) { try receiver.decrypt(second) }
    }

    @Test func refusesKeysThatAreNone() throws {
        #expect(throws: ProtocolError.badKey) { try KeyPair(privateKey: [UInt8](repeating: 0, count: 31)) }
        for length in [32, 33] {
            #expect(throws: ProtocolError.badKey) {
                try Handshake(local: app, ephemeral: randomKeyPair(), remotePublicKey: [UInt8](repeating: 0, count: length))
            }
        }
    }

    @Test func keepsSecretsOutOfDescriptions() {
        #expect("\(app)" == "KeyPair(\(toBase64Url(app.publicKey)))")
        #expect("\(RemoteOperation.pair(secret: "s", name: "n", platform: .ios))" == "pair")
    }
}
