import AlulaSync
import SwiftUI

/// The sessions and one conversation, next to each other or one at a time.
struct ShellView: View {
    let queue: LogicQueue
    let paired: PairedComputers
    let state: PairedState
    let selected: PairedComputer
    let onAddComputer: () -> Void
    @State private var sessionKey: String?
    @State private var column: NavigationSplitViewColumn
    @State private var isSettingsOpen = false
    @State private var newChat: NewChatRequest?
    /// Where the user was reading, by session. Nothing is kept for those that follow the end.
    @State private var anchors: [String: String] = [:]

    init(queue: LogicQueue, paired: PairedComputers, state: PairedState, selected: PairedComputer, onAddComputer: @escaping () -> Void) {
        self.queue = queue
        self.paired = paired
        self.state = state
        self.selected = selected
        self.onAddComputer = onAddComputer
        let last = state.lastSessions[selected.id].flatMap { key in selected.computer.observed.sessions.contains { $0.key == key } ? key : nil }
        _sessionKey = State(initialValue: last)
        _column = State(initialValue: last == nil ? .sidebar : .detail)
    }

    var body: some View {
        NavigationSplitView(preferredCompactColumn: $column) {
            SessionListView(queue: queue, selected: selected, sessionKey: $sessionKey) {
                isSettingsOpen = true
            } onNewChat: {
                newChat = NewChatRequest(start: $0)
            }
                .navigationSplitViewColumnWidth(min: 220, ideal: 320, max: 340)
        } detail: {
            if let sessionKey {
                ChatView(queue: queue, computer: selected.computer, sessionKey: sessionKey, anchor: $anchors[sessionKey]) {
                    open($0)
                } onNewChat: {
                    newChat = NewChatRequest(start: $0)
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
        .onChange(of: sessionKey) {
            guard let sessionKey else { return }
            queue.post { [paired, selected] in paired.rememberSession(selected.id, sessionKey) }
        }
        .sheet(item: $newChat) { request in
            NewChatView(queue: queue, computer: selected.computer, start: request.start) { open($0) }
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
        let observed = selected.computer.observed
        return Shown(key: sessionKey, isKnown: sessionKey.map { key in observed.conversations[key] != nil || observed.sessions.contains { $0.key == key } } ?? false)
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

    var body: some View {
        let status = computer.observed.status
        if status != .online {
            let canRetry = status != .connecting && status != .reconnecting && status != .revoked
            HStack {
                Text(describe(status)).font(.footnote).foregroundStyle(canRetry ? Color.appText : .appMuted)
                Spacer()
                if canRetry { Button("retry") { queue.post { computer.retryNow() } }.font(.footnote.weight(.semibold)) }
            }
            .padding(.horizontal, 16)
            .frame(minHeight: 40)
            .background(Color.appCard)
            .overlay(alignment: .bottom) { Divider() }
            .accessibilityElement(children: .contain)
        }
    }
}
