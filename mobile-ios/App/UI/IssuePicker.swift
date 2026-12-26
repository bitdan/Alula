import AlulaProtocol
import AlulaSync
import SwiftUI

// Starting from an issue on GitHub. What it says is never read as Markdown.

/// The open issues of a project. `onChoose` gets one that was read in full.
struct IssuePicker: View {
    /// A new one for every try, also for the same words.
    private struct Asked: Equatable {
        var repo: String?
        var search = ""
        var number = 0
    }

    let queue: LogicQueue
    let computer: Computer
    let project: Project
    let onChoose: (IssueView) -> Void
    @State private var asked = Asked()
    @State private var answered: Asked?
    @State private var list: IssueList?
    @State private var failure: String?
    @State private var isListed = false
    @State private var reading: Task<Void, Never>?
    @State private var query = ""

    private var isReading: Bool { reading != nil }
    private var isLoading: Bool { answered != asked }
    private var typed: String { query.trimmingCharacters(in: .whitespacesAndNewlines) }
    private var isOne: Bool { namesIssue(typed) }

    /// GitHub also looks into the text, so what it found is shown as it is.
    private var rows: [IssueRow] {
        guard let list, !isLoading else { return [] }
        return list.issues.filter { issue in
            isOne || typed == asked.search || ([issue.title] + issue.labels).contains { matches(typed, $0) }
        }
    }

    var body: some View {
        List {
            if let list { repositories(list) }
            Section {
                SearchRow(query: $query, label: "issue_filter")
                if !typed.isEmpty && (isOne || typed != asked.search) {
                    ChoiceRow(label: text(isOne ? "issue_open" : "issue_find", typed), symbol: "magnifyingglass") {
                        if isOne { read(typed) } else { ask(list?.repo, typed) }
                    }
                    .disabled(isReading || isLoading)
                }
            }
            if isReading || isLoading { Progressing(key: isReading ? "issue_reading" : "issue_listing") }
            if let failure {
                Section {
                    Failure(words: failure)
                    if !isListed && !isLoading && !isReading { Button("retry") { ask(asked.repo, asked.search) } }
                }
            }
            if let list, !isLoading, list.stop == nil { issues(list) }
        }
        .task(id: asked) { await load() }
        .onDisappear { reading?.cancel() }
    }

    @ViewBuilder private func repositories(_ list: IssueList) -> some View {
        if list.repos.count > 1 {
            let repo = Binding { list.repo } set: { next in
                query = ""
                ask(next, "")
            }
            Picker("issue_repo", selection: repo) {
                ForEach(list.repos, id: \.self) { Text(verbatim: $0) }
            }
            .disabled(isLoading || isReading)
        } else {
            LabeledContent("issue_repo") { Text(verbatim: list.repo) }
        }
    }

    private func issues(_ list: IssueList) -> some View {
        Section {
            ForEach(rows, id: \.number) { issue in
                ChoiceRow(label: issue.title, note: about(issue)) { read(String(issue.number)) }
            }
            .disabled(isReading)
        } footer: {
            if rows.isEmpty && failure == nil {
                Text(text(typed.isEmpty ? "issue_none" : "issue_no_match"))
            } else if !rows.isEmpty && list.more {
                Text("issue_more")
            }
        }
    }

    private func about(_ issue: IssueRow) -> String {
        let ago = issue.at.map { describeAgo($0, now: .now) } ?? ""
        return (["#\(issue.number)"] + issue.labels.prefix(2) + [ago]).filter { !$0.isEmpty }.joined(separator: " · ")
    }

    private func ask(_ repo: String?, _ search: String) {
        asked = Asked(repo: repo, search: search, number: asked.number + 1)
    }

    private func load() async {
        if answered == asked { return }
        let asked = asked
        failure = nil
        let answer: Answer<IssueList> = await queue.ask { [computer, project] in
            computer.getIssues(project.path, asked.repo, search: asked.search, onResult: $0)
        }
        if Task.isCancelled { return }
        switch answer {
        case .got(let found):
            list = found
            failure = found.stop.map { fullReason(of: .stopped($0)) }
        case .failed(let result): failure = fullReason(of: result, whenMissing: "project_gone")
        }
        isListed = failure == nil
        answered = asked
    }

    private func read(_ issue: String) {
        if isReading { return }
        failure = nil
        let repo = list?.repo
        reading = Task {
            defer { reading = nil }
            let answer: Answer<IssueView> = await queue.ask { [computer, project] in computer.getIssue(project.path, repo, issue, onResult: $0) }
            if Task.isCancelled { return }
            switch answer {
            case .got(let found): onChoose(found)
            case .failed(let result): failure = fullReason(of: result, whenMissing: "project_gone")
            }
        }
    }
}

private func about(_ issue: IssueView) -> String {
    [issue.name, "@\(issue.author)", issue.isOpen ? "" : text("issue_closed")].filter { !$0.isEmpty }.joined(separator: " · ")
}

/// The issue a new chat is about.
struct IssueCard<Page: Hashable>: View {
    let issue: IssueView
    /// Shows all of it.
    let page: Page
    let onRemove: () -> Void

    var body: some View {
        Section {
            VStack(alignment: .leading, spacing: 4) {
                HStack {
                    Text(verbatim: about(issue)).font(.footnote).foregroundStyle(issue.isOpen ? Color.appMuted : .appWarning)
                    Spacer(minLength: 0)
                    Button(action: onRemove) { Image(systemName: "xmark").foregroundStyle(Color.appMuted).frame(width: 44, height: 32).contentShape(.rect) }
                        // Otherwise a tap anywhere in the row removes it.
                        .buttonStyle(.borderless)
                        .accessibilityLabel("issue_remove")
                }
                Text(verbatim: issue.title).fontWeight(.semibold).foregroundStyle(Color.appText)
                if !issue.text.isEmpty { Text(verbatim: issue.text).font(.subheadline).foregroundStyle(Color.appMuted).lineLimit(3) }
            }
            NavigationLink(value: page) { Text("issue_read_all").foregroundStyle(Color.appAccent) }
        }
    }
}

/// All that goes to the agent besides what the user wrote.
struct IssueText: View {
    let issue: IssueView

    var body: some View {
        List {
            Section {
                Text(verbatim: issue.title).fontWeight(.semibold)
                // One long text would be laid out all at once.
                ForEach(Array(splitIntoChunks(issue.text).enumerated()), id: \.offset) { _, chunk in
                    Text(verbatim: chunk).font(.subheadline).listRowSeparator(.hidden)
                }
                if issue.text.isEmpty { Text("issue_no_body").foregroundStyle(Color.appMuted) }
            } header: {
                Text(verbatim: about(issue)).textCase(nil)
            } footer: {
                if issue.comments > 0 { Text(verbatim: text("issue_comments", issue.comments)) }
            }
            .textSelection(.enabled)
        }
    }
}
