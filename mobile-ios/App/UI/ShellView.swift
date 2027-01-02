import AlulaNotify
import AlulaProtocol
import AlulaSync
import SwiftUI

private enum ShellTab: CaseIterable, Identifiable {
    case chats, overview, settings

    var id: Self { self }

    var title: LocalizedStringKey {
        switch self {
        case .chats: "chats"
        case .overview: "overview"
        case .settings: "settings"
        }
    }

    var symbol: String {
        switch self {
        case .chats: "bubble.left.and.bubble.right"
        case .overview: "waveform.path.ecg"
        case .settings: "gearshape"
        }
    }
}

/// The lists and one chat, next to each other or one at a time.
struct ShellView: View {
    let queue: LogicQueue
    let paired: PairedComputers
    let state: PairedState
    let selected: PairedComputer
    /// Goes to the chat with this computer, where something was just sent to.
    @Binding var sharedWith: String?
    /// Hears what the user sees.
    let onLook: @MainActor (InView) -> Void
    let onAddComputer: () -> Void
    @Environment(\.horizontalSizeClass) private var width
    @State private var tab = ShellTab.chats
    private enum ChatPage: Hashable {
        case project(ProjectPlace)
        case archive(computer: String, projectKey: String?)
        case preview(computer: String, record: String, title: String, agent: String)

        var computer: String {
            switch self {
            case .project(let place): place.computer
            case .archive(let id, _), .preview(let id, _, _, _): id
            }
        }
    }
    @State private var pages: [ChatPage] = []
    @State private var settingsPage: SettingsPage?
    @State private var chat: OpenChat?
    @State private var subscribed: OpenChat?
    @State private var column = NavigationSplitViewColumn.sidebar
    @State private var diagnosed: ShownComputer?
    @State private var isChoosingChat = false
    /// Where to go once that question is gone: the system shows only one sheet at a time.
    @State private var next: (() -> Void)?
    @State private var newChat: NewChatRequest?
    /// Whose pictures and text go with the sheet.
    @State private var newChatOn: Computer?
    @State private var actions: ActionsOfAll
    /// Where the user was reading, by session. Nothing is kept for those that follow the end.
    @State private var anchors: [OpenChat: String] = [:]

    init(
        queue: LogicQueue, paired: PairedComputers, state: PairedState, selected: PairedComputer, sharedWith: Binding<String?>,
        onLook: @escaping @MainActor (InView) -> Void, onAddComputer: @escaping () -> Void
    ) {
        self.queue = queue
        self.paired = paired
        self.state = state
        self.selected = selected
        _sharedWith = sharedWith
        self.onLook = onLook
        self.onAddComputer = onAddComputer
        _actions = State(initialValue: ActionsOfAll(queue: queue))
        // With room for both there is always a chat, if only the last one.
        let last = state.lastSessions[selected.id].map { OpenChat.session(computer: selected.id, key: $0) }
        _chat = State(initialValue: last)
    }

    var body: some View {
        NavigationSplitView(preferredCompactColumn: $column) {
            sidebar
                .safeAreaInset(edge: .top, spacing: 0) { status }
                .safeAreaInset(edge: .bottom, spacing: 0) { TabBar(tab: tab, waiting: waiting(on: state), onChoose: choose) }
                .navigationSplitViewColumnWidth(min: 240, ideal: 340, max: 360)
        } detail: {
            detail.environment(\.forwardComputers, state.computers)
        }
        .background {
            ForEach(state.computers) { one in
                ComputerDialogs(actions: actions.of(one.computer)) {
                    open(.session(computer: one.id, key: $0))
                } onLeave: {
                    if chat == .session(computer: one.id, key: $0) { showList() }
                }
                // Paired anew, it is another one.
                .id(ObjectIdentifier(one.computer))
            }
        }
        // A session that never started leaves nothing behind when it goes, so there is only the list to go back to.
        .onChange(of: isKnown) { old, new in
            if old.chat == new.chat && old.isThere && !new.isThere { showList() }
        }
        .onChange(of: state.computers.map(\.id)) {
            pages.removeAll { computer($0.computer) == nil }
        }
        .onChange(of: visible, initial: true) { subscribe(to: visible) }
        .onDisappear { subscribe(to: nil) }
        .onChange(of: inView, initial: true) { onLook(inView) }
        .onChange(of: state.isOpening, initial: true) {
            guard state.isOpening else { return }
            diagnosed = nil
            isChoosingChat = false
            newChat = nil
            let session = state.lastSessions[selected.id].map { OpenChat.session(computer: selected.id, key: $0) }
            if let place = state.opensComputer ? OpenChat.computer(selected.id) : session, isThere(place) { open(place) } else { showList() }
            queue.post { [paired] in paired.sessionOpened() }
        }
        .onChange(of: sharedWith, initial: true) {
            guard let id = sharedWith else { return }
            sharedWith = nil
            open(.computer(id))
        }
        .sheet(isPresented: $isChoosingChat) {
            next?()
            next = nil
        } content: {
            NewChatPicker(state: state, selected: selected) { one, start, first in
                next = { startChat(one, start, first) }
                isChoosingChat = false
            } onComputer: { one in
                next = { open(.computer(one.id)) }
                isChoosingChat = false
            } onAddComputer: {
                next = onAddComputer
                isChoosingChat = false
            }
        }
        // Like the text, the pictures go with the sheet.
        .sheet(item: $newChat) {
            if let newChatOn { queue.post { newChatOn.deleteDraft(newChatKey) } }
        } content: { request in
            NewChatView(queue: queue, paired: request.paired, start: request.start, first: request.first) {
                open(.session(computer: request.paired.id, key: $0))
            }
        }
        .sheet(item: $diagnosed) { one in
            NavigationStack {
                DiagnosisView(queue: queue, paired: paired, id: one.id)
                    .toolbar { ToolbarItem(placement: .confirmationAction) { Button("close") { diagnosed = nil } } }
            }
        }
    }

