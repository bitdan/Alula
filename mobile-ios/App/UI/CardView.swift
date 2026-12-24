import AlulaConnection
import AlulaMarkdown
import AlulaProtocol
import AlulaSync
import SwiftUI

/// What was put into a card so far.
@MainActor
@Observable
private final class CardInput {
    let questions: [Question]
    var answers: [QuestionAnswer]
    var feedback = ""
    var isSentBack = false

    init(_ card: Card) {
        if case .questions(let questions) = card.content { self.questions = questions } else { questions = [] }
        answers = questions.map { _ in QuestionAnswer(options: [], text: "") }
    }
}

/// Outlives scrolling away and changing to another session. By everything that a card says: after a
/// restart, the computer may use the same id for another card.
@MainActor private var inputs: [(sessionKey: String, card: Card, input: CardInput)] = []

@MainActor private func input(of card: Card, in sessionKey: String) -> CardInput {
    if let known = inputs.first(where: { $0.sessionKey == sessionKey && $0.card == card }) { return known.input }
    let input = CardInput(card)
    inputs.append((sessionKey, card, input))
    return input
}

/// Something the agent waits for. Leaves the conversation once the computer says it is settled.
struct CardView: View {
    let queue: LogicQueue
    let computer: Computer
    let sessionKey: String
    let card: Card
    @State private var notice: Notice?

    var body: some View {
        let input = input(of: card, in: sessionKey)
        let isAnswered = computer.observed.answeredCards.contains(card.id)
        let isEnabled = computer.observed.access != .read && computer.observed.status == .online && !isAnswered
        VStack(alignment: .leading, spacing: 10) {
            Text(title(of: card.content)).font(.subheadline.weight(.semibold)).accessibilityAddTraits(.isHeader)
            CardBody(content: card.content)
            VStack(alignment: .leading, spacing: 10) {
                if !input.questions.isEmpty { QuestionsView(input: input, onAnswer: answer) }
                if isPlan {
                    if input.isSentBack && !isAnswered { Text("plan_still_waiting").font(.footnote).foregroundStyle(Color.appAccent) }
                    if card.decisions.contains(.deny) { CardField(label: "feedback", text: Bindable(input).feedback) }
                }
                if !card.decisions.isEmpty && !(isSetup && computer.observed.access == .read) {
                    Flow(spacing: 8) {
                        ForEach(card.decisions, id: \.self) { decision in
                            if decision == .allow {
                                Button(label(of: decision)) { decide(decision) }.buttonStyle(MainButtonStyle())
                            } else {
                                Button(label(of: decision)) { decide(decision) }.buttonStyle(SideButtonStyle())
                            }
                        }
                    }
                }
            }
            .disabled(!isEnabled)
            if isAnswered { Text("answer_sent").font(.footnote).foregroundStyle(Color.appMuted) }
        }
        .padding(14)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(Color.appCard, in: .rect(cornerRadius: 12))
        .overlay(RoundedRectangle(cornerRadius: 12).strokeBorder(Color.appAccent))
        .opacity(isAnswered ? 0.6 : 1)
        .notice($notice)
    }

    private var isPlan: Bool {
        if case .plan = card.content { true } else { false }
    }

    private var isSetup: Bool {
        if case .setup = card.content { true } else { false }
    }

    private func label(of decision: Decision) -> String {
        switch decision {
        case .allow: text(isPlan ? "approve_plan" : "allow")
        case .allowRemember: text(isPlan ? "approve_plan_and_edits" : card.remember == .always ? "allow_always" : "allow_session")
        case .deny: text(isPlan ? "reject_plan" : "deny")
        case .cancel: text("cancel_turn")
        }
    }

    private func decide(_ decision: Decision) {
        let feedback = input(of: card, in: sessionKey).feedback.trimmingCharacters(in: .whitespacesAndNewlines)
        answer(.decide(decision, feedback: isPlan && decision == .deny && !feedback.isEmpty ? feedback : nil))
    }

