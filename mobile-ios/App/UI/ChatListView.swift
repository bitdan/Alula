import AlulaProtocol
import AlulaSync
import SwiftUI

// Projects and computers, the ones used last first. A project leads to its sessions.

/// One project of one computer.
struct ProjectPlace: Hashable {
    let computer: String
    let key: String
}

/// What is open next to a list, or covers it.
enum OpenChat: Hashable {
    case session(computer: String, key: String)
    case computer(String)

    var computer: String {
        switch self {
        case .session(let computer, _), .computer(let computer): computer
        }
    }
}

/// What a tap in the lists leads to.
@MainActor
struct ChatWays {
    /// The one that is open next to the list.
    let inView: OpenChat?
    let onOpen: (OpenChat) -> Void
    let onProject: (ProjectPlace) -> Void
    let onAction: (PairedComputer, LocalSession, SessionAction) -> Void
    let onArchive: (PairedComputer, String?) -> Void
    /// Without a start it asks what kind of chat.
    let onNew: (PairedComputer, NewChatStart?) -> Void
    let onDiagnose: (PairedComputer) -> Void
}

/// A session and the computer it is on.
struct PlacedSession: Identifiable {
    let paired: PairedComputer
    let local: LocalSession

    var id: OpenChat { .session(computer: paired.id, key: local.key) }
}

/// Those of several computers, used last first. Each computer's are in this order already.
@MainActor
func mixed(_ computers: [PairedComputer], _ sessions: (PairedComputer) -> [LocalSession]) -> [PlacedSession] {
    let all = computers.flatMap { paired in sessions(paired).map { PlacedSession(paired: paired, local: $0) } }
    return computers.count > 1 ? all.sorted { $0.local.session.placedAt > $1.local.session.placedAt } : all
}

@MainActor
func computerName(_ paired: PairedComputer) -> String {
    let name = paired.computer.observed.name
    return name.isEmpty ? paired.addresses.first ?? "" : name
}

private enum ChatEntry: Identifiable {
    case project(PairedComputer, ProjectGroup)
    case computer(PairedComputer, at: Int64)

    var id: String {
        switch self {
        case .project(let paired, let group): "project/\(paired.id)/\(group.key)"
        case .computer(let paired, _): "computer/\(paired.id)"
        }
    }

    var at: Int64 {
        switch self {
        case .project(_, let group): group.at
        case .computer(_, let at): at
        }
    }
}

private enum ChatFilter: String, CaseIterable {
    case all = "all_chats", unread, waiting = "waiting_for_you", running = "overview_running", trees = "worktree_chats"

    func accepts(_ session: Session) -> Bool {
        switch self {
        case .all: true
        case .unread: session.isUnseen
        case .waiting: session.needsUser
        case .running: session.state == .running || session.state == .preparing
        case .trees: session.branch != nil
        }
    }
}

private struct ChatSearch {
    var isPresented = false
    var filter = ChatFilter.all
    var query = ""

    func accepts(_ session: Session) -> Bool {
        filter.accepts(session) && (query.isEmpty || matches(session, query))
    }
}

private struct ChatSearchBar: ViewModifier {
    @Binding var search: ChatSearch

    func body(content: Content) -> some View {
        content
            .safeAreaInset(edge: .top, alignment: .leading, spacing: 0) {
                if search.isPresented {
                    Menu {
                        Picker("chat_filter", selection: $search.filter) {
                            ForEach(ChatFilter.allCases, id: \.self) { Text(text($0.rawValue)).tag($0) }
                        }
                    } label: {
                        Label(text(search.filter.rawValue), systemImage: "line.3.horizontal.decrease.circle")
                            .frame(minHeight: 44)
                    }
                    .padding(.horizontal)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .background(Color.appGrouped)
                }
            }
            .searchable(text: $search.query, isPresented: $search.isPresented, placement: .navigationBarDrawer(displayMode: .always), prompt: "search")
            .onChange(of: search.isPresented) { if !search.isPresented { search = ChatSearch() } }
    }
}

struct ChatListView: View {
    let queue: LogicQueue
    let state: PairedState
    let selected: PairedComputer
    let ways: ChatWays
    @State private var search = ChatSearch()

