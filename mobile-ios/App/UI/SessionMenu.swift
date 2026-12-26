import AlulaConnection
import AlulaProtocol
import AlulaSync
import SwiftUI

// What can be done with a whole session, from the list, from its options and from the archive.

/// What is about to be deleted, listed or archived.
struct Doomed {
    enum Target {
        case session(key: String)
        case archived(record: String)
    }

    let target: Target
    let title: String
    let agent: String
    let hasRecord: Bool
    let hasTree: Bool
    let hasUnsent: Bool
    var hasBackground: Bool
    let canForever: Bool
}

/// Carries out what the menus offer. One for the whole screen: the row or page that asked may be gone
/// long before the computer has an answer.
@MainActor
@Observable
final class SessionActions {
    @ObservationIgnored private let queue: LogicQueue
    @ObservationIgnored private let computer: Computer
    /// The system shows a question only on top of everything, so it has to know what is open.
    var isArchiveOpen = false
    /// Goes up when the archive may have changed.
    private(set) var archiveChanges = 0
    /// Where to go next. Whoever goes there clears it.
    var opened: String?
    /// The session is about to leave the list, so nobody should look at it any more.
    var leaving: String?
    fileprivate var renaming: LocalSession?
    fileprivate var newName = ""
    fileprivate var archiving: LocalSession?
    fileprivate var doomed: Doomed?
    fileprivate var openingPull: LocalSession?
    fileprivate var removingTree: LocalSession?
    fileprivate var notice: Notice?

    init(queue: LogicQueue, computer: Computer) {
        self.queue = queue
        self.computer = computer
    }

    func choose(_ local: LocalSession, _ action: SessionAction) {
        let key = local.key
        switch action {
        case .pin, .unpin: run { [computer] in computer.setPinned(key, action == .pin, onResult: $0) }
        case .markUnread, .markSeen: run { [computer] in computer.setUnread(key, action == .markUnread, onResult: $0) }
        case .mute, .unmute: run { [computer] in computer.setMuted(key, action == .mute, onResult: $0) }
        case .rename:
            newName = local.session.title
            renaming = local
        case .fork: open { [computer] in computer.forkWhole(key, onResult: $0) }
        case .openPull: openingPull = local
        case .removeTree: removingTree = local
        case .archive:
            if local.session.background { archiving = local } else { archive(local, isWarned: false) }
        case .delete:
            let session = local.session
            doomed = Doomed(
                target: .session(key: key),
                title: session.title,
                agent: session.agent,
                hasRecord: session.record != nil,
                hasTree: session.branch != nil,
                hasUnsent: hasUnsent(key),
                hasBackground: session.background,
                canForever: session.abilities.contains(.deleteForever)
            )
        }
    }

    func restore(_ archived: ArchivedSession, opens: Bool) {
        open(opens) { [computer] in computer.restoreArchived(archived.record, onResult: $0) }
    }

    func askToDelete(_ archived: ArchivedSession) {
        let gone = computer.observed.sessions.first { $0.isGone && $0.session.record == archived.record }
        doomed = Doomed(
            target: .archived(record: archived.record),
            title: archived.title,
            agent: archived.agent,
            hasRecord: true,
            hasTree: archived.branch != nil,
            hasUnsent: gone.map { hasUnsent($0.key) } ?? false,
            hasBackground: false,
            canForever: archived.abilities.contains(.deleteForever)
        )
    }

    fileprivate func rename(_ local: LocalSession) {
        if newName == local.session.title { return }
        run { [computer, newName] in computer.renameSession(local.key, newName, onResult: $0) }
    }

    fileprivate func archive(_ local: LocalSession, isWarned: Bool) {
        let key = local.key
        leaving = key
        run(onBackground: { [self] in archiving = local }) { [computer] in computer.archiveSession(key, isWarned: isWarned, onResult: $0) }
    }

    fileprivate func delete(_ doomed: Doomed, forever: Bool) {
        switch doomed.target {
        case .session(let key):
            leaving = key
            let askAgain: @MainActor () -> Void = { [self] in
                var known = doomed
                known.hasBackground = true
                self.doomed = known
            }
            run(whenFailed: "delete_failed", onBackground: askAgain) { [computer, isWarned = doomed.hasBackground] in
                computer.deleteSession(key, forever: forever, isWarned: isWarned, onResult: $0)
            }
        case .archived(let record):
            run(whenFailed: "delete_failed") { [computer] in computer.deleteArchived(record, forever: forever, onResult: $0) }
        }
    }

    fileprivate func openPull(_ local: LocalSession) -> some View {
        OpenPullView(queue: queue, computer: computer, sessionKey: local.key)
    }

    fileprivate func removeTree(_ local: LocalSession) -> some View {
        RemoveTreeView(queue: queue, computer: computer, local: local, hasUnsent: hasUnsent(local.key)) { [self] in leaving = local.key }
    }

    private func hasUnsent(_ key: String) -> Bool {
        let observed = computer.observed
        return observed.drafts[key] != nil || observed.outbox.contains { $0.sessionKey == key && $0.state != .delivered }
    }