    // MARK: The lists

    @ViewBuilder private var sidebar: some View {
        switch tab {
        case .chats:
            NavigationStack(path: $pages) {
                ChatListView(queue: queue, state: state, selected: selected, ways: ways)
                    .navigationDestination(for: ChatPage.self) { page in
                        if let one = computer(page.computer) {
                            switch page {
                            case .project(let place):
                                ProjectView(queue: queue, paired: one, key: place.key, ways: ways)
                            case .archive(_, let key):
                                ArchiveView(queue: queue, computer: one.computer, projectKey: key, actions: actions.of(one.computer)) { session in
                                    pages.append(.preview(computer: one.id, record: session.record, title: session.title, agent: session.agent))
                                }
                            case .preview(_, let record, let title, let agent):
                                ArchivePreviewView(queue: queue, computer: one.computer, record: record, title: title, agent: agent)
                            }
                        }
                    }
            }
        case .overview: OverviewView(queue: queue, state: state, ways: ways)
        case .settings:
            SettingsView(queue: queue, paired: paired, state: state, page: $settingsPage, onAddComputer: onAddComputer) { diagnosed = ShownComputer(id: $0) }
        }
    }

    /// With one of several there, it is enough that the others say so in their row.
    @ViewBuilder private var status: some View {
        let isAnyOnline = state.computers.contains { $0.computer.observed.status == .online }
        if tab != .settings && !isAnyOnline { StatusBanner(queue: queue, computer: selected.computer) { diagnosed = ShownComputer(id: selected.id) } }
    }

    private var ways: ChatWays {
        ChatWays(
            inView: width == .compact ? nil : chat,
            onOpen: open,
            onProject: { pages.append(.project($0)) },
            onAction: { actions.of($0.computer).choose($1, $2) },
            onArchive: { pages.append(.archive(computer: $0.id, projectKey: $1)) },
            onNew: { one, start in if let start { startChat(one, start, nil) } else { isChoosingChat = true } },
            onDiagnose: { diagnosed = ShownComputer(id: $0.id) }
        )
    }

    private func choose(_ next: ShellTab) {
        // Once more leads back to the first page.
        if next == .chats && tab == next { pages.removeAll() }
        if next == .settings { settingsPage = nil }
        tab = next
    }

    // MARK: The chat

    @ViewBuilder private var detail: some View {
        if let visible, let one = computer(visible.computer) {
            switch visible {
            case .session(_, let key):
                ChatView(queue: queue, computer: one.computer, sessionKey: key, anchor: $anchors[visible]) {
                    open(.session(computer: one.id, key: $0))
                } onNewChat: {
                    startChat(one, $0, nil)
                } onDiagnose: {
                    diagnosed = ShownComputer(id: one.id)
                } onAction: {
                    actions.of(one.computer).choose($0, $1)
                }
                // Everything in there belongs to one session.
                .id(visible)
            case .computer:
                ComputerView(queue: queue, paired: one) { queue.post { [paired, id = one.id] in paired.markReceivedSeen(id) } }
                    .id(visible)
            }
        } else {
            Text("choose_session").foregroundStyle(Color.appMuted)
        }
    }

    /// What is in front of the user. One at a time, nobody looks at the chat behind the list.
    private var visible: OpenChat? {
        guard let chat, isThere(chat), width != .compact || column == .detail else { return nil }
        return chat
    }

