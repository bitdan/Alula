import AlulaProtocol
import AlulaSync
import SwiftUI

/// What was archived on the computer, used last first.
struct ArchiveView: View {
    /// Asked again after every change, after a new connection and after every try.
    private struct Question: Equatable {
        let changes: Int
        let isOnline: Bool
        let tries: Int
    }

    let queue: LogicQueue
    let computer: Computer
    let projectKey: String?
    let actions: SessionActions
    let onPreview: (ArchivedSession) -> Void
    @State private var archive: Archive?
    @State private var failure: String?
    @State private var tries = 0
    @State private var query = ""

    private var isOnline: Bool { computer.observed.status == .online }

    var body: some View {
        let sessions = (archive?.sessions ?? []).filter { projectKey == nil || ($0.project?.path ?? $0.folder) == projectKey }
        let found = sessions.filter { matches(query, $0.title, $0.folder, $0.project?.name ?? "", $0.branch ?? "", $0.summary ?? "") }
        TimelineView(.periodic(from: .now, by: 30)) { time in
            List {
                Section {
                    ForEach(found, id: \.record) { session in
                        ArchivedRow(session: session, now: time.date, actions: actions, mayChange: computer.observed.access != .read) {
                            onPreview(session)
                        }
                        .disabled(!isOnline)
                    }
                } footer: {
                    if let words = hint(isEmpty: sessions.isEmpty, isFound: !found.isEmpty) { Text(text(words)) }
                    if archive?.more == true { Text("more_archived") }
                }
                if failure != nil && isOnline { Button("retry") { tries += 1 } }
            }
            .modifier(ChatListStyle())
        }
        .safeAreaInset(edge: .top, spacing: 0) {
            // A navigation bar search can clear its binding when a preview covers the list.
            SearchRow(query: $query)
                .padding(9)
                .background(Color.appBackground, in: .rect(cornerRadius: 10))
                .padding(.horizontal)
                .padding(.vertical, 6)
                .background(Color.appGrouped)
        }
        .navigationTitle("archived")
        .navigationBarTitleDisplayMode(.inline)
        .task(id: Question(changes: actions.archiveChanges, isOnline: isOnline, tries: tries)) { await load() }
    }

    private func hint(isEmpty: Bool, isFound: Bool) -> String? {
        if let failure { return failure }
        if archive == nil { return "loading_short" }
        if isEmpty { return "no_archived" }
        if !isFound { return "nothing_found" }
        return nil
    }

    private func load() async {
        let answer: Answer<Archive> = await queue.ask { [computer] in computer.getArchive(onResult: $0) }
        if Task.isCancelled { return }
        switch answer {
        case .got(let found):
            archive = found
            failure = nil
        case .failed(let result): failure = describe(result)?.id
        }
    }
}

private struct ArchivedRow: View {
    let session: ArchivedSession
    let now: Date
    let actions: SessionActions
    let mayChange: Bool
    let onPreview: () -> Void

    var body: some View {
        Group {
            if session.preview {
                HStack(spacing: 0) {
                    Button(action: onPreview) { label }
                        .buttonStyle(.plain)
                        .contextMenu { if mayChange { commands } }
                    if mayChange {
                        Menu { commands } label: {
                            Image(systemName: "ellipsis").frame(width: 44, height: 44).accessibilityLabel("archive_actions")
                        }
                        .buttonStyle(.borderless)
                    }
                }
            } else {
                Menu { commands } label: { label }.disabled(!mayChange)
            }
        }
        .listRowBackground(Color.clear)
        .listRowSeparator(.hidden)
    }

    @ViewBuilder private var commands: some View {
        Button("unarchive_and_open", systemImage: "arrow.up.right.square") { actions.restore(session, opens: true) }
        Button("unarchive", systemImage: "tray.and.arrow.up") { actions.restore(session, opens: false) }
        if session.abilities.contains(.delete) {
            Button("delete_session", systemImage: "trash", role: .destructive) { actions.askToDelete(session) }
        }
    }

    private var label: some View {
        let summary = session.summary?.split(whereSeparator: \.isNewline).joined(separator: " ") ?? ""
        return ChatRow(title: session.title, time: timestamp, line: summary.isEmpty ? details : summary, details: summary.isEmpty ? nil : details) {
            AgentIcon(agent: session.agent)
        } ends: {
            if !session.preview { Image(systemName: "ellipsis").foregroundStyle(Color.appMuted).accessibilityHidden(true) }
        }
    }

    private var timestamp: String {
        guard session.touched > 0 else { return "" }
        let date = Date(timeIntervalSince1970: Double(session.touched) / 1000)
        let calendar = Calendar(identifier: .gregorian)
        let parts = calendar.dateComponents([.year, .month, .day, .hour, .minute], from: date)
        let clock = String(format: "%02d:%02d", parts.hour ?? 0, parts.minute ?? 0)
        if calendar.isDate(date, inSameDayAs: now) { return clock }
        let day = String(format: "%02d-%02d", parts.month ?? 0, parts.day ?? 0)
        if calendar.isDate(date, equalTo: now, toGranularity: .year) { return "\(day) \(clock)" }
        return "\(parts.year ?? 0)-\(day) \(clock)"
    }

    private var details: String {
        let parts = [agentName(session.agent), session.project?.name ?? session.folder, session.branch ?? ""]
        return parts.filter { !$0.isEmpty }.joined(separator: " · ")
    }
}
