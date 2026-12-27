import AlulaProtocol
import AlulaSync
import SwiftUI

struct SessionListView: View {
    let queue: LogicQueue
    let selected: PairedComputer
    @Binding var sessionKey: String?
    /// The one that is open next to the list.
    let keyInView: String?
    let onSettings: () -> Void
    let onNewChat: (NewChatStart) -> Void
    let onDiagnose: () -> Void
    let onTransfer: () -> Void
    let actions: SessionActions
    @State private var query = ""
    /// The session whose pull requests are looked at.
    @State private var pullsOf: LocalSession?
    /// Opens a pull request once those pages are gone.
    @State private var openingPull: LocalSession?
    /// Whether a project is open.
    @State private var isOpen: [String: Bool] = [:]

    var body: some View {
        let computer = selected.computer.observed
        let groups = groupSessions(computer.sessions.filter { matches($0.session, query) })
        TimelineView(.periodic(from: .now, by: 30)) { time in
            List(selection: $sessionKey) {
                if query.isEmpty { Section { TransferLink(transfers: selected.computer.transfers.observed, onOpen: onTransfer).selectionDisabled() } }
                if groups.waiting.isEmpty && groups.pinned.isEmpty && groups.projects.isEmpty && (!query.isEmpty || computer.status == .online) {
                    Text(query.isEmpty ? "no_sessions" : "nothing_found").foregroundStyle(Color.appMuted).selectionDisabled()
                }
                if !groups.waiting.isEmpty {
                    Section("waiting_for_you") { rows(groups.waiting, now: time.date, isInProject: false) }
                }
                if !groups.pinned.isEmpty {
                    Section("pinned") { rows(groups.pinned, now: time.date, isInProject: false) }
                }
                ForEach(Array(groups.projects.enumerated()), id: \.element.id) { index, group in
                    // Like on the computer: the project in use is open, and searching looks into all of them.
                    let isOpen = !query.isEmpty || self.isOpen[group.key] ?? (index == 0)
                    Section {
                        rows(group.sessions.filter { isOpen || $0.session.isActive || $0.key == sessionKey }, now: time.date, isInProject: true)
                    } header: {
                        ProjectHeader(group: group, isOpen: isOpen, onNewChat: canStart ? onNewChat : nil) { self.isOpen[group.key] = !isOpen }
                    }
                }
                if computer.canSeeArchive {
                    Button("archived", systemImage: "archivebox") { actions.isArchiveOpen = true }.foregroundStyle(Color.appMuted).selectionDisabled()
                }
            }
        }
        .listStyle(.insetGrouped)
        .scrollContentBackground(.hidden)
        .background(Color.appGrouped)
        .safeAreaInset(edge: .top, spacing: 0) { StatusBanner(queue: queue, computer: selected.computer, onDiagnose: onDiagnose) }
        .searchable(text: $query, placement: .navigationBarDrawer(displayMode: .always), prompt: "search")
        .navigationTitle("sessions")
        .sheet(item: $pullsOf) {
            // The system shows only one sheet at a time.
            if let local = openingPull { actions.choose(local, .openPull) }
            openingPull = nil
        } content: { local in
            ProgressPages(queue: queue, computer: selected.computer, sessionKey: local.key, first: .pulls) {
                openingPull = local
                pullsOf = nil
            }
        }
        .toolbar {
            ToolbarItem(placement: .topBarLeading) {
                HStack(spacing: 6) {
                    Circle().fill(computer.status == .online ? Color.appOk : .appMuted).frame(width: 8, height: 8)
                    Text(computer.name.isEmpty ? selected.addresses.first ?? "" : computer.name).font(.footnote).foregroundStyle(Color.appMuted).lineLimit(1)
                }
                .accessibilityElement(children: .combine)
            }
            ToolbarItem(placement: .topBarTrailing) { Button("settings", systemImage: "gearshape", action: onSettings) }
            // At the bottom, where a thumb reaches it.
            if canStart {
                ToolbarItemGroup(placement: .bottomBar) {
                    Spacer()
                    Button("new_chat", systemImage: "square.and.pencil") { onNewChat(NewChatStart()) }
                }
            }
        }
    }

