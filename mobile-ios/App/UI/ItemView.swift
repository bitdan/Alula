import AlulaProtocol
import AlulaSync
import SwiftUI

struct ItemActions {
    let showAll: @MainActor (Entry) async -> Void
    let retry: @MainActor (String) -> Void
    let discard: @MainActor (String) -> Void
}

/// A longer diff starts folded.
private let diffLines = 16

struct ItemView: View {
    let content: ChatItem.Content
    let isOnline: Bool
    let actions: ItemActions

    var body: some View {
        switch content {
        case .question(let text): Bubble(text: text)
        case .answer(let part, let isPlan):
            VStack(alignment: .leading, spacing: 4) {
                if isPlan && part.index == 0 { Text("plan").font(.footnote.weight(.semibold)).foregroundStyle(Color.appMuted) }
                MarkdownView(blocks: part.blocks)
            }
        case .remark(let text, let isError): Text(text).font(.subheadline).foregroundStyle(isError ? Color.appDanger : .appMuted)
        case .tool(let entry, let tool): ToolView(entry: entry, tool: tool, actions: actions)
        case .cut(let entry): ShowAll(entry: entry, actions: actions)
        case .summary(let took, let tokens):
            let parts = [took.map { describeTook(($0 + 500) / 1000) }, tokens.map { describe($0) }]
            Text(parts.compactMap { $0 }.joined(separator: " · ")).font(.caption).foregroundStyle(Color.appMuted)
        case .outgoing(let message): OutgoingView(message: message, isOnline: isOnline, actions: actions)
        case .asked(let card): CardView(card: card)
        case .working(let since): WorkingView(since: since)
        case .preparing: Text("preparing_worktree").font(.footnote).foregroundStyle(Color.appMuted)
        }
    }
}

private struct Bubble: View {
    let text: String

    var body: some View {
        Text(text)
            .lineSpacing(4)
            .padding(.horizontal, 14)
            .padding(.vertical, 10)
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

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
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
            if isOpen {
                VStack(alignment: .leading, spacing: 4) {
                    if tool.format == .diff && !tool.detail.isEmpty {
                        DiffView(lines: diff)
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

    private var diff: [String] {
        let lines = tool.detail.components(separatedBy: "\n")
        return lines.last == "" ? lines.dropLast() : lines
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
private struct DiffView: View {
    let lines: [String]
    @State private var isWhole = false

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
            Bubble(text: message.text)
            Text(describe(message, isOnline: isOnline)).font(.caption).foregroundStyle(needsUser ? Color.appDanger : .appMuted)
            if needsUser {
                HStack(spacing: 20) {
                    Button("resend") { actions.retry(message.id) }
                    Button("delete") { actions.discard(message.id) }
                }
                .font(.footnote.weight(.semibold))
                .frame(minHeight: 32)
            }
        }
        .frame(maxWidth: .infinity, alignment: .trailing)
    }
}

/// Only says what is asked. Answering from here comes later, so nothing may look like a button.
private struct CardView: View {
    let card: Card

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            Text(title(of: card.content)).font(.subheadline.weight(.semibold))
            switch card.content {
            case .command(let command, _, _): code(command)
            case .files(_, let files): code(files.map(\.path).joined(separator: "\n"))
            case .permissions(let reason, _): plain(reason)
            case .tool(let name, _): code(name)
            case .delegation(let title, _, _, _, _): plain(title)
            case .plan: EmptyView()
            case .questions(let questions): plain(questions.map(\.question).joined(separator: "\n"))
            case .computer(let text): plain(text)
            }
            Text("on_computer").font(.footnote).foregroundStyle(Color.appWarning)
        }
        .padding(14)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(Color.appCard, in: .rect(cornerRadius: 12))
        .overlay(RoundedRectangle(cornerRadius: 12).strokeBorder(Color.appAccent))
    }

    @ViewBuilder private func plain(_ text: String) -> some View {
        if !text.isEmpty { Text(text).font(.subheadline) }
    }

    private func code(_ text: String) -> some View {
        Text(text).font(.footnote.monospaced()).lineLimit(6)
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