    /// `onBackground`: a background task has started that the user was not told about, so ask again.
    private func run(
        whenFailed: String = "error_failed",
        onBackground: (@MainActor () -> Void)? = nil,
        _ action: @escaping @LogicActor @Sendable (@escaping @LogicActor (ActionResult) -> Void) -> Void
    ) {
        Task {
            let result: ActionResult = await queue.ask(action)
            archiveChanges += 1
            if result == .refused(.backgroundRunning), let onBackground { return onBackground() }
            if let failure = result == .refused(.failed) ? Notice(id: whenFailed) : describe(result) { notice = failure }
        }
    }

    private func open(
        _ opens: Bool = true,
        _ action: @escaping @LogicActor @Sendable (@escaping @LogicActor (Answer<String>) -> Void) -> Void
    ) {
        Task {
            let answer: Answer<String> = await queue.ask(action)
            archiveChanges += 1
            switch answer {
            case .got(let key): if opens { opened = key }
            case .failed(let result): if let failure = describe(result) { notice = failure }
            }
        }
    }
}

/// The questions that some actions ask first. In the archive and below it, because only what is on top may ask.
struct SessionDialogs: ViewModifier {
    @Bindable var actions: SessionActions
    let isInArchive: Bool

    private var isOnTop: Bool { actions.isArchiveOpen == isInArchive }

    func body(content: Content) -> some View {
        let isRenaming = Binding { isOnTop && actions.renaming != nil } set: { if !$0 { actions.renaming = nil } }
        let isArchiving = Binding { isOnTop && actions.archiving != nil } set: { if !$0 { actions.archiving = nil } }
        let isDeleting = Binding { isOnTop && actions.doomed != nil } set: { if !$0 { actions.doomed = nil } }
        content
            .alert("rename_session", isPresented: isRenaming, presenting: actions.renaming) { local in
                TextField("session_name", text: $actions.newName)
                Button("save") { actions.rename(local) }
                Button("cancel", role: .cancel) {}
            } message: { _ in
                Text("rename_hint")
            }
            .alert(
                text("archive_confirm", actions.archiving?.session.title ?? ""), isPresented: isArchiving, presenting: actions.archiving
            ) { local in
                Button("archive", role: .destructive) { actions.archive(local, isWarned: true) }
                Button("cancel", role: .cancel) {}
            } message: { _ in
                Text("archive_background")
            }
            .alert(text("delete_confirm", actions.doomed?.title ?? ""), isPresented: isDeleting, presenting: actions.doomed) { doomed in
                if doomed.canForever { Button("delete_forever", role: .destructive) { actions.delete(doomed, forever: true) } }
                Button("remove_from_list", role: .destructive) { actions.delete(doomed, forever: false) }
                Button("cancel", role: .cancel) {}
            } message: { doomed in
                Text(explain(doomed))
            }
            .sheet(item: isInArchive ? .constant(nil) : $actions.openingPull) { actions.openPull($0) }
            .sheet(item: isInArchive ? .constant(nil) : $actions.removingTree) { actions.removeTree($0) }
            .notice(Binding { isOnTop ? actions.notice : nil } set: { actions.notice = $0 })
    }

    /// What is lost and what stays, like on the computer: nothing brings it back.
    private func explain(_ doomed: Doomed) -> String {
        let agent = agentName(doomed.agent)
        let what = if !doomed.hasRecord {
            text("delete_unsaved")
        } else {
            text(doomed.canForever ? "delete_forever_detail" : "delete_list_detail", agent)
        }
        let more = [doomed.hasTree ? text("delete_keeps_tree") : "", doomed.hasUnsent ? text("delete_unsent") : ""]
        return ([doomed.hasBackground ? text("delete_background") : "", what] + more).filter { !$0.isEmpty }.joined(separator: "\n\n")
    }
}

func name(of action: SessionAction) -> String {
    switch action {
    case .fork: text("fork_whole")
    case .delete: text("delete_session")
    default: text(action.rawValue)
    }
}

extension SessionAction {
    var isDangerous: Bool { self == .delete || self == .removeTree }
}

private func symbol(of action: SessionAction) -> String {
    switch action {
    case .pin: "star"
    case .unpin: "star.slash"
    case .markUnread: "envelope.badge"
    case .markSeen: "envelope.open"
    case .rename: "pencil"
    case .fork: "arrow.triangle.branch"
    case .openPull: "arrow.triangle.pull"
    case .mute: "bell.slash"
    case .unmute: "bell"
    case .archive: "archivebox"
    case .removeTree: "folder.badge.minus"
    case .delete: "trash"
    }
}

/// The items of a menu.
struct SessionMenu: View {
    let actions: [SessionAction]
    let onChoose: (SessionAction) -> Void

    var body: some View {
        ForEach(actions, id: \.self) { action in
            Button(name(of: action), systemImage: symbol(of: action), role: action.isDangerous ? .destructive : nil) { onChoose(action) }
        }
    }
}