    var body: some View {
        TimelineView(.periodic(from: .now, by: 30)) { time in
            List {
                if search.filter == .all && search.query.isEmpty { everything(time.date) } else { found(time.date) }
            }
            .modifier(ChatListStyle())
        }
        .modifier(ChatSearchBar(search: $search))
        .navigationTitle("chats")
        .toolbar {
            ToolbarItem(placement: .topBarTrailing) { Button("new_chat", systemImage: "plus") { ways.onNew(selected, nil) } }
        }
    }

    @ViewBuilder private func everything(_ now: Date) -> some View {
        let groups = state.computers.map { ($0, groupSessions($0.computer.observed.sessions)) }
        let pinned = mixed(state.computers) { paired in groups.first { $0.0.id == paired.id }?.1.pinned ?? [] }
        let entries = entries(groups)
        if !search.isPresented { archiveEntries(atBottom: false) }
        if !pinned.isEmpty {
            Section("pinned") { SessionRows(queue: queue, sessions: pinned, isInProject: false, showsComputer: isSeveral, now: now, ways: ways) }
        }
        Section("sched_devices") {
            ForEach(entries) { entry in
                if case .computer(let paired, _) = entry {
                    ComputerRow(paired: paired, seen: state.seenReceived[paired.id] ?? 0, now: now, ways: ways)
                }
            }
        }
        ForEach(state.computers) { ScheduleEntry(queue: queue, paired: $0, ways: ways, several: isSeveral) }
        Section("sched_projects") {
            ForEach(entries) { entry in
                if case .project(let paired, let group) = entry {
                    ProjectRow(paired: paired, group: group, showsComputer: isSeveral, now: now) { ways.onProject(ProjectPlace(computer: paired.id, key: group.key)) }
                }
            }
            if pinned.isEmpty && entries.count == state.computers.count { Text("no_chats").foregroundStyle(Color.appMuted) }
        }
        if !search.isPresented { archiveEntries(atBottom: true) }
    }

    private func archiveEntries(atBottom: Bool) -> some View {
        ForEach(state.computers) { ArchiveRow(paired: $0, projectKey: nil, showsComputer: isSeveral, ways: ways, atBottom: atBottom) }
            .id(atBottom)
    }

    @ViewBuilder private func found(_ now: Date) -> some View {
        let computers = state.computers.filter { search.filter == .all && matches(search.query, computerName($0)) }
        let sessions = mixed(state.computers) { paired in paired.computer.observed.sessions.filter { search.accepts($0.session) } }
        ForEach(computers) { ComputerRow(paired: $0, seen: state.seenReceived[$0.id] ?? 0, now: now, ways: ways) }
        SessionRows(queue: queue, sessions: sessions, isInProject: false, showsComputer: isSeveral, now: now, ways: ways)
        if computers.isEmpty && sessions.isEmpty { Text("nothing_found").foregroundStyle(Color.appMuted) }
    }

    private var isSeveral: Bool { state.computers.count > 1 }

    private func entries(_ groups: [(PairedComputer, SessionGroups)]) -> [ChatEntry] {
        let projects = groups.flatMap { paired, all in all.projects.map { ChatEntry.project(paired, $0) } }
        let computers = state.computers.map { ChatEntry.computer($0, at: $0.computer.transfers.observed.records.last?.item.at ?? 0) }
        return (projects + computers).sorted { $0.at > $1.at }
    }
}

/// The sessions of one project.
struct ProjectView: View {
    let queue: LogicQueue
    let paired: PairedComputer
    let key: String
    let ways: ChatWays
    @State private var search = ChatSearch()

    var body: some View {
        let computer = paired.computer.observed
        let group = groupSessions(computer.sessions).projects.first { $0.key == key }
        TimelineView(.periodic(from: .now, by: 30)) { time in
            List {
                let sessions = (group?.sessions ?? []).filter { search.accepts($0.session) }.map { PlacedSession(paired: paired, local: $0) }
                if !search.isPresented { ArchiveRow(paired: paired, projectKey: key, showsComputer: false, ways: ways, atBottom: false) }
                SessionRows(queue: queue, sessions: sessions, isInProject: true, showsComputer: false, now: time.date, ways: ways)
                // The last session of a project may leave while its page is open.
                if group != nil && sessions.isEmpty { Text("nothing_found").foregroundStyle(Color.appMuted) }
                if group == nil { Text("project_empty").foregroundStyle(Color.appMuted) }
                if !search.isPresented { ArchiveRow(paired: paired, projectKey: key, showsComputer: false, ways: ways, atBottom: true) }
            }
            .modifier(ChatListStyle())
        }
        .navigationTitle(group?.name ?? key.split { $0 == "/" || $0 == "\\" }.last.map(String.init) ?? key)
        .navigationBarTitleDisplayMode(.inline)
        .modifier(ChatSearchBar(search: $search))
        .toolbar {
            if computer.access != .read, let group, let latest = group.sessions.first?.session {
                ToolbarItem(placement: .topBarTrailing) {
                    Button(text("new_chat_in", group.name), systemImage: "plus") { ways.onNew(paired, NewChatStart(project: latest.project)) }
                }
            }
        }
    }
}

