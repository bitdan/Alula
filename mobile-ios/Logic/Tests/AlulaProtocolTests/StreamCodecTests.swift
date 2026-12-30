import Testing
@testable import AlulaProtocol

struct StreamCodecTests {
    @Test func strictUTF8() throws {
        var reader = StreamReader(bytes: [10, 4, 0, 0xe4, 0xb8, 0xad], at: 0)
        let value = try reader.string(10)
        #expect(value == "\0中")
        #expect(throws: ProtocolError.unknownFlag) {
            var invalid = StreamReader(bytes: [10, 2, 0xc3, 0x28], at: 0)
            _ = try invalid.string(10)
        }
    }

    @Test func sharedVectors() throws {
        for sample in try JSONValue?(Examples.read("stream")).list {
            let fields = JSONValue?(sample).fields
            let frame = hex(fields["frame"].text)
            let proto = frame[1] != 2
            let compressed = frame[1] != 1
            let segments = try splitMessage(frame, contentSize: 5)
            let joiner = MessageJoiner()
            for segment in segments.dropLast() {
                #expect(try joiner.add(segment, protobufAppend: proto, zstd: compressed) == nil)
            }
            let last = try #require(segments.last)
            #expect(try joiner.add(last, protobufAppend: proto, zstd: compressed) == fields["expected"])

            func reject(_ bytes: [UInt8], p: Bool = true, z: Bool = true, limit: Int = computerMessageLimit) {
                #expect(throws: ProtocolError.unknownFlag) {
                    try MessageJoiner(limit: limit).add([0] + bytes, protobufAppend: p, zstd: z)
                }
            }
            if proto { reject(frame, p: false) }
            if compressed {
                reject(frame, z: false)
                reject(frame, limit: frame.count)
                reject(frame + frame.dropFirst(2))
            }
            reject(frame + [0])
            reject(Array(frame.dropLast()))
            reject([255, 4] + frame.dropFirst(2))
        }
    }
}
