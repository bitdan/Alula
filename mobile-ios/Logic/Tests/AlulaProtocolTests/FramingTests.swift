import Testing

@testable import AlulaProtocol

struct FramingTests {
    @Test func carriesTheContentOfFiles() throws {
        #expect(try readFileSegment(writeContent([7, 8])) == .content([7, 8]))
        #expect(writeHave(2_147_483_649) == hex("030000000080000001"))
        #expect(try readFileSegment(hex("030000000080000001")) == .have(2_147_483_649))
        #expect(try readFileSegment(hex("007b7d")) == nil)
        #expect(throws: ProtocolError.emptySegment) { try readFileSegment([2]) }
        for broken in ["03", "0300000000000001", "03ffffffffffffffff"] {
            #expect(throws: ProtocolError.unknownFlag) { try readFileSegment(hex(broken)) }
        }
    }

    @Test func splitsAndJoinsAcrossCharacters() throws {
        let message = JSONValue.object(["text": .string(String(repeating: "分段😀", count: 40000))])
        let segments = try splitMessage(writeJson(message))
        #expect(segments.count > 1)
        #expect(segments.map(\.count).max() == maxSegmentContent + 1)
        let joiner = MessageJoiner(limit: appMessageLimit)
        for segment in segments.dropLast() { #expect(try joiner.add(segment) == nil) }
        #expect(try joiner.add(#require(segments.last)) == message)
    }

    @Test func joinsOneMessageAfterAnother() throws {
        let joiner = MessageJoiner(limit: 4)
        for _ in 0..<3 {
            #expect(try joiner.add([1, 0x5b, 0x31]) == nil)
            #expect(try joiner.add([0, 0x5d]) == json("[1]"))
        }
    }

    @Test func refusesWhatTheProtocolSaysToDisconnectFor() throws {
        func add(_ bytes: UInt8...) throws -> JSONValue? { try MessageJoiner(limit: 4).add(bytes) }
        #expect(throws: ProtocolError.unknownFlag) { try add(2, 0x7b) }
        #expect(throws: ProtocolError.unknownFlag) { try add() }
        #expect(throws: ProtocolError.emptySegment) { try add(1) }
        #expect(throws: ProtocolError.notJson) { try add(0, 0x7b) }
        #expect(throws: ProtocolError.notJson) { try add(0) }
        #expect(throws: ProtocolError.notJson) { try add(0, 0x22, 0xff, 0x22) }
        #expect(throws: ProtocolError.messageTooLong) { try add(1, 1, 2, 3, 4, 5) }
        let joiner = MessageJoiner(limit: 4)
        _ = try joiner.add([1, 1, 2, 3])
        #expect(throws: ProtocolError.messageTooLong) { try joiner.add([1, 4, 5]) }
    }

    @Test func sendsUpToTheLimit() throws {
        #expect(try splitMessage([UInt8](repeating: 0, count: appMessageLimit)).count == 17)
        #expect(throws: ProtocolError.messageTooLong) { try splitMessage([UInt8](repeating: 0, count: appMessageLimit + 1)) }
    }

    @Test(arguments: ["abc", #"{"a":abc}"#, "{a:1}", "[1", "01", "NaN", "[1] 2", "'a'", String(repeating: "[", count: 100_000)])
    func takesNothingButJson(text: String) {
        #expect(throws: ProtocolError.notJson) { try json(text) }
    }

    @Test(arguments: ["{}", #"[true,false,null,-1.5e+3,"\u4e2d/"]"#, " 1 "])
    func takesAnyJson(text: String) throws {
        _ = try json(text)
    }
}
