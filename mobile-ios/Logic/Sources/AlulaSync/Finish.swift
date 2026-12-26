import AlulaProtocol

// What there is to know before a session is finished.

/// A pull request as the user wants it. `mark` is that of what was looked at.
public struct PullOrder: Equatable, Sendable {
    public var mark: String
    public var title: String
    public var body: String
    public var base: String
    public var isDraft: Bool

    public init(mark: String, title: String, body: String, base: String, isDraft: Bool) {
        self.mark = mark
        self.title = title
        self.body = body
        self.base = base
        self.isDraft = isDraft
    }
}

/// A question that comes back goes in front of what was begun.
public func joinDraft(_ question: String, _ text: String) -> String {
    isBlank(text) ? question : "\(question)\n\n\(text)"
}

/// How many questions go when the conversation goes back to before `id`.
public func questionsFrom(_ entries: [Entry], _ id: String) -> Int {
    entries.drop(while: { $0.id != id }).filter { $0.kind == .user }.count
}

public extension PullDetail {
    var hasFailed: Bool { checks.contains { $0.state == .failed } }
    var hasWishes: Bool { reviews.contains { $0.asks } }
}

/// The site that the address of a check leads to. Nil when it is not to be opened.
public func siteOf(_ url: String) -> String? {
    let scheme = "https://"
    guard url.utf8.starts(with: scheme.utf8) else { return nil }
    let rest = Array(url.utf8.dropFirst(scheme.utf8.count))
    let site = rest.prefix { $0 != UInt8(ascii: "/") }
    let isSite = !site.isEmpty && site.allSatisfy { byte in
        switch byte {
        case UInt8(ascii: "a")...UInt8(ascii: "z"), UInt8(ascii: "A")...UInt8(ascii: "Z"), UInt8(ascii: "0")...UInt8(ascii: "9"),
             UInt8(ascii: "."), UInt8(ascii: "-"): true
        default: false
        }
    }
    let isPath = rest.allSatisfy { $0 > 0x20 && $0 < 0x7F && $0 != UInt8(ascii: "@") && $0 != UInt8(ascii: "\\") }
    return isSite && isPath ? String(decoding: site, as: UTF8.self) : nil
}
