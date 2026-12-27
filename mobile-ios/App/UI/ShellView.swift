import AlulaNotify
import AlulaSync
import SwiftUI

/// The sessions and one conversation, next to each other or one at a time.
struct ShellView: View {
    let queue: LogicQueue
    let paired: PairedComputers
    let state: PairedState
    let selected: PairedComputer
    /// Hears what the user sees.
    let onLook: @MainActor (InView) -> Void
    let onTransfer: () -> Void
    let onAddComputer: () -> Void
    @Environment(\.horizontalSizeClass) private var width
    @State private var sessionKey: String?
    @State private var subscribedSession: String?
    @State private var column: NavigationSplitViewColumn
    @State private var isSettingsOpen = false
    @State private var isDiagnosing = false
    @State private var newChat: NewChatRequest?
    @State private var actions: SessionActions
    /// Where the user was reading, by session. Nothing is kept for those that follow the end.
    @State private var anchors: [String: String] = [:]

    init(queue: LogicQueue, paired: PairedComputers, state: PairedState, selected: PairedComputer, onLook: @escaping @MainActor (InView) -> Void, onTransfer: @escaping () -> Void, onAddComputer: @escaping () -> Void) {
        self.queue = queue
        self.paired = paired
        self.state = state
        self.selected = selected
        self.onLook = onLook
        self.onTransfer = onTransfer
        self.onAddComputer = onAddComputer
        let last = state.lastSessions[selected.id].flatMap { key in selected.computer.observed.sessions.contains { $0.key == key } ? key : nil }
        _actions = State(initialValue: SessionActions(queue: queue, computer: selected.computer))
        _sessionKey = State(initialValue: last)
        _column = State(initialValue: last == nil ? .sidebar : .detail)
    }

    var body: some View {
        NavigationSplitView(preferredCompactColumn: $column) {
            SessionListView(
                queue: queue,
                selected: selected,
                sessionKey: $sessionKey,
                keyInView: width == .compact ? nil : sessionKey,
                onSettings: { isSettingsOpen = true },
                onNewChat: { newChat = NewChatRequest(start: $0) },
                onDiagnose: { isDiagnosing = true },
                onTransfer: onTransfer,
                actions: actions
            )
                .navigationSplitViewColumnWidth(min: 220, ideal: 320, max: 340)
        } detail: {
            if let sessionKey {
                ChatView(queue: queue, computer: selected.computer, sessionKey: sessionKey, anchor: $anchors[sessionKey]) {
                    open($0)
                } onNewChat: {
                    newChat = NewChatRequest(start: $0)
                } onDiagnose: {
                    isDiagnosing = true
                } onAction: {
                    actions.choose($0, $1)
                }
                    // Everything in there belongs to one session.
                    .id(sessionKey)
            } else {
                Text("choose_session").foregroundStyle(Color.appMuted)
            }
        }
        // A session that never started leaves nothing behind when it goes, so there is only the list to go back to.
        .onChange(of: shown) { old, new in
            if old.key == new.key && old.isKnown && !new.isKnown {
                sessionKey = nil
                column = .sidebar
            }
        }
        .onChange(of: actions.opened) {
            guard let key = actions.opened else { return }
            actions.opened = nil
            actions.isArchiveOpen = false
            open(key)
        }
        .onChange(of: actions.leaving) {
            guard let key = actions.leaving else { return }
            actions.leaving = nil
            if key == sessionKey {
                sessionKey = nil
                column = .sidebar
            }
        }
        .onChange(of: sessionKey) { _, key in
            subscribe(to: key)
            if let key { queue.post { [paired, selected] in paired.rememberSession(selected.id, key) } }
        }
        .onAppear { subscribe(to: sessionKey) }
        .onDisappear { subscribe(to: nil) }
        .onChange(of: inView, initial: true) { onLook(inView) }
        // Another computer comes with a new view, which starts at its last session.
        .onChange(of: state.isOpening, initial: true) {
            guard state.isOpening else { return }
            isSettingsOpen = false
            isDiagnosing = false
            actions.isArchiveOpen = false
            newChat = nil
            if let key = state.lastSessions[selected.id], isKnown(key) { open(key) } else { column = .sidebar }
            queue.post { [paired] in paired.sessionOpened() }
        }
        // Like the text, the pictures go with the sheet.
        .sheet(item: $newChat, onDismiss: { queue.post { [selected] in selected.computer.deleteDraft(newChatKey) } }) { request in
            NewChatView(queue: queue, computer: selected.computer, start: request.start) { open($0) }
        }
        .modifier(SessionDialogs(actions: actions, isInArchive: false))
        .sheet(isPresented: $actions.isArchiveOpen) {
            NavigationStack {
                ArchiveView(queue: queue, computer: selected.computer, actions: actions)
                    .toolbar { ToolbarItem(placement: .confirmationAction) { Button("close") { actions.isArchiveOpen = false } } }
            }
            .modifier(SessionDialogs(actions: actions, isInArchive: true))
        }
        .sheet(isPresented: $isDiagnosing) {
            NavigationStack {
                DiagnosisView(queue: queue, paired: paired, id: selected.id)
                    .toolbar { ToolbarItem(placement: .confirmationAction) { Button("close") { isDiagnosing = false } } }
            }
        }
        .sheet(isPresented: $isSettingsOpen) {
            SettingsView(queue: queue, paired: paired, selectedId: selected.id) {
                isSettingsOpen = false
                onAddComputer()
            }
        }
    }