    private struct Known: Equatable {
        let chat: OpenChat?
        let isThere: Bool
    }

    private var isKnown: Known { Known(chat: chat, isThere: chat.map(isThere) ?? false) }

    private func isThere(_ chat: OpenChat) -> Bool {
        guard let observed = computer(chat.computer)?.computer.observed else { return false }
        guard case .session(_, let key) = chat else { return true }
        return observed.conversations[key] != nil || observed.sessions.contains { $0.key == key }
    }

    // The split view can recreate its detail during navigation. The selection owns the subscription.
    private func subscribe(to chat: OpenChat?) {
        let previous = subscribed
        guard previous != chat else { return }
        subscribed = chat
        let close = session(previous), start = session(chat)
        queue.post {
            if let close { close.computer.closeSession(close.key) }
            if let start { start.computer.openSession(start.key) }
        }
    }

    private func session(_ chat: OpenChat?) -> (computer: Computer, key: String)? {
        guard case .session(let id, let key) = chat, let one = computer(id) else { return nil }
        return (one.computer, key)
    }

    /// Next to each other, the list says it all. The user may have hidden it there, which the system does not tell.
    private var inView: InView {
        if tab == .chats && (width != .compact || visible == nil) { return .everything }
        guard let visible else { return .nothing }
        switch visible {
        case .session(let computer, let key): return .only(SessionPlace(computer: computer, session: key))
        case .computer(let computer): return .chat(computer: computer)
        }
    }

    private func computer(_ id: String) -> PairedComputer? {
        state.computers.first { $0.id == id }
    }

    private func open(_ chat: OpenChat) {
        if case .preview = pages.last { pages.removeLast() }
        if case .archive = pages.last { pages.removeLast() }
        self.chat = chat
        column = .detail
        queue.post { [paired] in
            paired.select(chat.computer)
            if case .session(let computer, let key) = chat { paired.rememberSession(computer, key) }
        }
    }

    private func showList() {
        chat = nil
        column = .sidebar
    }

    private func startChat(_ one: PairedComputer, _ start: NewChatStart, _ first: NewChatFirst?) {
        newChatOn = one.computer
        newChat = NewChatRequest(paired: one, start: start, first: first)
    }
}

private struct ShownComputer: Identifiable {
    let id: String
}

/// What the menus do, for each computer. The same as long as the computer is.
@MainActor
private final class ActionsOfAll {
    private let queue: LogicQueue
    private var known: [ObjectIdentifier: (computer: Computer, actions: SessionActions)] = [:]

    init(queue: LogicQueue) {
        self.queue = queue
    }

    func of(_ computer: Computer) -> SessionActions {
        if let known = known[ObjectIdentifier(computer)] { return known.actions }
        let actions = SessionActions(queue: queue, computer: computer)
        known[ObjectIdentifier(computer)] = (computer, actions)
        return actions
    }
}

/// The questions of one computer. Shows nothing by itself.
private struct ComputerDialogs: View {
    let actions: SessionActions
    let onOpen: (String) -> Void
    let onLeave: (String) -> Void

    var body: some View {
        Color.clear
            .onChange(of: actions.opened) {
                guard let key = actions.opened else { return }
                actions.opened = nil
                onOpen(key)
            }
            .onChange(of: actions.leaving) {
                guard let key = actions.leaving else { return }
                actions.leaving = nil
                onLeave(key)
            }
            .modifier(SessionDialogs(actions: actions))
    }
}

/// At the bottom of the list, where a thumb reaches it. The system's own would cover a chat next to the list as well.
private struct TabBar: View {
    let tab: ShellTab
    let waiting: Int
    let onChoose: (ShellTab) -> Void

    var body: some View {
        HStack(spacing: 0) {
            ForEach(ShellTab.allCases) { one in
                Button { onChoose(one) } label: {
                    VStack(spacing: 3) {
                        Image(systemName: one.symbol)
                            .font(.title3)
                            .frame(height: 26)
                            .overlay(alignment: .topTrailing) {
                                if one == .overview { CountBadge(count: waiting, color: .appWarning).fixedSize().offset(x: 12, y: -5) }
                            }
                        Text(one.title).font(.caption)
                    }
                    .foregroundStyle(one == tab ? Color.appAccent : .appMuted)
                    .frame(maxWidth: .infinity, minHeight: 52)
                    .contentShape(.rect)
                }
                .buttonStyle(.plain)
                .accessibilityLabel(Text(one.title))
                .accessibilityValue(one == .overview && waiting > 0 ? text("session_asking", waiting) : "")
                .accessibilityAddTraits(one == tab ? .isSelected : [])
            }
        }
        .background(Color.appGrouped)
        .overlay(alignment: .top) { Divider() }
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
