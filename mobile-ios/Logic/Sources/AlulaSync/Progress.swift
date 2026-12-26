import AlulaProtocol

// What to make of the progress of a session. The cases are in protocol/behavior/progress.json.

/// How many of all: the steps that are done, or what still runs.
public struct PartOf: Equatable, Sendable {
    public var part: Int
    public var all: Int
}

/// What there is to see, for the strip above the text box. Nil where there is nothing.
public struct ProgressCounts: Equatable, Sendable {
    public var plan: PartOf?
    public var agents: PartOf?
    public var tasks: PartOf?

    public var isEmpty: Bool { plan == nil && agents == nil && tasks == nil }
}

public func countProgress(_ progress: SessionProgress?) -> ProgressCounts {
    func part<Item>(_ items: [Item], _ isPart: (Item) -> Bool) -> PartOf? {
        items.isEmpty ? nil : PartOf(part: items.filter(isPart).count, all: items.count)
    }
    guard let progress else { return ProgressCounts() }
    return ProgressCounts(
        plan: part(progress.plan) { $0.state == .done },
        agents: part(progress.agents) { $0.state == .running },
        tasks: part(progress.tasks) { $0.state == .running }
    )
}

/// Seconds that something has run, or took. The clocks of the two devices may differ a little.
public func secondsOf(since: Int64, took: Int64?, now: Int64) -> Int64 {
    max(1, (took ?? now - since) / 1000)
}

/// Whether this is the page of a pull request. Nothing else that a computer calls one is opened.
public func isPullPage(_ url: String) -> Bool {
    let site = "https://github.com/"
    func isWord(_ byte: UInt8) -> Bool {
        switch byte {
        case UInt8(ascii: "a")...UInt8(ascii: "z"), UInt8(ascii: "A")...UInt8(ascii: "Z"), UInt8(ascii: "0")...UInt8(ascii: "9"),
             UInt8(ascii: "-"), UInt8(ascii: "_"): true
        default: false
        }
    }
    guard url.utf8.starts(with: site.utf8) else { return false }
    let parts: [[UInt8]] = Array(url.utf8.dropFirst(site.utf8.count))
        .split(separator: UInt8(ascii: "/"), omittingEmptySubsequences: false)
        .map { Array($0) }
    guard parts.count == 4, parts[2] == Array("pull".utf8) else { return false }
    let (owner, repo, number) = (parts[0], parts[1], parts[3])
    let isOwner = !owner.isEmpty && owner[0] != UInt8(ascii: "-") && owner.allSatisfy(isWord)
    let isRepo = !repo.isEmpty && repo != Array(".".utf8) && repo != Array("..".utf8) && repo.allSatisfy { isWord($0) || $0 == UInt8(ascii: ".") }
    let isNumber = (1...18).contains(number.count) && number[0] != UInt8(ascii: "0")
        && number.allSatisfy { (UInt8(ascii: "0")...UInt8(ascii: "9")).contains($0) }
    return isOwner && isRepo && isNumber
}