/// Leads back to the page before, which is in the same column. Like the system's own, a swipe from the edge does it too.
struct BackButton: ViewModifier {
    let onBack: () -> Void

    func body(content: Content) -> some View {
        content
            .navigationBarTitleDisplayMode(.inline)
            .toolbar { ToolbarItem(placement: .topBarLeading) { Button("back", systemImage: "chevron.backward", action: onBack) } }
            .simultaneousGesture(DragGesture(minimumDistance: 30).onEnded { drag in
                if drag.startLocation.x < 30 && drag.translation.width > 80 && abs(drag.translation.height) < drag.translation.width { onBack() }
            })
    }
}

struct ChatListStyle: ViewModifier {
    func body(content: Content) -> some View {
        content.listStyle(.plain).scrollContentBackground(.hidden).background(Color.appGrouped)
    }
}

private struct SessionRows: View {
    let queue: LogicQueue
    let sessions: [PlacedSession]
    let isInProject: Bool
    let showsComputer: Bool
    let now: Date
    let ways: ChatWays

    var body: some View {
        ForEach(sessions) { one in
            SessionRow(queue: queue, paired: one.paired, local: one.local, isInProject: isInProject, showsComputer: showsComputer, now: now, ways: ways)
        }
    }
}

private struct SessionRow: View {
    let queue: LogicQueue
    let paired: PairedComputer
    let local: LocalSession
    let isInProject: Bool
    let showsComputer: Bool
    let now: Date
    let ways: ChatWays
    @State private var showsPulls = false
    /// Opens a pull request once those pages are gone: the system shows only one sheet at a time.
    @State private var opensPull = false

    var body: some View {
        let session = local.session
        let chat = OpenChat.session(computer: paired.id, key: local.key)
        ChatRow(
            title: session.title, time: describeAgo(session.placedAt, now: now), line: line, lineColor: lineColor(of: local), isStrong: session.isUnseen
        ) {
            AgentAvatar(local: local)
        } ends: {
            if session.background { sign("terminal", "background_running") }
            if session.pinned { sign("star", "pinned") }
            if session.fullAuto { sign("exclamationmark.shield", "full_auto", .appWarning) }
            if session.muted { sign("bell.slash", "muted") }
            if let pulls = session.pulls, !local.isGone { PullBadge(pulls: pulls) { showsPulls = true } }
        }
        .modifier(TappedRow(isSelected: ways.inView == chat) { ways.onOpen(chat) })
        .contextMenu {
            // On the computer nothing is left to do something with.
            if !local.isGone {
                SessionMenu(actions: actionsFor(session, access: paired.computer.observed.access, isInView: ways.inView == chat)) { ways.onAction(paired, local, $0) }
            }
        }
        .sheet(isPresented: $showsPulls) {
            if opensPull { ways.onAction(paired, local, .openPull) }
            opensPull = false
        } content: {
            ProgressPages(queue: queue, computer: paired.computer, sessionKey: local.key, first: .pulls) {
                opensPull = true
                showsPulls = false
            }
        }
    }

    private var line: String {
        let session = local.session
        let said = sessionLine(local)
        let words = [session.branch ?? "", said.isEmpty ? agentName(session.agent) : said].filter { !$0.isEmpty }.joined(separator: " · ")
        if isInProject { return words }
        let place = [session.project?.name ?? session.folder, showsComputer ? computerName(paired) : ""].filter { !$0.isEmpty }.joined(separator: " · ")
        return text("line_in", place, words)
    }

    private func sign(_ symbol: String, _ label: LocalizedStringKey, _ color: Color = .appMuted) -> some View {
        Image(systemName: symbol).font(.caption).foregroundStyle(color).accessibilityLabel(label)
    }
}

private struct ProjectRow: View {
    let paired: PairedComputer
    let group: ProjectGroup
    let showsComputer: Bool
    let now: Date
    let onTap: () -> Void

