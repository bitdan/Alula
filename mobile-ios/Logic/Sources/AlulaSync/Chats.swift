import AlulaProtocol

// What the list of chats and the overview show, from what the sessions say. Nothing of it is kept.

/// `key` is the path of the project, or the name of the folder when the computer is too old to say more.
/// There is always at least one session in it.
public struct ProjectGroup: Equatable, Sendable, Identifiable {
    public let key: String
    public let name: String
    public private(set) var sessions: [LocalSession]
    /// How many wait for the user.
    public private(set) var asking: Int
    /// The one that matters most now: its line stands for the project.
    public private(set) var top: LocalSession
    public private(set) var at: Int64

    public var id: String { key }

    fileprivate init(key: String, name: String, first: LocalSession) {
        self.key = key
        self.name = name
        sessions = [first]
        asking = first.session.needsUser ? 1 : 0
        top = first
        at = first.session.placedAt
    }

    fileprivate mutating func add(_ local: LocalSession) {
        sessions.append(local)
        if local.session.needsUser { asking += 1 }
        if urgency(of: local.session) < urgency(of: top.session) { top = local }
        at = max(at, local.session.placedAt)
    }
}

public struct SessionGroups: Equatable, Sendable {
    public var pinned: [LocalSession] = []
    public var projects: [ProjectGroup] = []
}

/// What is pinned is listed apart and only there. The projects used last come first, and so do the sessions in them.
public func groupSessions(_ sessions: [LocalSession]) -> SessionGroups {
    var groups = SessionGroups()
    for local in latestFirst(sessions) {
        let session = local.session
        if session.pinned {
            groups.pinned.append(local)
            continue
        }
        let key = session.project?.path ?? session.folder
        if let index = groups.projects.firstIndex(where: { $0.key == key }) {
            groups.projects[index].add(local)
        } else {
            groups.projects.append(ProjectGroup(key: key, name: session.project?.name ?? session.folder, first: local))
        }
    }
    return groups
}

/// The number of those that wait is what the badge says.
public struct Overview: Equatable, Sendable {
    public var waiting: [LocalSession] = []
    public var running: [LocalSession] = []
    public var finished: [LocalSession] = []

    public init(_ sessions: [LocalSession]) {
        // On the computer nothing is left to do something with.
        for local in latestFirst(sessions) where !local.isGone {
            let session = local.session
            if session.needsUser {
                waiting.append(local)
            } else if session.state == .running || session.state == .preparing {
                running.append(local)
            } else if session.state == .failed || session.isUnseen {
                finished.append(local)
            }
        }
    }
}

public extension Session {
    var needsUser: Bool { state == .asking || !cards.isEmpty }

    /// While it answers, a session stays where it was when it began, or the list would never be still.
    var placedAt: Int64 { state == .running ? since ?? touched : touched }
}

/// One line about a session for lists. Every text is from the conversation, and only ever text.
public enum ChatProgress: Equatable, Sendable {
    /// It waits for an answer to this.
    case asking(String)
    case step(Int64, of: Int64, text: String)
    /// How the last answer or error begins.
    case said(String)
    /// There is only the state to tell.
    case state

    public init(_ session: Session) {
        guard let brief = session.brief else {
            self = .state
            return
        }
        switch session.state {
        case .asking: self = .asking(brief.text)
        case .running:
            if let step = brief.step, let steps = brief.steps { self = .step(step, of: steps, text: brief.text) } else { self = .state }
        case .preparing: self = .state
        case .done, .failed, .idle: self = .said(brief.text)
        }
    }
}

/// Unlike on Android, sorting does not promise to keep the order of what is equal.
private func latestFirst(_ sessions: [LocalSession]) -> [LocalSession] {
    sessions.enumerated().sorted {
        ($1.element.session.placedAt, $0.offset) < ($0.element.session.placedAt, $1.offset)
    }.map(\.element)
}

private func urgency(of session: Session) -> Int {
    if session.needsUser { return 0 }
    switch session.state {
    case .failed: return 1
    case .preparing: return 2
    case .running: return 3
    default: return session.isUnseen ? 4 : 5
    }
}
