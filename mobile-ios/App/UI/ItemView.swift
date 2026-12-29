import AlulaProtocol
import AlulaSync
import SwiftUI

struct ItemActions {
    let queue: LogicQueue
    let computer: Computer
    let sessionKey: String
    let showAll: @MainActor (Entry) async -> Void
    let retry: @MainActor (String) -> Void
    let discard: @MainActor (String) -> Void
    /// Copies all answers of the turn that ends with this one.
    let copyAnswer: @MainActor (Entry) -> Void
    let fork: @MainActor (Entry) -> Void
}

/// Whether a session can be forked after an answer: not at all, not at the moment, or now.
enum ForkState { case hidden, disabled, enabled }

/// A longer diff starts folded.
private let diffLines = 16

struct ItemView: View {
    let content: ChatItem.Content
    let isOnline: Bool
    let actions: ItemActions
    var fork = ForkState.hidden

    var body: some View {
        switch content {
        case .question(let entry): Bubble(text: entry.text, images: entry.images, entry: entry.id)
        case .answer(let part, let isPlan):
            VStack(alignment: .leading, spacing: 4) {
                if isPlan && part.index == 0 { Text("plan").font(.footnote.weight(.semibold)).foregroundStyle(Color.appMuted) }
                MarkdownView(blocks: part.blocks)
            }
        case .remark(let text, let isError): Text(text).font(.subheadline).foregroundStyle(isError ? Color.appDanger : .appMuted)
        case .tool(let entry, let tool): ToolView(entry: entry, tool: tool, actions: actions)
        case .cut(let entry): ShowAll(entry: entry, actions: actions)
        case .summary(let entry): SummaryView(entry: entry, actions: actions, fork: fork)
        case .outgoing(let message): OutgoingView(message: message, isOnline: isOnline, actions: actions)
        case .asked(let card): CardView(queue: actions.queue, computer: actions.computer, sessionKey: actions.sessionKey, card: card)
        case .working(let since): WorkingView(since: since)
        case .preparing: Text("preparing_worktree").font(.footnote).foregroundStyle(Color.appMuted)
        }
    }
}

/// Below the last answer of a turn: what can be done with it, what it took and when it was given.
private struct SummaryView: View {
    let entry: Entry
    let actions: ItemActions
    let fork: ForkState

    var body: some View {
        HStack(spacing: 0) {
            Button { actions.copyAnswer(entry) } label: { symbol("square.on.square") }.accessibilityLabel("copy_answer")
            if fork != .hidden {
                Button { actions.fork(entry) } label: { symbol("arrow.triangle.branch") }.accessibilityLabel("fork_here").disabled(fork == .disabled)
            }
            TimelineView(.periodic(from: .now, by: 60)) { time in
                let ago = entry.ended.map { describeAgo($0, now: time.date) } ?? ""
                let parts = [entry.took.map { describeTook(($0 + 500) / 1000) }, entry.tokens.map { describe($0) }, ago.isEmpty ? nil : ago]
                Text(parts.compactMap { $0 }.joined(separator: " · ")).font(.caption).foregroundStyle(Color.appMuted)
            }
        }
        .buttonStyle(.borderless)
        .tint(Color.appMuted)
        // The signs line up with the text above, not their larger touch areas.
        .padding(.leading, -14)
    }

    private func symbol(_ name: String) -> some View {
        Image(systemName: name).font(.footnote).frame(width: 44, height: 44).contentShape(.rect)
    }
}

private struct Bubble: View {
    let text: String
    let images: [EntryImage]
    let entry: String
    var previews: [String] = []

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            if !images.isEmpty { PictureTiles(entry: entry, images: images, previews: previews).padding(3) }
            if !text.isEmpty || images.isEmpty { Text(text).lineSpacing(4).padding(.horizontal, 14).padding(.vertical, 10) }
        }
        .background(Color.appBubble, in: .rect(cornerRadius: 16))
        .padding(.leading, 44)
        .frame(maxWidth: .infinity, alignment: .trailing)
    }
}

private struct ToolView: View {
    let entry: Entry
    let tool: ToolDetail
    let actions: ItemActions
    @State private var isOpen = false
    @Environment(\.openFile) private var openFile

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            HStack(spacing: 0) {
                Button { isOpen.toggle() } label: {
                    HStack(spacing: 8) {
                        Image(systemName: "chevron.right").font(.caption.bold()).foregroundStyle(Color.appMuted).rotationEffect(.degrees(isOpen ? 90 : 0))
                        Text(tool.title.isEmpty && tool.format == .thinking ? text("thinking") : tool.title)
                            .font(.footnote.monospaced())
                            .foregroundStyle(Color.appText)
                            .multilineTextAlignment(.leading)
                            .lineLimit(isOpen ? nil : 1)
                            .truncationMode(.middle)
                        Spacer(minLength: 0)
                        Text(tool.result.isEmpty ? text("tool_\(tool.state.rawValue)") : tool.result)
                            .font(.caption)
                            .foregroundStyle(stateColor)
                            .lineLimit(1)
                            .frame(maxWidth: 140, alignment: .trailing)
                            .fixedSize(horizontal: true, vertical: false)
                    }
                    .padding(.horizontal, 12)
                    .padding(.vertical, 8)
                    .frame(minHeight: 44)
                    .contentShape(.rect)
                }
                .buttonStyle(.plain)
                if let file = tool.file, let openFile {
                    Button("open_file", systemImage: "doc.text") { openFile(FileLink(path: file)) }
                        .labelStyle(.iconOnly)
                        .buttonStyle(.borderless)
                        .font(.footnote)
                        .foregroundStyle(Color.appMuted)
                        .frame(width: 44, height: 44)
                }
            }
            if isOpen {
                VStack(alignment: .leading, spacing: 4) {
                    if tool.format == .diff && !tool.detail.isEmpty {
                        DiffView(text: tool.detail)
                    } else {
                        let title = text(tool.format == .thinking ? "thinking" : "output")
                        CodeView(text: tool.detail.isEmpty ? text("no_output") : tool.detail, title: title, canCopy: !tool.detail.isEmpty)
                    }
                    if tool.cut != nil { ShowAll(entry: entry, actions: actions) }
                }
                .padding([.horizontal, .bottom], 8)
            }
        }
        .background(Color.appCard, in: .rect(cornerRadius: 10))
        .overlay(RoundedRectangle(cornerRadius: 10).strokeBorder(Color.appBorder))
    }

    private var stateColor: Color {
        switch tool.state {
        case .running: .appMuted
        case .ok: .appOk
        case .failed: .appDanger
        }
    }
}

