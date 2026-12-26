import AlulaProtocol
import AlulaSync
import SwiftUI

// What a session changed, and the files in its folder. Only to look at.

private struct OpenFileKey: EnvironmentKey {
    static let defaultValue: (@MainActor (FileLink) -> Void)? = nil
}

extension EnvironmentValues {
    /// Opens a file that the conversation speaks of. Nil when this device can not.
    var openFile: (@MainActor (FileLink) -> Void)? {
        get { self[OpenFileKey.self] }
        set { self[OpenFileKey.self] = newValue }
    }
}

/// Files in a text are links with an address of their own, which only the app understands.
private let fileScheme = "alula-file"

func address(of file: FileLink) -> URL? {
    var parts = URLComponents()
    parts.scheme = fileScheme
    parts.queryItems = [URLQueryItem(name: "path", value: file.path), URLQueryItem(name: "line", value: file.line.map(String.init))]
    return parts.url
}

private func linkedFile(at address: URL) -> FileLink? {
    guard address.scheme == fileScheme, let items = URLComponents(url: address, resolvingAgainstBaseURL: false)?.queryItems else { return nil }
    let value = { (name: String) in items.first { $0.name == name }?.value }
    return value("path").map { FileLink(path: $0, line: value("line").flatMap { Int($0) }) }
}

extension View {
    /// Files that are named in here can be opened, unless `open` is nil.
    func openingFiles(_ open: (@MainActor (FileLink) -> Void)?) -> some View {
        environment(\.openFile, open).environment(\.openURL, OpenURLAction { url in
            guard let file = linkedFile(at: url) else { return .systemAction }
            open?(file)
            return .handled
        })
    }
}

enum FilesPage: Hashable, Identifiable {
    case list
    case diff(ChangedFile)
    case text(FileLink)

    var id: Self { self }
}

/// Above everything else, beginning with `first`.
struct FilesView: View {
    let queue: LogicQueue
    let computer: Computer
    let sessionKey: String
    let first: FilesPage
    @State private var pages: [FilesPage] = []
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        NavigationStack(path: $pages) {
            view(of: first).navigationDestination(for: FilesPage.self) { view(of: $0) }
        }
    }

    private func view(of page: FilesPage) -> some View {
        VStack(spacing: 0) { content(of: page) }
            .background(Color.appBackground)
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .principal) { PageTitle(page: page) }
                ToolbarItem(placement: .confirmationAction) { Button("close") { dismiss() } }
            }
    }

    @ViewBuilder private func content(of page: FilesPage) -> some View {
        switch page {
        case .list:
            let state = computer.observed.sessions.first { $0.key == sessionKey }?.session.state
            Asked(queue: queue, computer: computer, reason: state, renews: true, whenMissing: "missing") { [computer, sessionKey] in
                computer.getChanges(sessionKey, onResult: $0)
            } content: { ChangesList(changes: $0) }
        case .diff(let file):
            let canOpen = computer.observed.access != .read && file.change != .delete
            DiffBar(file: file, onOpen: canOpen ? { pages.append(.text(FileLink(path: file.path))) } : nil)
            Asked(queue: queue, computer: computer) { [computer, sessionKey] in
                computer.getDiff(sessionKey, file.path, onResult: $0)
            } content: { ContentView(content: $0, whenEmpty: "diff_empty", isDiff: true, line: nil) }
        case .text(let file):
            Asked(queue: queue, computer: computer) { [computer, sessionKey] in
                computer.readFile(sessionKey, file.path, onResult: $0)
            } content: { ContentView(content: $0, whenEmpty: "file_empty", isDiff: false, line: file.line) }
        }
    }
}

private struct PageTitle: View {
    let page: FilesPage

    var body: some View {
        VStack(spacing: 1) {
            Text(path.map(fileName) ?? text("changes")).font(.headline).lineLimit(1).truncationMode(.middle).accessibilityAddTraits(.isHeader)
            if let place = path.map(folder(of:)), !place.isEmpty {
                Text(place).font(.caption).foregroundStyle(Color.appMuted).lineLimit(1).truncationMode(.head)
            }
        }
    }

