import AlulaConnection
import AlulaProtocol
import AlulaSync
import Foundation

// Which words stand for what. All functions give keys of Localizable.xcstrings or finished texts.

func text(_ key: String, _ arguments: any CVarArg...) -> String {
    if key.isEmpty { return "" }
    let format = Bundle.main.localizedString(forKey: key, value: nil, table: nil)
    return arguments.isEmpty ? format : String(format: format, locale: .current, arguments: arguments)
}

func describe(_ status: LinkStatus) -> String {
    text("status_\(status.rawValue)")
}

func key(of error: PairingLinkError) -> String {
    switch error {
    case .notALink: "link_not_a_link"
    case .newerVersion: "link_newer_version"
    case .damaged: "link_damaged"
    }
}

private func key(of code: ErrorCode) -> String {
    switch code {
    case .badRequest: "error_bad_request"
    case .unknownOp, .unsupportedVersion: "error_unknown_op"
    case .notPaired: "error_not_paired"
    case .forbidden: "error_forbidden"
    case .notFound: "missing"
    case .notPossible, .alreadyHandled: "error_not_possible"
    case .needsComputer: "error_needs_computer"
    case .imageMissing: "error_image_missing"
    case .pairFailed, .failed: "error_failed"
    }
}

/// Nil when there is nothing to say.
func describe(_ result: ActionResult) -> Notice? {
    switch result {
    case .done: nil
    case .offline: Notice(id: "error_offline")
    case .lost: Notice(id: "error_lost")
    case .refused(let code): Notice(id: key(of: code))
    }
}

private func key(of failure: SendFailure) -> String {
    switch failure {
    case .refused(let code): key(of: code)
    case .sessionGone: "missing"
    case .tooLong: "error_too_long"
    case .imageRefused: "error_image_refused"
    case .imageLost: "error_image_lost"
    }
}

/// Whether a message arrived, and why not.
func describe(_ message: OutgoingMessage, isOnline: Bool) -> String {
    let state = switch message.state {
    case .waiting: isOnline ? "message_sending" : "message_waiting"
    case .sent: "message_sending"
    case .delivered: "message_delivered"
    case .failed: "message_not_sent"
    case .unsure: "message_unsure"
    }
    let why = message.state == .unsure ? "unsure_hint" : message.failure.map(key(of:))
    return [state, why].compactMap { $0 }.map { text($0) }.joined(separator: " · ")
}

func title(of card: CardContent) -> String {
    switch card {
    case .command: text("card_command")
    case .files: text("card_files")
    case .permissions: text("card_permissions")
    case .tool: text("card_tool")
    case .delegation: text("card_delegation")
    case .setup: text("card_setup")
    case .plan: text("plan")
    case .questions: text("card_question")
    case .computer: text("card_computer")
    }
}

/// What a session is doing, or when it last did something.
func describe(_ local: LocalSession, now: Date) -> String {
    if local.isGone { return text("gone") }
    switch local.session.state {
    case .asking: return text("waiting_for_you")
    case .failed: return text("state_failed")
    case .preparing: return text("state_preparing")
    case .running: return text("state_running")
    case .done: return text("state_done")
    case .idle: break
    }
    switch timeAgo(local.session.touched, now: Int64(now.timeIntervalSince1970 * 1000)) {
    case .unknown: return ""
    case .now: return text("ago_now")
    case .minutes(let count): return text("ago_minutes", count)
    case .hours(let count): return text("ago_hours", count)
    case .days(let count): return text("ago_days", count)
    case .earlier: return Date(timeIntervalSince1970: Double(local.session.touched) / 1000).formatted(date: .numeric, time: .omitted)
    }
}

func describeTook(_ seconds: Int64) -> String {
    seconds < 60 ? text("took_seconds", seconds) : text("took_minutes", seconds / 60, seconds % 60)
}

func describe(_ tokens: Tokens) -> String {
    text("tokens", formatCount(tokens.input), formatCount(tokens.output))
}

/// An agent this version does not know keeps the name the computer uses.
func agentName(_ agent: String) -> String {
    switch agent {
    case "claude": "Claude"
    case "codex": "Codex"
    case "antigravity": "Antigravity"
    default: agent
    }
}

/// Under its project only a folder inside it is worth a word.
func place(of session: Session, isInProject: Bool = false) -> String {
    let isKnown = isInProject && session.folder == session.project?.name ?? session.folder
    return [agentName(session.agent), isKnown ? "" : session.folder, session.branch ?? ""].filter { !$0.isEmpty }.joined(separator: " · ")
}