/// Color is not the only sign: every line keeps its + or -.
struct DiffView: View {
    private let lines: [String]
    @State private var isWhole = false

    init(text: String) {
        let lines = text.components(separatedBy: "\n")
        self.lines = lines.last == "" ? lines.dropLast() : lines
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            ScrollView(.horizontal) { Text(colored).font(.footnote.monospaced()).lineSpacing(3).fixedSize().padding(12) }
                .scrollIndicators(.hidden)
            if lines.count > diffLines {
                Button(isWhole ? text("show_less") : text("show_more", lines.count)) { isWhole.toggle() }.font(.footnote.weight(.semibold)).padding([.horizontal, .bottom], 12)
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(Color.appCode, in: .rect(cornerRadius: 10))
    }

    private var colored: AttributedString {
        let shown = isWhole ? lines[...] : lines.prefix(diffLines)
        return shown.enumerated().reduce(into: AttributedString()) { whole, line in
            var part = AttributedString(line.offset > 0 ? "\n\(line.element)" : line.element)
            switch line.element.first {
            case "+": part.foregroundColor = .appOk
            case "-": part.foregroundColor = .appDanger
            case "@" where line.element.hasPrefix("@@"): part.foregroundColor = .appAccent
            default: break
            }
            whole.append(part)
        }
    }
}

private struct ShowAll: View {
    let entry: Entry
    let actions: ItemActions
    @State private var isLoading = false

    var body: some View {
        HStack {
            Text("cut").foregroundStyle(Color.appMuted)
            Button("show_all") {
                isLoading = true
                Task {
                    await actions.showAll(entry)
                    isLoading = false
                }
            }
            .fontWeight(.semibold)
            .disabled(isLoading)
        }
        .font(.caption)
        .frame(minHeight: 32)
    }
}

/// A message of this device that the conversation does not show yet.
private struct OutgoingView: View {
    let message: OutgoingMessage
    let isOnline: Bool
    let actions: ItemActions

    var body: some View {
        let needsUser = message.state == .failed || message.state == .unsure
        VStack(alignment: .trailing, spacing: 4) {
            Bubble(
                text: message.text, images: message.images.map { .here($0.picture) }, entry: message.id, previews: message.images.map(\.thumbnail)
            )
            Text(uploadStatus ?? describe(message, isOnline: isOnline)).font(.caption).foregroundStyle(needsUser ? Color.appDanger : .appMuted)
            if needsUser {
                HStack(spacing: 20) {
                    Button("resend") { actions.retry(message.id) }
                    Button("delete") { actions.discard(message.id) }
                }
                .font(.footnote.weight(.semibold))
                .frame(minHeight: 32)
            } else if message.state == .waiting && !message.images.isEmpty {
                Button("cancel") { actions.discard(message.id) }.font(.footnote.weight(.semibold)).frame(minHeight: 32)
            }
        }
        .frame(maxWidth: .infinity, alignment: .trailing)
    }

    /// Of its pictures, while they are on their way.
    private var uploadStatus: String? {
        guard let upload = actions.computer.observed.upload, upload.message == message.id else { return nil }
        if message.images.count > 1 { return text("album_upload", upload.image, message.images.count, Int(upload.fraction * 100)) }
        return text("sending_images", Int(upload.progress * 100))
    }
}

/// Says that the agent is busy, also while it has nothing new to show.
private struct WorkingView: View {
    let since: Int64?

    var body: some View {
        TimelineView(.periodic(from: .now, by: 1)) { time in
            // The computer's clock may be ahead of this one.
            let seconds = since.map { Int64(time.date.timeIntervalSince1970) - $0 / 1000 } ?? 0
            Text(seconds > 0 ? "\(text("working")) · \(describeTook(seconds))" : text("working")).font(.footnote).foregroundStyle(Color.appMuted)
        }
    }
}

/// An entry in full, above everything else.
struct WholeText: View {
    let entry: Entry
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        let detail = entry.tool?.detail ?? ""
        let title = entry.tool?.title ?? ""
        let chunks = splitIntoChunks(detail.isEmpty ? entry.text : detail)
        NavigationStack {
            ScrollView {
                LazyVStack(alignment: .leading, spacing: 0) {
                    ForEach(chunks.indices, id: \.self) { Text(chunks[$0]).font(.footnote.monospaced()).textSelection(.enabled) }
                }
                .padding(16)
            }
            .background(Color.appBackground)
            .navigationTitle(title.isEmpty ? text("show_all") : title)
            .navigationBarTitleDisplayMode(.inline)
            .toolbar { ToolbarItem(placement: .confirmationAction) { Button("close") { dismiss() } } }
        }
    }
}

extension Entry: @retroactive Identifiable {}
