import Foundation
import libzstd

struct StreamReader {
    let bytes: [UInt8]
    var at: Int

    mutating func byte() throws(ProtocolError) -> UInt8 {
        guard at < bytes.count else { throw .unknownFlag }
        defer { at += 1 }
        return bytes[at]
    }

    mutating func integer(_ tag: UInt8) throws(ProtocolError) -> Int64 {
        guard try byte() == tag else { throw .unknownFlag }
        var value: Int64 = 0
        for shift in stride(from: 0, through: 49, by: 7) {
            let b = try byte()
            if shift == 49 && b > 15 || shift != 0 && b == 0 { throw .unknownFlag }
            value |= Int64(b & 127) << shift
            if b < 128 { return value }
        }
        throw .unknownFlag
    }

    mutating func string(_ tag: UInt8) throws(ProtocolError) -> String {
        let length = try integer(tag)
        guard length <= Int64(bytes.count - at) else { throw .unknownFlag }
        let start = at
        at += Int(length)
        guard let value = String(bytes: bytes[start..<at], encoding: .utf8) else { throw .unknownFlag }
        return value
    }

    mutating func read() throws(ProtocolError) -> JSONValue {
        let delta = try TextAppend(&self)
        guard at == bytes.count else { throw .unknownFlag }
        let append = JSONValue.object([
            "id": .string(delta.id), "base": .number(Double(delta.base)),
            "rev": .number(Double(delta.entryRev)), "text": .string(delta.text)
        ])
        return .object([
            "t": .string("event"), "event": .string("entries"),
            "data": .object([
                "session": .string(delta.session), "gen": .string(delta.gen), "rev": .number(Double(delta.rev)),
                "reset": .bool(false), "entries": .array([]), "append": .array([append])
            ])
        ])
    }
}

private func inflateFrame(_ bytes: [UInt8], limit: Int) throws(ProtocolError) -> [UInt8] {
    guard bytes.count >= 8, bytes[2..<6].elementsEqual([0x28, 0xb5, 0x2f, 0xfd]), bytes[6] & 3 == 0 else { throw .unknownFlag }
    let result: [UInt8]? = bytes.withUnsafeBytes { input in
        let src = input.baseAddress!.advanced(by: 2)
        let size = input.count - 2
        let length = ZSTD_getFrameContentSize(src, size)
        guard length > 0, length <= UInt64(limit), ZSTD_findFrameCompressedSize(src, size) == size else { return nil }
        var output = [UInt8](repeating: 0, count: Int(length))
        let written = output.withUnsafeMutableBytes { ZSTD_decompress($0.baseAddress, $0.count, src, size) }
        guard ZSTD_isError(written) == 0, written == Int(length) else { return nil }
        return output
    }
    guard let result else { throw .unknownFlag }
    return result
}

func decodeFrame(_ bytes: [UInt8], limit: Int, protobufAppend: Bool, zstd: Bool) throws(ProtocolError) -> JSONValue {
    guard bytes.first == 255 else { return try parseJson(bytes) }
    guard bytes.count >= 2 else { throw .unknownFlag }
    let flags = bytes[1]
    guard (1...3).contains(flags), flags == 2 || protobufAppend, flags == 1 || zstd else { throw .unknownFlag }
    let raw = flags == 1 ? bytes : try inflateFrame(bytes, limit: min(limit, computerMessageLimit))
    if flags == 2 {
        let value = try parseJson(raw)
        if raw.count > maxSegmentContent && Optional(value).fields["t"].text == "batch" { throw .unknownFlag }
        return value
    }
    var reader = StreamReader(bytes: raw, at: flags == 1 ? 2 : 0)
    return try reader.read()
}