    private var path: String? {
        switch page {
        case .list: nil
        case .diff(let file): file.path
        case .text(let file): file.path
        }
    }
}

private struct ChangesList: View {
    let changes: Changes

    var body: some View {
        List {
            Text(about).font(.footnote).foregroundStyle(Color.appMuted).listRowBackground(Color.clear)
            ForEach(changes.files, id: \.self) { file in
                NavigationLink(value: FilesPage.diff(file)) { ChangedRow(file: file) }.disabled(file.isOutside).listRowBackground(Color.clear)
            }
            if changes.more { Text("more_changes").font(.footnote).foregroundStyle(Color.appMuted).listRowBackground(Color.clear) }
        }
        .listStyle(.plain)
        .scrollContentBackground(.hidden)
    }

    private var about: String {
        if let base = changes.base { return text(changes.files.isEmpty ? "no_changes_since" : "changes_since", base) }
        return text(changes.files.isEmpty ? "no_changes" : "changes_noted")
    }
}

private struct ChangedRow: View {
    let file: ChangedFile

    var body: some View {
        VStack(alignment: .leading, spacing: 3) {
            HStack(spacing: 8) {
                Text(fileName(file.path)).foregroundStyle(file.isOutside ? Color.appMuted : .appText).lineLimit(1).truncationMode(.middle)
                Spacer(minLength: 0)
                Counts(file: file)
            }
            Text([text("change_\(file.change.rawValue)"), folder(of: file.path)].filter { !$0.isEmpty }.joined(separator: " · ")).lineLimit(1).truncationMode(.head)
            if let from = file.from { Text(text("renamed_from", from)) }
            if file.isGuess { Text("change_guess") }
            if file.isOutside { Text("change_outside") }
        }
        .font(.footnote)
        .foregroundStyle(Color.appMuted)
    }
}

private struct Counts: View {
    let file: ChangedFile

    var body: some View {
        HStack(spacing: 8) {
            if let added = file.added { Text(verbatim: "+\(added)").foregroundStyle(Color.appOk) }
            if let deleted = file.deleted { Text(verbatim: "−\(deleted)").foregroundStyle(Color.appDanger) }
        }
        .font(.footnote)
    }
}

/// Above the diff of a file.
private struct DiffBar: View {
    let file: ChangedFile
    let onOpen: (() -> Void)?

    var body: some View {
        HStack(spacing: 8) {
            Text(text("change_\(file.change.rawValue)")).font(.footnote).foregroundStyle(Color.appMuted)
            Counts(file: file)
            Spacer(minLength: 0)
            if let onOpen { Button("open_file", action: onOpen).font(.subheadline.weight(.semibold)) }
        }
        .padding(.horizontal, 16)
        .frame(minHeight: 44)
        .overlay(alignment: .bottom) { Divider() }
    }
}

/// The lines, or why there are none.
private struct ContentView: View {
    let content: FileContent
    let whenEmpty: String
    let isDiff: Bool
    /// The one to begin with.
    let line: Int?
    private let lines: [TextLine]

    init(content: FileContent, whenEmpty: String, isDiff: Bool, line: Int?) {
        self.content = content
        self.whenEmpty = whenEmpty
        self.isDiff = isDiff
        self.line = line
        lines = textLines(content.text)
    }

    var body: some View {
        if let unseen = content.unseen {
            hint(unseen == .other ? "unseen_other" : "unseen_\(unseen.rawValue)")
        } else if lines.isEmpty {
            hint(whenEmpty)
        } else {
            if let cut = content.cut {
                Text(text("content_cut", cut.formatted(.byteCount(style: .file))))
                    .font(.footnote)
                    .foregroundStyle(Color.appWarning)
                    .padding(.horizontal, 16)
                    .padding(.vertical, 8)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .overlay(alignment: .bottom) { Divider() }
            }
            ScrollViewReader { reader in
                ScrollView {
                    LazyVStack(alignment: .leading, spacing: 0) {
                        ForEach(lines.indices, id: \.self) { row(lines[$0]) }
                    }
                    .font(.footnote.monospaced())
                    .padding(.vertical, 10)
                }
                .task {
                    guard let line, let index = lines.firstIndex(where: { $0.number == line }) else { return }
                    // A few lines above it, to see where it is.
                    reader.scrollTo(max(0, index - 3), anchor: .top)
                }
            }
        }
    }