    private func answer(_ value: CardAnswer) {
        let input = input(of: card, in: sessionKey)
        Task {
            let result: ActionResult = await queue.ask { [computer, sessionKey, card] in computer.answerCard(sessionKey, card.id, value, onResult: $0) }
            notice = describe(result)
            if result == .done && value == .decide(.deny, feedback: nil) { input.isSentBack = true }
        }
    }
}

/// Nothing is left out or folded away without saying so: whoever allows a command has to see all of it.
private struct CardBody: View {
    let content: CardContent

    var body: some View {
        switch content {
        case .command(let command, let folder, let reason):
            words(reason)
            code(command)
            if !folder.isEmpty { note(text("folder", folder)) }
        case .files(let reason, let files):
            words(reason)
            ForEach(files.indices, id: \.self) { index in
                let file = files[index]
                VStack(alignment: .leading, spacing: 4) {
                    Text("\(text("change_\(file.change.rawValue)")) \(file.path)").font(.footnote.monospaced()).textSelection(.enabled)
                    if !file.diff.isEmpty { DiffView(text: file.diff) }
                    if file.cut != nil { Text("diff_cut").font(.footnote).foregroundStyle(Color.appDanger) }
                }
            }
        case .permissions(let reason, let permissions):
            words(reason)
            ForEach(permissions.indices, id: \.self) { index in
                Text("• \(kind(of: permissions[index])) \(permissions[index].path ?? "")").font(.footnote.monospaced()).textSelection(.enabled)
            }
        case .tool(let name, let detail):
            words(name)
            if !detail.isEmpty { code(detail) }
        case .delegation(let title, let task, let folder, let worktree, let mode):
            words(title)
            words(task)
            note([folder, worktree ? text("new_worktree") : "", mode].filter { !$0.isEmpty }.joined(separator: " · "))
        case .setup(let command, let folder, let repo, let env):
            note(text("setup_hint"))
            code(command)
            note(text("folder", folder == "." ? text("worktree_root") : folder)).textSelection(.enabled)
            note(text("setup_repo", repo)).textSelection(.enabled)
            if !env.isEmpty {
                note(text("setup_env"))
                code(env.joined(separator: "\n"))
            }
        case .plan(let plan): MarkdownView(blocks: parseMarkdown(plan)).textSelection(.enabled)
        case .questions: EmptyView()
        case .computer(let explanation):
            words(explanation)
            Text("on_computer").font(.footnote).foregroundStyle(Color.appWarning)
        }
    }

    private func kind(of permission: PermissionRequest) -> String {
        ["network", "read", "write"].contains(permission.kind) ? text("permission_\(permission.kind)") : permission.kind
    }

    @ViewBuilder private func words(_ text: String) -> some View {
        if !text.isEmpty { Text(text).font(.subheadline).textSelection(.enabled) }
    }

    @ViewBuilder private func note(_ text: String) -> some View {
        if !text.isEmpty { Text(text).font(.footnote).foregroundStyle(Color.appMuted) }
    }

    /// Wrapped, unlike other code: the end of a long line must not be out of sight.
    private func code(_ text: String) -> some View {
        Text(text)
            .font(.footnote.monospaced())
            .textSelection(.enabled)
            .padding(10)
            .frame(maxWidth: .infinity, alignment: .leading)
            .background(Color.appCode, in: .rect(cornerRadius: 8))
    }
}

private struct QuestionsView: View {
    let input: CardInput
    let onAnswer: (CardAnswer) -> Void