    private struct Shown: Equatable {
        let key: String?
        let isKnown: Bool
    }

    private var shown: Shown {
        Shown(key: sessionKey, isKnown: sessionKey.map(isKnown) ?? false)
    }

    private func isKnown(_ key: String) -> Bool {
        let observed = selected.computer.observed
        return observed.conversations[key] != nil || observed.sessions.contains { $0.key == key }
    }

    // The split view can recreate its detail during navigation. The selection owns the subscription.
    private func subscribe(to key: String?) {
        let previous = subscribedSession
        guard previous != key else { return }
        subscribedSession = key
        queue.post { [computer = selected.computer] in
            if let previous { computer.closeSession(previous) }
            if let key { computer.openSession(key) }
        }
    }

    /// Next to each other, the list says it all. The user may have hidden it there, which the system does not tell.
    private var inView: InView {
        guard width == .compact, column == .detail, let sessionKey else { return .everything }
        return .only(SessionPlace(computer: selected.id, session: sessionKey))
    }

    private func open(_ key: String) {
        sessionKey = key
        column = .detail
    }
}

/// Says why the computer is not connected. Nothing at all while it is.
struct StatusBanner: View {
    let queue: LogicQueue
    let computer: Computer
    let onDiagnose: () -> Void

    var body: some View {
        let status = computer.observed.status
        if status != .online {
            let canRetry = status != .connecting && status != .reconnecting && status != .revoked
            // Where the way to the computer may be the problem. The others already say what is wrong.
            let canDiagnose = canRetry && status != .replaced && status != .updateApp && status != .updateComputer
            let words = Text(describe(status)).font(.footnote).foregroundStyle(canRetry ? Color.appText : .appMuted)
            let buttons = HStack(spacing: 20) {
                if canDiagnose { Button("diagnose", action: onDiagnose) }
                if canRetry { Button("retry") { queue.post { computer.retryNow() } } }
            }
            .font(.footnote.weight(.semibold))
            .fixedSize()
            // The buttons go below what is too long to stand next to them.
            ViewThatFits(in: .horizontal) {
                HStack {
                    words.fixedSize()
                    Spacer()
                    buttons
                }
                VStack(alignment: .leading, spacing: 8) {
                    words
                    buttons.frame(maxWidth: .infinity, alignment: .trailing)
                }
            }
            .padding(.vertical, 8)
            .padding(.horizontal, 16)
            .frame(minHeight: 40)
            .background(Color.appCard)
            .overlay(alignment: .bottom) { Divider() }
            .accessibilityElement(children: .contain)
        }
    }
}