    @ViewBuilder private func row(_ line: TextLine) -> some View {
        if isDiff {
            // Color is not the only sign: every line keeps its + or -.
            words(line).foregroundStyle(color(of: line)).padding(.horizontal, 12)
        } else {
            HStack(alignment: .firstTextBaseline, spacing: 10) {
                // Takes the room that every number has, at any size of the letters.
                Text(verbatim: widest).hidden().overlay(alignment: .trailing) { Text(verbatim: line.number.map(String.init) ?? "").fixedSize() }
                    .foregroundStyle(Color.appMuted)
                    .accessibilityHidden(true)
                words(line)
            }
            .padding(.leading, 8)
            .padding(.trailing, 12)
            .background(line.number != nil && line.number == self.line ? Color.appSelected : .clear)
        }
    }

    private func words(_ line: TextLine) -> some View {
        Text(verbatim: line.text.isEmpty ? " " : line.text).textSelection(.enabled).frame(maxWidth: .infinity, alignment: .leading)
    }

    private var widest: String { String(lines.last { $0.number != nil }?.number ?? 1) }

    private func color(of line: TextLine) -> Color {
        switch line.number == nil ? DiffMark.same : diffMark(line.text) {
        case .place: .appAccent
        case .added: .appOk
        case .deleted: .appDanger
        case .same: .appText
        }
    }

    private func hint(_ key: String) -> some View {
        Text(text(key)).font(.subheadline).foregroundStyle(Color.appMuted).padding(16).frame(maxWidth: .infinity, alignment: .leading)
    }
}

/// Asks when it is first shown, and again once the connection is back. What `renews` is also asked for when `reason` changes.
private struct Asked<Value: Sendable, Content: View>: View {
    private struct Question: Equatable {
        let isOnline: Bool
        let reason: SessionState?
        let tries: Int
    }

    let queue: LogicQueue
    let computer: Computer
    var reason: SessionState?
    var renews = false
    var whenMissing = "file_missing"
    let ask: @LogicActor @Sendable (@escaping @LogicActor (Answer<Value>) -> Void) -> Void
    @ViewBuilder let content: (Value) -> Content
    @State private var value: Value?
    @State private var failure: String?
    @State private var tries = 0

    var body: some View {
        let isOnline = computer.observed.status == .online
        VStack(alignment: .leading, spacing: 0) {
            if value == nil || failure != nil {
                VStack(alignment: .leading, spacing: 8) {
                    Text(text(failure ?? "loading_short")).font(.subheadline).foregroundStyle(Color.appMuted)
                    if failure != nil && isOnline { Button("retry") { tries += 1 }.buttonStyle(SideButtonStyle()) }
                }
                .padding(16)
            }
            if let value { content(value) }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
        .task(id: Question(isOnline: isOnline, reason: reason, tries: tries)) { await load() }
    }

    private func load() async {
        // Not under the eyes of somebody who is reading it.
        if value != nil && !renews { return }
        let answer: Answer<Value> = await queue.ask(ask)
        if Task.isCancelled { return }
        switch answer {
        case .got(let found):
            value = found
            failure = nil
        case .failed(let result): failure = result == .refused(.notFound) ? whenMissing : describe(result)?.id
        }
    }
}

private func fileName(_ path: String) -> String {
    path.lastIndex { $0 == "/" || $0 == "\\" }.map { String(path[path.index(after: $0)...]) } ?? path
}

private func folder(of path: String) -> String {
    path.lastIndex { $0 == "/" || $0 == "\\" }.map { String(path[..<$0]) } ?? ""
}