    var body: some View {
        ForEach(input.questions.indices, id: \.self) { index in
            let question = input.questions[index]
            VStack(alignment: .leading, spacing: 6) {
                if !question.header.isEmpty { Text(question.header).font(.footnote).foregroundStyle(Color.appMuted) }
                Text(question.question).font(.subheadline.weight(.semibold))
                if question.multi { Text("multi_hint").font(.footnote).foregroundStyle(Color.appMuted) }
                ForEach(question.options.indices, id: \.self) { option in
                    OptionRow(option: question.options[option], isMulti: question.multi, isChosen: input.answers[index].options.contains(option)) {
                        input.answers[index] = toggleOption(input.answers[index], option, question)
                    }
                }
                if question.other || question.options.isEmpty {
                    CardField(label: "own_answer", text: Binding {
                        input.answers[index].text
                    } set: { written in
                        if written != input.answers[index].text { input.answers[index] = writeAnswer(input.answers[index], written, question) }
                    })
                }
            }
        }
        Flow(spacing: 8) {
            Button("submit") {
                onAnswer(.answer(input.answers.map { QuestionAnswer(options: $0.options, text: $0.text.trimmingCharacters(in: .whitespacesAndNewlines)) }))
            }
            .buttonStyle(MainButtonStyle())
            .disabled(!input.answers.allSatisfy(\.isAnswered))
            Button("skip") { onAnswer(.skip) }.buttonStyle(SideButtonStyle())
        }
    }
}

private struct OptionRow: View {
    let option: QuestionOption
    let isMulti: Bool
    let isChosen: Bool
    let onToggle: () -> Void

    var body: some View {
        Button(action: onToggle) {
            HStack(spacing: 10) {
                Image(systemName: isMulti ? (isChosen ? "checkmark.square.fill" : "square") : (isChosen ? "largecircle.fill.circle" : "circle"))
                    .foregroundStyle(isChosen ? Color.appAccent : .appMuted)
                VStack(alignment: .leading, spacing: 2) {
                    Text(option.label).font(.subheadline).foregroundStyle(Color.appText)
                    if !option.description.isEmpty { Text(option.description).font(.footnote).foregroundStyle(Color.appMuted) }
                }
                .multilineTextAlignment(.leading)
                Spacer(minLength: 0)
            }
            .padding(.horizontal, 12)
            .padding(.vertical, 8)
            .frame(minHeight: 44)
            .background(isChosen ? Color.appSelected : .appBackground, in: .rect(cornerRadius: 10))
            .overlay(RoundedRectangle(cornerRadius: 10).strokeBorder(isChosen ? Color.appAccent : .appBorder))
            .contentShape(.rect)
        }
        .buttonStyle(.plain)
        .accessibilityAddTraits(isChosen ? .isSelected : [])
    }
}

private struct CardField: View {
    let label: LocalizedStringKey
    @Binding var text: String

    var body: some View {
        TextField(label, text: $text, axis: .vertical)
            .lineLimit(1...6)
            .font(.subheadline)
            .padding(12)
            .background(Color.appBackground, in: .rect(cornerRadius: 10))
            .overlay(RoundedRectangle(cornerRadius: 10).strokeBorder(Color.appBorder))
    }
}

/// Buttons next to each other, and below when there is no room.
private struct Flow: Layout {
    let spacing: CGFloat

    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
        arrange(subviews, width: proposal.width ?? .infinity).size
    }

    func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) {
        for (view, frame) in zip(subviews, arrange(subviews, width: bounds.width).frames) {
            view.place(at: CGPoint(x: bounds.minX + frame.minX, y: bounds.minY + frame.minY), proposal: ProposedViewSize(frame.size))
        }
    }

    private func arrange(_ subviews: Subviews, width: CGFloat) -> (frames: [CGRect], size: CGSize) {
        var frames: [CGRect] = []
        var x: CGFloat = 0
        var y: CGFloat = 0
        var height: CGFloat = 0
        for view in subviews {
            let ideal = view.sizeThatFits(.unspecified)
            // A long label is wrapped instead of leaving the card.
            let size = ideal.width <= width ? ideal : view.sizeThatFits(ProposedViewSize(width: width, height: nil))
            if x > 0 && x + size.width > width {
                x = 0
                y += height + spacing
                height = 0
            }
            frames.append(CGRect(origin: CGPoint(x: x, y: y), size: size))
            x += size.width + spacing
            height = max(height, size.height)
        }
        return (frames, CGSize(width: frames.map(\.maxX).max() ?? 0, height: y + height))
    }
}
