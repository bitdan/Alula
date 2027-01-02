import AlulaProtocol
import Foundation

// What the user may choose, and what a choice means for the others.

public func mayUse(_ mode: PermissionMode, access: Access) -> Bool {
    access == .fullAuto || (access == .operate && !mode.fullAuto)
}

/// Where a new chat starts from: the session it was opened from, or nothing.
public struct NewChatStart: Equatable, Sendable {
    public var project: Project?
    public var agent: String?

    public init(project: Project? = nil, agent: String? = nil) {
        self.project = project
        self.agent = agent
    }
}

/// What a new chat will be. What is nil is as usual on the computer.
public struct NewChat: Equatable, Sendable {
    public var project: Project?
    public var agent: String
    public var model: String?
    public var effort: String?
    public var mode: String?
    public var isWorktree = false
    /// What it is about. Always done in a new worktree.
    public var issue: IssueView?
    /// The branch for the `issue`. Blank is what the computer proposed.
    public var branch = ""
    public var reuse: LocalSession?

    /// Another agent has other models and modes.
    public func with(_ agent: AgentOptions, access: Access) -> NewChat {
        // What is usual on the computer may be more than this device is allowed.
        let usual = agent.modes.first { $0.id == agent.mode && mayUse($0, access: access) }
        var next = self
        next.agent = agent.id
        next.model = agent.options.model
        next.effort = agent.options.effort
        next.mode = (usual ?? agent.modes.first { mayUse($0, access: access) })?.id
        return next
    }

    /// Keeps the effort when the other model has it too.
    public func withModel(_ id: String, _ options: StartOptions) -> NewChat {
        let models = options.agents.first { $0.id == agent }?.options.models ?? []
        let efforts = models.first { $0.id == id }?.efforts ?? []
        var next = self
        next.model = id
        next.effort = efforts.contains { $0.id == effort } ? effort : nil
        return next
    }

    /// An issue belongs to its project.
    public func withProject(_ project: Project) -> NewChat {
        var next = self
        next.project = project
        if project.path != self.project?.path {
            next.issue = nil
            next.reuse = nil
        }
        return next
    }

    public func trees(_ options: StartOptions?, _ sessions: [LocalSession]) -> [LocalSession] {
        guard let project, options?.canReuse == true, issue == nil else { return [] }
        var seen = Set<String>()
        let candidates = sessions.filter { !$0.isGone && $0.session.project?.path == project.path }
        let busy = Set(candidates.filter {
            $0.session.background || [.running, .asking, .preparing].contains($0.session.state)
        }.compactMap { $0.session.branch })
        // Activity can reorder sessions sharing a branch. Keep the selected source first.
        let selected = candidates.first { $0.key == reuse?.key }
        return ([selected].compactMap { $0 } + candidates).filter { local in
            guard let branch = local.session.branch, !branch.isEmpty, !busy.contains(branch) else { return false }
            return seen.insert(branch).inserted
        }
    }

    public func validPlace(_ trees: [LocalSession]) -> Bool {
        guard let reuse else { return true }
        return trees.contains { $0.key == reuse.key && $0.session.id == reuse.session.id && $0.session.branch == reuse.session.branch }
    }

    /// Nil without a project.
    public func start(_ text: String) -> RemoteOperation? {
        project.map {
            .sessionStart(
                project: $0.path, agent: agent, text: text, model: model, effort: effort, mode: mode, worktree: issue != nil || (isWorktree && reuse == nil),
                issue: startIssue, reuse: issue == nil ? reuse?.session.id : nil
            )
        }
    }

    private var startIssue: StartIssue? {
        let own = branch.trimmingCharacters(in: .whitespacesAndNewlines)
        return issue.map { StartIssue(mark: $0.mark, branch: own.isEmpty ? $0.branch : own) }
    }
}

public struct ChatDefaults: Codable, Sendable {
    let agent: String
    let model: String?
    let effort: String?
    let mode: String?

    public init(_ chat: NewChat) {
        agent = chat.agent
        model = chat.model
        effort = chat.effort
        mode = chat.mode
    }
}

/// Nil when no agent is installed.
public func firstChoice(_ options: StartOptions, _ start: NewChatStart, access: Access, last: ChatDefaults? = nil) -> NewChat? {
    let project = start.project ?? options.projects.first
    let installed = options.agents.filter { !$0.isMissing }
    let wanted = installed.first { $0.id == start.agent } ?? installed.first { $0.id == last?.agent }
    guard let agent = wanted ?? installed.first(where: { $0.id == options.agent }) ?? installed.first else { return nil }
    var choice = NewChat(project: project, agent: agent.id).with(agent, access: access)
    guard let last, last.agent == agent.id else { return choice }
    if let mode = agent.modes.first(where: { $0.id == last.mode && mayUse($0, access: access) }) {
        choice.mode = mode.id
    }
    if let model = agent.options.models.first(where: { $0.id == last.model }) {
        choice.model = model.id
        choice.effort = model.efforts.first { $0.id == last.effort }?.id
    }
    return choice
}

/// Whether somebody means one issue, and does not look for words. The computer decides which one.
public func namesIssue(_ typed: String) -> Bool {
    let name = typed.trimmingCharacters(in: .whitespacesAndNewlines)
    return name.hasPrefix("https://github.com/") || name.wholeMatch(of: /([^\s\/#]+\/[^\s\/#]+)?#?[1-9][0-9]*/) != nil
}

public func folderName(_ path: String) -> String {
    path.split { $0 == "/" || $0 == "\\" }.last.map(String.init) ?? path
}

public func toggleOption(_ answer: QuestionAnswer, _ option: Int, _ question: Question) -> QuestionAnswer {
    if answer.options.contains(option) {
        return QuestionAnswer(options: answer.options.filter { $0 != option }, text: answer.text)
    }
    // With one choice only, an own answer and an option exclude each other.
    guard question.multi else { return QuestionAnswer(options: [option], text: "") }
    return QuestionAnswer(options: (answer.options + [option]).sorted(), text: answer.text)
}

public func writeAnswer(_ answer: QuestionAnswer, _ text: String, _ question: Question) -> QuestionAnswer {
    QuestionAnswer(options: question.multi || isBlank(text) ? answer.options : [], text: text)
}

extension QuestionAnswer {
    public var isAnswered: Bool { !options.isEmpty || !isBlank(text) }
}

/// Quotes first, each marked the way Markdown does.
public func composeMessage(_ quotes: [String], _ text: String) -> String {
    let quoted = quotes.map { quote in
        quote.split(separator: "\n", omittingEmptySubsequences: false).map { "> \($0)" }.joined(separator: "\n")
    }
    return (quoted + [trimmed(text)]).filter { !$0.isEmpty }.joined(separator: "\n\n")
}

func isBlank(_ text: String) -> Bool {
    text.allSatisfy(\.isWhitespace)
}

func trimmed(_ text: String) -> String {
    guard let first = text.firstIndex(where: { !$0.isWhitespace }), let last = text.lastIndex(where: { !$0.isWhitespace }) else { return "" }
    return String(text[first...last])
}