    private var canStart: Bool { selected.computer.observed.access != .read }

    private func rows(_ sessions: [LocalSession], now: Date, isInProject: Bool) -> some View {
        ForEach(sessions) { local in
            SessionRow(local: local, now: now, isInProject: isInProject) { pullsOf = local }
                .contextMenu {
                    // On the computer nothing is left to do something with.
                    if !local.isGone {
                        let offered = actionsFor(local.session, access: selected.computer.observed.access, isInView: local.key == keyInView)
                        SessionMenu(actions: offered) { actions.choose(local, $0) }
                    }
                }
                .listRowBackground(local.key == sessionKey ? Color.appSelected : .appSurface)
        }
    }
}

private struct ProjectHeader: View {
    let group: ProjectGroup
    let isOpen: Bool
    /// Nil when this device may only read.
    let onNewChat: ((NewChatStart) -> Void)?
    let onToggle: () -> Void

    var body: some View {
        HStack(spacing: 0) {
            toggle
            if let onNewChat, let latest = group.sessions.first?.session {
                Button(text("new_chat_in", group.name), systemImage: "plus") {
                    onNewChat(NewChatStart(project: latest.project, folder: group.name, agent: latest.agent))
                }
                .labelStyle(.iconOnly)
                .foregroundStyle(Color.appText)
                .frame(width: 44, height: 44)
            }
        }
        .buttonStyle(.plain)
        .textCase(nil)
    }

    private var toggle: some View {
        Button(action: onToggle) {
            HStack(spacing: 6) {
                Image(systemName: "chevron.right").font(.caption.bold()).foregroundStyle(Color.appMuted).rotationEffect(.degrees(isOpen ? 90 : 0))
                Text(group.name).font(.headline).foregroundStyle(Color.appText).lineLimit(1)
                Text(String(group.sessions.count)).font(.footnote).foregroundStyle(Color.appMuted)
                Spacer()
            }
            .frame(minHeight: 44)
            .contentShape(.rect)
        }
    }
}

private struct SessionRow: View {
    let local: LocalSession
    let now: Date
    let isInProject: Bool
    let onPulls: () -> Void

    var body: some View {
        let session = local.session
        VStack(alignment: .leading, spacing: 3) {
            HStack(spacing: 8) {
                Text(session.title).foregroundStyle(Color.appText).lineLimit(1)
                Spacer(minLength: 0)
                Text(describe(local, now: now)).font(.footnote.weight(session.state == .asking ? .bold : .regular)).foregroundStyle(stateColor).layoutPriority(1)
            }
            HStack(spacing: 8) {
                Text(place(of: session, isInProject: isInProject)).font(.footnote).foregroundStyle(Color.appMuted).lineLimit(1)
                if session.pinned { Image(systemName: "star").font(.caption).foregroundStyle(Color.appMuted).accessibilityLabel("pinned") }
                if session.fullAuto { Image(systemName: "exclamationmark.shield").font(.caption).foregroundStyle(Color.appWarning).accessibilityLabel("full_auto") }
                if session.muted { Image(systemName: "bell.slash").font(.caption).foregroundStyle(Color.appMuted).accessibilityLabel("muted") }
                if let pulls = session.pulls, !local.isGone {
                    Spacer(minLength: 0)
                    PullBadge(pulls: pulls, onOpen: onPulls)
                }
            }
        }
        .padding(.vertical, 4)
    }

    private var stateColor: Color {
        switch local.session.state {
        case .asking: .appWarning
        case .failed: .appDanger
        case .running: .appAccent
        case .done: .appOk
        case .preparing: .appMuted
        case .idle: local.session.unread && !local.isGone ? .appOk : .appMuted
        }
    }
}
