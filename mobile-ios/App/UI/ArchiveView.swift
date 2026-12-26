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
    let actions: SessionActions
    @State private var archive: Archive?
    @State private var failure: String?
    @State private var tries = 0
    @State private var query = ""
    @State private var now = Date.now

    private var isOnline: Bool { computer.observed.status == .online }

    var body: some View {
        let sessions = archive?.sessions ?? []
        let found = sessions.filter { matches(query, $0.title, $0.folder, $0.project?.name ?? "", $0.branch ?? "") }
        List {
            Section {
                if sessions.count >= searchedFrom { SearchRow(query: $query) }
                ForEach(found, id: \.record) { session in
                    ArchivedRow(session: session, now: now, actions: actions).disabled(!isOnline || computer.observed.access == .read)
                }
            } footer: {
                if let words = hint(isEmpty: sessions.isEmpty, isFound: !found.isEmpty) { Text(text(words)) }
            }
            if failure != nil && isOnline { Button("retry") { tries += 1 } }
        }
        .scrollContentBackground(.hidden)
        .background(Color.appGrouped)
        .navigationTitle("archived")
        .navigationBarTitleDisplayMode(.inline)
        .task(id: Question(changes: actions.archiveChanges, isOnline: isOnline, tries: tries)) { await load() }
    }

    private func hint(isEmpty: Bool, isFound: Bool) -> String? {
        if let failure { return failure }
        if archive == nil { return "loading_short" }
        if isEmpty { return "no_archived" }
        if !isFound { return "nothing_found" }
        return archive?.more == true && query.isEmpty ? "more_archived" : nil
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

/// There is nothing to see behind it, so a tap opens the menu right away.
private struct ArchivedRow: View {
    let session: ArchivedSession
    let now: Date
    let actions: SessionActions

    var body: some View {
        Menu {
            Button("unarchive_and_open", systemImage: "arrow.up.right.square") { actions.restore(session, opens: true) }
            Button("unarchive", systemImage: "tray.and.arrow.up") { actions.restore(session, opens: false) }
            if session.abilities.contains(.delete) {
                Button("delete_session", systemImage: "trash", role: .destructive) { actions.askToDelete(session) }
            }
        } label: {
            VStack(alignment: .leading, spacing: 3) {
                Text(session.title).foregroundStyle(Color.appText).lineLimit(1)
                Text(place).font(.footnote).foregroundStyle(Color.appMuted).lineLimit(1)
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            .contentShape(.rect)
        }
    }

    private var place: String {
        let parts = [agentName(session.agent), session.project?.name ?? session.folder, session.branch ?? "", describeAgo(session.touched, now: now)]
        return parts.filter { !$0.isEmpty }.joined(separator: " · ")
    }
}