    var body: some View {
        let said = [group.top.session.branch ?? "", sessionLine(group.top)].filter { !$0.isEmpty }.joined(separator: " · ")
        let title = group.top.session.title
        ChatRow(
            title: showsComputer ? "\(group.name) · \(computerName(paired))" : group.name,
            time: describeAgo(group.at, now: now),
            line: said.isEmpty ? title : text("line_in", title, said),
            lineColor: group.asking > 0 ? .appWarning : .appMuted
        ) {
            Avatar(name: group.name, color: .avatarProject, isRound: false)
        } ends: {
            CountBadge(count: group.asking, color: .appWarning).accessibilityLabel(text("session_asking", group.asking))
            Image(systemName: "chevron.right").font(.caption.bold()).foregroundStyle(Color.appMuted).accessibilityHidden(true)
        }
        .modifier(TappedRow(onTap: onTap))
    }
}

private struct ComputerRow: View {
    let paired: PairedComputer
    /// When the latest thing came that the user has seen.
    let seen: Int64
    let now: Date
    let ways: ChatWays

    var body: some View {
        let records = paired.computer.transfers.observed.records
        let unseen = records.count { $0.isReceived && $0.receivedOrder > seen }
        ChatRow(
            title: computerName(paired), time: records.last.map { describeAgo($0.item.at, now: now) } ?? "",
            line: records.last.map(line) ?? text(paired.computer.observed.status == .online ? "device_nothing" : "device_offline"), isStrong: unseen > 0
        ) {
            ComputerAvatar(paired: paired)
        } ends: {
            CountBadge(count: unseen, color: .appAccent)
        }
        .modifier(TappedRow(isSelected: ways.inView == .computer(paired.id)) { ways.onOpen(.computer(paired.id)) })
    }

    private func line(_ record: TransferRecord) -> String {
        let what = switch record.item.content {
        case .text(let content): content.split(whereSeparator: \.isNewline).first.map(String.init) ?? ""
        case .file(let name, _, _): safeFileName(name)
        case .unknown: ""
        }
        let words = record.state == .done || what.isEmpty ? what : "\(what) · \(describe(record))"
        return record.item.isIncoming ? words : text("device_you", words)
    }
}

private struct ArchiveRow: View {
    let paired: PairedComputer
    let projectKey: String?
    let showsComputer: Bool
    let ways: ChatWays

    let atBottom: Bool
    @AppStorage("archiveAtBottom") private var archiveAtBottom = false

    var body: some View {
        if archiveAtBottom == atBottom && paired.computer.observed.canSeeArchive {
            Button { ways.onArchive(paired, projectKey) } label: {
                Label {
                    Text(verbatim: showsComputer ? "\(text("archived")) · \(computerName(paired))" : text("archived"))
                } icon: {
                    Image(systemName: "archivebox")
                }
                .foregroundStyle(Color.appMuted)
            }
            .contextMenu {
                Button(text(atBottom ? "archive_move_top" : "archive_move_bottom"), systemImage: atBottom ? "arrow.up.to.line" : "arrow.down.to.line") {
                    archiveAtBottom = !atBottom
                }
            }
            .listRowBackground(Color.clear)
            .listRowSeparator(.hidden)
        }
    }
}

// MARK: Parts that the overview has as well

/// How far a session is. Empty when there is nothing to say.
@MainActor
func sessionLine(_ local: LocalSession) -> String {
    if local.isGone { return text("gone") }
    switch ChatProgress(local.session) {
    case .asking(let words): return text("line_asking", words)
    case .step(let step, let steps, let words): return text("line_step", step, steps, words)
    case .said(let words): return words
    case .state:
        if local.session.needsUser { return text("waiting_for_you") }
        return local.session.state == .idle ? "" : describe(local, now: .now)
    }
}

func lineColor(of local: LocalSession) -> Color {
    if local.isGone { return .appMuted }
    if local.session.needsUser { return .appWarning }
    return local.session.state == .failed ? .appDanger : .appMuted
}

extension Color {
    // The white letter in it is large enough to be read on each of these.
    static let avatarProject = Color(red: 0x4a / 255, green: 0x60 / 255, blue: 0x78 / 255)
    static let avatarComputer = Color(red: 0x5b / 255, green: 0x6f / 255, blue: 0xc7 / 255)
    fileprivate static let avatarClaude = Color(red: 0xc2 / 255, green: 0x68 / 255, blue: 0x3f / 255)
    fileprivate static let avatarCodex = Color(red: 0x3f / 255, green: 0x7d / 255, blue: 0x5c / 255)
    fileprivate static let avatarAntigravity = Color(red: 0x4d / 255, green: 0x7f / 255, blue: 0xa8 / 255)
}

