import AlulaProtocol
import Foundation

// What the lists show, and in which order. How it looks is up to the interface.

/// One thing in a conversation. `id` stays the same while it changes.
public enum Row: Equatable, Sendable, Identifiable {
    /// `isLive`: the agent is still writing it.
    case said(Entry, isLive: Bool)
    case outgoing(OutgoingMessage)
    case asked(Card)
    /// The agent is busy. `since` is nil when unknown.
    case working(since: Int64?)
    /// The computer still makes the worktree; the agent starts after that.
    case preparing

    public var id: String {
        switch self {
        case .said(let entry, _): entry.id
        case .outgoing(let message): "outgoing/\(message.id)"
        case .asked(let card): "card/\(card.id)"
        case .working: "working"
        case .preparing: "preparing"
        }
    }
}

/// The conversation, then what this device is still sending, then what waits for the user.
public func buildRows(_ entries: [Entry], outgoing: [OutgoingMessage], session: Session?) -> [Row] {
    let isWorking = session?.state == .running || session?.state == .asking
    var rows: [Row] = []
    for (index, entry) in entries.enumerated() {
        // An empty note only separates. It may still carry what the turn took.
        if entry.kind == .note && entry.text.isEmpty && entry.took == nil && entry.tokens == nil && entry.ended == nil { continue }
        let isLast = index == entries.count - 1
        rows.append(.said(entry, isLive: isWorking && isLast && entry.kind == .agent && entry.took == nil && entry.ended == nil))
    }
    // For a moment there may be both.
    let arrived = Set(entries.compactMap(\.sent))
    rows += outgoing.filter { !arrived.contains($0.id) }.map(Row.outgoing)
    guard let session else { return rows }
    rows += session.cards.map(Row.asked)
    if session.state == .running && session.cards.isEmpty { rows.append(.working(since: session.since)) }
    if session.state == .preparing { rows.append(.preparing) }
    return rows
}

/// `key` is the path of the project, or the name of the folder when the computer is too old to say more.
public struct ProjectGroup: Equatable, Sendable, Identifiable {
    public var key: String
    public var name: String
    public var sessions: [LocalSession]

    public var id: String { key }
}

public struct SessionGroups: Equatable, Sendable {
    public var waiting: [LocalSession] = []
    public var pinned: [LocalSession] = []
    public var projects: [ProjectGroup] = []
}

/// What waits for the user is listed apart and only there, then what is pinned, also only there. The
/// projects used last come first, and so do the sessions in them.
public func groupSessions(_ sessions: [LocalSession]) -> SessionGroups {
    var groups = SessionGroups()
    // Unlike on Android, sorting does not promise to keep the order of what is equal.
    let sorted = sessions.enumerated().sorted {
        ($1.element.session.touched, $0.offset) < ($0.element.session.touched, $1.offset)
    }
    for (_, local) in sorted {
        let session = local.session
        if session.state == .asking || !session.cards.isEmpty {
            groups.waiting.append(local)
            continue
        }
        if session.pinned {
            groups.pinned.append(local)
            continue
        }
        let key = session.project?.path ?? session.folder
        if let index = groups.projects.firstIndex(where: { $0.key == key }) {
            groups.projects[index].sessions.append(local)
        } else {
            groups.projects.append(ProjectGroup(key: key, name: session.project?.name ?? session.folder, sessions: [local]))
        }
    }
    return groups
}

/// Whether every word of `query` is somewhere in what the list says about the session.
public func matches(_ session: Session, _ query: String) -> Bool {
    matches(query, session.title, session.folder, session.project?.name ?? "", session.branch ?? "")
}

/// Whether every word of `query` is somewhere in `texts`.
public func matches(_ query: String, _ texts: String...) -> Bool {
    let all = texts.joined(separator: "\n").lowercased()
    return query.lowercased().split { " \t\n\u{3000}".contains($0) }.allSatisfy { all.contains($0) }
}

public extension Session {
    /// Listed even when its project is folded: something happens in it, or the user has not seen what did.
    var isActive: Bool { state != .idle || unread }

    /// Something to look at: the agent is done, or the user wants to come back to it.
    var isUnseen: Bool { state == .done || unread }

    /// Nil when the computer does not say, or says something that contradicts `fullAuto`: it also reports
    /// full auto when it is not sure, and that must not be hidden behind a harmless name.
    var modeName: String? {
        modes.first { $0.id == mode }.flatMap { $0.fullAuto == fullAuto ? $0.name : nil }
    }
}

