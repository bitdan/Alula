import AlulaProtocol

let previewStart: Int64 = 32 * 1024

func isPreviewPhoto(_ name: String) -> Bool {
    let lower = name.lowercased()
    return lower.hasSuffix(".jpg") || lower.hasSuffix(".jpeg")
}

/// A private prefix for display only. Double the input between attempts, up to 2 MiB.
public struct PartialPhoto: Equatable, Sendable {
    public let path: String
    public let count: Int
}

extension TransferRecord {
    public var partialPhoto: PartialPhoto? {
        guard !item.asFile, let part, state == .moving || state == .waiting,
              case .file(_, let size, _) = item.content else { return nil }
        let available = min(size, item.have)
        guard available >= previewStart else { return nil }
        var count = Int(previewStart)
        while count < 2 * 1024 * 1024 && Int64(count * 2) <= available { count *= 2 }
        return PartialPhoto(path: part, count: count)
    }
}