/// A letter on a color. The `dot` says how it is, for those who see it; the words next to it say it as well.
struct Avatar: View {
    let name: String
    let color: Color
    var isRound = true
    var dot: Color?

    var body: some View {
        Text(verbatim: name.trimmingCharacters(in: .whitespaces).prefix(1).uppercased())
            .font(.system(size: 17, weight: .semibold))
            .foregroundStyle(.white)
            .frame(width: 40, height: 40)
            .background(color, in: .rect(cornerRadius: isRound ? 20 : 11))
            .overlay(alignment: .bottomTrailing) {
                if let dot { Circle().fill(dot).padding(2).background(Color.appGrouped, in: .circle).frame(width: 14, height: 14).offset(x: 2, y: 2) }
            }
            .accessibilityHidden(true)
    }
}

struct AgentAvatar: View {
    let local: LocalSession

    var body: some View {
        let session = local.session
        let isQuiet = local.isGone || (session.state == .idle && !session.unread && session.cards.isEmpty)
        AgentIcon(agent: session.agent, dot: isQuiet ? nil : dot)
    }

    private var dot: Color {
        let session = local.session
        if session.needsUser { return .appWarning }
        switch session.state {
        case .failed: return .appDanger
        case .running: return .appAccent
        default: return session.isUnseen ? .appOk : .appMuted
        }
    }
}

struct AgentIcon: View {
    let agent: String
    var dot: Color?

    var body: some View {
        Avatar(name: agent == "codex" ? "X" : agentName(agent), color: color, dot: dot)
    }

    private var color: Color {
        switch agent {
        case "claude": .avatarClaude
        case "codex": .avatarCodex
        case "antigravity": .avatarAntigravity
        default: .avatarProject
        }
    }
}

struct ComputerAvatar: View {
    let paired: PairedComputer

    var body: some View {
        Avatar(name: computerName(paired), color: .avatarComputer, dot: paired.computer.observed.status == .online ? .appOk : nil)
    }
}

/// Takes no room when there is nothing to count.
struct CountBadge: View {
    let count: Int
    let color: Color

    var body: some View {
        if count > 0 {
            Text(verbatim: count > 99 ? "99+" : String(count))
                .font(.caption2.bold())
                .foregroundStyle(Color.appBackground)
                .padding(.horizontal, 6)
                .frame(minWidth: 18, minHeight: 18)
                .background(color, in: .capsule)
        }
    }
}

/// An avatar and two lines, for whatever a chat may be with.
struct ChatRow<Icon: View, Ends: View>: View {
    let title: String
    let time: String
    let line: String
    var details: String? = nil
    var lineColor = Color.appMuted
    var isStrong = false
    @ViewBuilder let avatar: Icon
    @ViewBuilder let ends: Ends

    var body: some View {
        HStack(spacing: 11) {
            avatar
            VStack(alignment: .leading, spacing: 3) {
                HStack(spacing: 8) {
                    Text(verbatim: title).fontWeight(isStrong ? .bold : .medium).foregroundStyle(Color.appText).lineLimit(1)
                    Spacer(minLength: 0)
                    Text(verbatim: time).font(.caption).foregroundStyle(Color.appMuted).layoutPriority(1)
                }
                HStack(spacing: 6) {
                    Text(verbatim: line).font(.subheadline).foregroundStyle(lineColor).lineLimit(1)
                    Spacer(minLength: 0)
                    ends
                }
                if let details { Text(verbatim: details).font(.caption).foregroundStyle(Color.appMuted).lineLimit(1) }
            }
        }
        .contentShape(.rect)
    }
}

/// Not a button: there is one inside of some rows.
private struct TappedRow: ViewModifier {
    var isSelected = false
    let onTap: () -> Void

    func body(content: Content) -> some View {
        content
            .onTapGesture(perform: onTap)
            .accessibilityAction(.default, onTap)
            .accessibilityAddTraits(isSelected ? [.isButton, .isSelected] : .isButton)
            .listRowBackground(isSelected ? Color.appSelected : .clear)
            .listRowSeparator(.hidden)
    }
}
