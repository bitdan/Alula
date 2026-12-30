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
    case .olderVersion: "status_update_computer"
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
    case .notPossible, .alreadyHandled, .backgroundRunning: "error_not_possible"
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
    case .stopped(let stop): Notice(id: describe(stop))
    }
}

/// The same in full, with what the computer said about it.
func fullReason(of result: ActionResult, whenMissing: String = "missing") -> String {
    if case .stopped(let stop) = result { return [describe(stop), stop.detail ?? ""].filter { !$0.isEmpty }.joined(separator: "\n\n") }
    return result == .refused(.notFound) ? text(whenMissing) : text(describe(result)?.id ?? "")
}

/// What happened, how far it got, and what to do next.
func describe(_ stop: Stop) -> String {
    let key = "stop_\(stop.why.rawValue)"
    let name = stop.name ?? ""
    switch stop.why {
    case .nothing:
        if let count = stop.count, count > 0 { return text("stop_nothing_committed", name, count) }
        return text(key, name)
    case .onDefault, .notGitHub, .badBase, .otherRepo, .isPull, .badBranch: return text(key, name)
    default: return text(key)
    }
}

private func key(of failure: SendFailure) -> String {
    switch failure {
    case .refused(let code): key(of: code)
    case .sessionGone: "missing"
    case .tooLong: "error_too_long"
    case .imageRefused: "error_image_refused"
    case .storage: "error_outbox_storage"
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

/// Which way an address leads, and what is special about it.
func describe(_ known: KnownAddress, isInUse: Bool) -> String {
    let kind = known.isTailscale ? "Tailscale" : text("address_lan")
    let origin = known.source == .user ? text("address_by_hand", kind) : kind
    return isInUse ? text("address_in_use", origin) : origin
}

func describe(_ verdict: Verdict, _ status: LinkStatus) -> String {
    verdict == .turnedDown ? describe(status) : text("verdict_\(verdict.rawValue)")
}

func describe(_ result: ProbeResult) -> String {
    result.outcome == .works ? text("probe_works", result.took) : text("probe_\(result.outcome.rawValue)")
}

/// What to do next. Nil when there is nothing to do about this address.
func advice(for outcome: ProbeOutcome, _ known: KnownAddress, isLast: Bool) -> String? {
    let port = portOf(known.address)
    switch outcome {
    case .works, .noNetwork: return nil
    case .silent:
        let range = known.address.hasPrefix("[") ? "fd7a:115c:a1e0::/48" : "100.64.0.0/10"
        return known.isTailscale ? text("advice_silent_tailscale", range) : text("advice_silent_lan")
    case .refused: return text("advice_refused", port)
    case .dropped: return known.isTailscale ? text("advice_dropped_tailscale", port) : text("advice_dropped_lan")
    case .stranger: return text(isLast ? "advice_stranger_last" : "advice_stranger")
    }
}

func describe(_ problem: AddressProblem) -> String {
    text("address_\(problem.rawValue)")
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
    return local.session.unread ? text("unread") : describeAgo(local.session.touched, now: now)
}

/// Empty when `time` is not known.
func describeAgo(_ time: Int64, now: Date) -> String {
    switch timeAgo(time, now: Int64(now.timeIntervalSince1970 * 1000)) {
    case .unknown: return ""
    case .now: return text("ago_now")
    case .minutes(let count): return text("ago_minutes", count)
    case .hours(let count): return text("ago_hours", count)
    case .days(let count): return text("ago_days", count)
    case .earlier: return Date(timeIntervalSince1970: Double(time) / 1000).formatted(date: .numeric, time: .omitted)
    }
}

func describeTook(_ seconds: Int64) -> String {
    seconds < 60 ? text("took_seconds", seconds) : text("took_minutes", seconds / 60, seconds % 60)
}

/// How long something has been running, or ran.
func describeElapsed(_ seconds: Int64) -> String {
    if seconds < 60 { return text("elapsed_seconds", seconds) }
    if seconds < 3600 { return text("elapsed_minutes", seconds / 60, seconds % 60) }
    return text("elapsed_hours", seconds / 3600, seconds % 3600 / 60)
}

/// Without a `state` while the computer has not found out.
func describe(_ state: PullState?) -> String {
    text("pull_\(state?.rawValue ?? "unknown")")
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