/// What the menu of a session offers. The raw value is its name in the shared tests.
public enum SessionAction: String, Sendable {
    case pin
    case unpin
    case markUnread = "mark_unread"
    case markSeen = "mark_seen"
    case rename
    case fork
    case openPull = "open_pull"
    case mute
    case unmute
    case archive
    case removeTree = "remove_tree"
    case delete
}

/// In the order of the menu. `isInView`: marked unread, it would be seen again at once.
public func actionsFor(_ session: Session, access: Access, isInView: Bool = false) -> [SessionAction] {
    let abilities = access == .read ? [] : session.abilities
    var actions: [SessionAction] = []
    if abilities.contains(.pin) { actions.append(session.pinned ? .unpin : .pin) }
    if abilities.contains(.unread) {
        if session.isUnseen { actions.append(.markSeen) } else if !isInView { actions.append(.markUnread) }
    }
    if abilities.contains(.rename) { actions.append(.rename) }
    if abilities.contains(.forkAll) { actions.append(.fork) }
    if abilities.contains(.openPull) { actions.append(.openPull) }
    // Only for this device, which may always do that.
    actions.append(session.muted ? .unmute : .mute)
    if abilities.contains(.archive) { actions.append(.archive) }
    if abilities.contains(.removeTree) { actions.append(.removeTree) }
    if abilities.contains(.delete) { actions.append(.delete) }
    return actions
}

/// The answers of the turn that ends with `id`. Nil when its beginning is not here yet: half an answer is worse than none.
public func answers(of id: String, in entries: [Entry]) -> [Entry]? {
    guard let last = entries.firstIndex(where: { $0.id == id }) else { return nil }
    let turn = entries[...last]
    let asked = turn.lastIndex { $0.kind == .user }
    if asked == nil && turn[0].at > 0 { return nil }
    return turn[(asked.map { $0 + 1 } ?? 0)...].filter { $0.kind == .agent && !isBlank($0.text) }
}

/// The answers that a session can be forked after.
public func forkable(_ entries: [Entry], _ scope: ForkScope) -> Set<String> {
    switch scope {
    case .nowhere: return []
    case .any: return Set(entries.filter { $0.ended != nil }.map(\.id))
    case .last:
        guard let last = entries.last(where: { $0.ended != nil || $0.kind == .user }), last.ended != nil else { return [] }
        return [last.id]
    }
}

public enum Ago: Equatable, Sendable {
    case unknown
    case now
    case minutes(Int64)
    case hours(Int64)
    case days(Int64)
    /// Longer than a week: better shown as a date.
    case earlier
}

/// Both in Unix milliseconds; 0 is the computer's way to say that nothing happened yet.
public func timeAgo(_ time: Int64, now: Int64) -> Ago {
    if time <= 0 { return .unknown }
    let minutes = (now - time) / 60000
    if minutes < 1 { return .now }
    if minutes < 60 { return .minutes(minutes) }
    if minutes < 24 * 60 { return .hours(minutes / 60) }
    if minutes < 7 * 24 * 60 { return .days(minutes / (24 * 60)) }
    return .earlier
}

/// Such as `18.2k`.
public func formatCount(_ count: Int64) -> String {
    if count < 1000 { return String(count) }
    // 999 950 and more would round to 1000.0k.
    return count < 999_950 ? tenths(count, 1000) + "k" : tenths(count, 1_000_000) + "M"
}

private func tenths(_ count: Int64, _ unit: Int64) -> String {
    let rounded = (count * 10 + unit / 2) / unit
    return "\(rounded / 10).\(rounded % 10)"
}

/// Long text in pieces a list can show one by one; in one piece it would freeze the screen.
public func splitIntoChunks(_ text: String, size: Int = 3000) -> [String] {
    var chunks: [String] = []
    var rest = text[...]
    while !rest.isEmpty {
        guard let limit = rest.index(rest.startIndex, offsetBy: size, limitedBy: rest.endIndex), limit < rest.endIndex else {
            chunks.append(String(rest))
            break
        }
        let furthest = rest.index(limit, offsetBy: size, limitedBy: rest.endIndex) ?? rest.endIndex
        let newline = rest[limit..<furthest].firstIndex(of: "\n")
        let end = newline ?? limit
        chunks.append(String(rest[..<end]))
        rest = rest[end...]
        if newline != nil { rest = rest.dropFirst() }
    }
    return chunks
}
