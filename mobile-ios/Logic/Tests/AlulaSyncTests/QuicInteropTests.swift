import AlulaConnection
import AlulaProtocol
import Foundation
import XCTest

#if canImport(Network)
import Network
import os
import Security
#endif

final class QuicInteropTests: XCTestCase {
    func testFrames() throws {
        XCTAssertThrowsError(try QuicFrame.encode([]))
        XCTAssertThrowsError(try QuicFrame.encode(Array(repeating: 0, count: 65536)))
        XCTAssertThrowsError(try QuicFrame.length([0, 0]))
        XCTAssertThrowsError(try QuicFrame.length([1]))
        XCTAssertEqual(try QuicFrame.encode([42]), [0, 1, 42])
        XCTAssertEqual(try QuicFrame.length([255, 255]), 65535)
    }

    #if canImport(Network)
    func testTwoStreamsOnOneConnection() throws {
        let env = ProcessInfo.processInfo.environment
        guard let value = env["ALULA_QUIC_PORT"] else { throw XCTSkip("See protocol/quic.md") }
        let port = try XCTUnwrap(NWEndpoint.Port(value))
        let pin = try XCTUnwrap(Data(base64Encoded: env["ALULA_QUIC_CERT"] ?? ""))
        let queue = DispatchQueue(label: "quic-probe")
        let options = NWProtocolQUIC.Options(alpn: ["alula-remote-probe/1"])
        sec_protocol_options_set_verify_block(options.securityProtocolOptions, { _, trust, complete in
            let peer = sec_trust_copy_ref(trust).takeRetainedValue()
            let chain = SecTrustCopyCertificateChain(peer) as? [SecCertificate]
            complete(chain?.first.map { SecCertificateCopyData($0) as Data == pin } ?? false)
        }, queue)
        let group = NWConnectionGroup(with: NWMultiplexGroup(to: .hostPort(host: "127.0.0.1", port: port)),
                                      using: NWParameters(quic: options))
        defer { group.cancel() }
        let ready = expectation(description: "QUIC handshake")
        group.stateUpdateHandler = { state in
            switch state {
            case .ready: ready.fulfill()
            case .failed(let error): XCTFail("\(error)"); ready.fulfill()
            default: break
            }
        }
        group.start(queue: queue)
        wait(for: [ready], timeout: 5)
        let desktop = try XCTUnwrap(Data(base64Encoded: env["ALULA_QUIC_KEY"] ?? ""))
        let phone = try key()
        for kind in [ChannelKind.chat, .files] {
            let stream = try XCTUnwrap(group.extract())
            defer { stream.cancel() }
            stream.start(queue: queue)
            let handshake = try Handshake(local: phone, ephemeral: key(), remotePublicKey: Array(desktop))
            let answer = try exchange(stream, [kind.rawValue] + QuicFrame.encode(handshake.message))
            let transport = try handshake.finish(answer)
            let chat: [UInt8] = [0] + Array("{}".utf8)
            let file: [UInt8] = [2] + Array(repeating: 1, count: 65518)
            let sealed = try transport.sending.encrypt(kind == .chat ? chat : file)
            let reply = try exchange(stream, QuicFrame.encode(sealed))
            let ack: [UInt8] = [3, 0, 0, 0, 0, 0, 0, 0xff, 0xee]
            XCTAssertEqual(try transport.receiving.decrypt(reply), kind == .chat ? chat : ack)
        }
    }

    private func key() throws -> KeyPair {
        var bytes = [UInt8](repeating: 0, count: 32)
        guard SecRandomCopyBytes(kSecRandomDefault, 32, &bytes) == errSecSuccess else { throw CocoaError(.fileReadUnknown) }
        return try KeyPair(privateKey: bytes)
    }

    private func exchange(_ stream: NWConnection, _ request: [UInt8]) throws -> [UInt8] {
        stream.send(content: Data(request), completion: .contentProcessed { error in
            if let error { XCTFail("\(error)") }
        })
        let length = try QuicFrame.length(read(stream, count: 2))
        return try read(stream, count: length)
    }

    private func read(_ stream: NWConnection, count: Int) throws -> [UInt8] {
        let done = expectation(description: "QUIC receive")
        let result = OSAllocatedUnfairLock<Data?>(initialState: nil)
        stream.receive(minimumIncompleteLength: count, maximumLength: count) { data, _, _, error in
            XCTAssertNil(error)
            result.withLock { $0 = data }
            done.fulfill()
        }
        wait(for: [done], timeout: 5)
        let data = try XCTUnwrap(result.withLock { $0 })
        XCTAssertEqual(data.count, count)
        return Array(data)
    }
    #endif
}
