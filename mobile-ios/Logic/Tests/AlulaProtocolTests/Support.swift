import Foundation
import Testing

@testable import AlulaProtocol

struct Example {
    let name: String
    let from: String
    let message: JSONValue
}

/// The files in crates/alula-remote/protocol/examples, which the computer is tested against too.
enum Examples {
    static func messages() throws -> [Example] {
        try ["connect", "conversation", "actions", "cards", "finish", "issues", "schedules", "transfer", "media", "desktop-update"].flatMap { file in
            try JSONValue?(read(file)).list.map { value in
                let example = JSONValue?(value).fields
                return Example(name: example["name"].text, from: example["from"].text, message: try #require(example["message"]))
            }
        }
    }

    static func read(_ file: String) throws -> JSONValue {
        // From mobile-ios/Logic/Tests/AlulaProtocolTests/Support.swift up to the repository.
        let repository = (1...5).reduce(URL(filePath: #filePath)) { path, _ in path.deletingLastPathComponent() }
        let url = repository.appending(path: "crates/alula-remote/protocol/examples/\(file).json")
        return try parseJson([UInt8](Data(contentsOf: url)))
    }
}

func json(_ text: String) throws -> JSONValue {
    try parseJson([UInt8](text.utf8))
}

func hex(_ text: String) -> [UInt8] {
    let digits = text.compactMap { $0.hexDigitValue }
    return stride(from: 0, to: digits.count, by: 2).map { UInt8(digits[$0] * 16 + digits[$0 + 1]) }
}

func toHex(_ bytes: [UInt8]) -> String {
    bytes.map { byte in (byte < 16 ? "0" : "") + String(byte, radix: 16) }.joined()
}

func randomKeyPair() throws -> KeyPair {
    try KeyPair(privateKey: (0..<keyLength).map { _ in UInt8.random(in: 0...255) })
}
