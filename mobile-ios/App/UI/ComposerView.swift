import AlulaConnection
import AlulaProtocol
import AlulaSync
import SwiftUI

/// One line high until it is used.
struct ComposerView: View {
    let queue: LogicQueue
    let computer: Computer
    let sessionKey: String
    let session: Session
    let onOptions: () -> Void
    @State private var input: String
    @State private var isFocused = false
    @State private var isAdding = false
    @State private var notice: Notice?

    init(queue: LogicQueue, computer: Computer, sessionKey: String, session: Session, onOptions: @escaping () -> Void) {
        self.queue = queue
        self.computer = computer
        self.sessionKey = sessionKey
        self.session = session
        self.onOptions = onOptions
        _input = State(initialValue: computer.observed.drafts[sessionKey]?.text ?? "")
    }

    private var trimmed: String { input.trimmingCharacters(in: .whitespacesAndNewlines) }
    private var draft: Draft { computer.observed.drafts[sessionKey] ?? Draft() }
    private var hasContent: Bool { !trimmed.isEmpty || !draft.quotes.isEmpty || !draft.images.isEmpty }
    /// A picture that is not ready yet would end up in the next message.
    private var canSend: Bool { hasContent && !isAdding }
    private var isBusy: Bool { session.state == .running || session.state == .asking || session.state == .preparing }
    private var isOnline: Bool { computer.observed.status == .online }

    var body: some View {
        VStack(spacing: 6) {
            if let first = session.queue.first { waiting(first) }
            if !draft.quotes.isEmpty { Quotes(quotes: draft.quotes) { index in queue.post { [computer, sessionKey] in computer.removeQuote(sessionKey, index) } } }
            if !draft.images.isEmpty { ImageStrip(images: draft.images) { image in queue.post { [computer, sessionKey] in computer.removeImage(sessionKey, image.id) } } }
            if isAdding { Text("adding_images").font(.footnote).foregroundStyle(Color.appMuted).frame(maxWidth: .infinity, alignment: .leading).padding(.horizontal, 8) }
            let isExpanded = isFocused || hasContent || isAdding
            VStack(spacing: 4) {
                HStack(spacing: 6) {
                    if let limits = computer.observed.imageLimits {
                        AddImages(
                            queue: queue, computer: computer, sessionKey: sessionKey, limits: limits, room: Int(limits.count) - draft.images.count,
                            isAdding: $isAdding, notice: $notice
                        )
                    }
                    MessageField(text: $input, isFocused: $isFocused) { send(.queue) }
                        .overlay(alignment: .leading) {
                            if input.isEmpty { Text("placeholder").foregroundStyle(Color.appMuted).padding(.leading, 12).allowsHitTesting(false).accessibilityHidden(true) }
                        }
                    if !isExpanded { buttons }
                }
                if isExpanded {
                    HStack(spacing: 6) {
                        setup
                        Spacer(minLength: 0)
                        buttons
                    }
                }
            }
            .padding(5)
            .background(Color.appSurface, in: .rect(cornerRadius: 26))
            .overlay(RoundedRectangle(cornerRadius: 26).strokeBorder(Color.appBorder))
        }
        .padding(.horizontal, 12)
        .padding(.vertical, 8)
        .onChange(of: input) { queue.post { [computer, sessionKey, input] in computer.setDraft(sessionKey, input) } }
        // A question that was taken back goes in front of what is here now, which may be ahead of the draft.
        .onChange(of: computer.observed.conversations[sessionKey]?.returned) { _, returned in
            if let returned { input = joinDraft(returned.question, input) }
        }
        .notice($notice)
    }

    @ViewBuilder private var buttons: some View {
        if isBusy {
            if canSend {
                if session.canSteer { Button("steer") { send(.now) }.buttonStyle(SideButtonStyle()) }
                Button("enqueue") { send(.queue) }.buttonStyle(MainButtonStyle())
            }
            Button("stop", systemImage: "stop.fill") { act { $0.stopTurn($1, onResult: $2) } }.buttonStyle(RoundButtonStyle()).disabled(!isOnline)
        } else {
            Button("send", systemImage: "arrow.up") { send(.queue) }.buttonStyle(RoundButtonStyle()).disabled(!canSend)
        }
    }

    private var setup: some View {
        let model = session.model ?? ""
        let parts = [model.isEmpty ? agentName(session.agent) : model, session.effort, session.fullAuto ? "" : session.modeName ?? ""]
        return Button(action: onOptions) {
            HStack(spacing: 5) {
                if session.fullAuto { FullAutoMark() }
                Text(parts.filter { !$0.isEmpty }.joined(separator: " · ")).foregroundStyle(Color.appMuted).lineLimit(1)
            }
            .font(.footnote)
            .padding(.horizontal, 12)
            .frame(minHeight: 40)
            .contentShape(.rect)
        }
        .buttonStyle(.plain)
        .accessibilityHint("session_options")
    }

    private func describeQueued(_ message: QueuedMessage) -> String {
        [message.text, message.images > 0 ? text("pictures", message.images) : ""].filter { !$0.isEmpty }.joined(separator: " · ")
    }

    /// What waits on the computer for the end of this turn.
    private func waiting(_ first: QueuedMessage) -> some View {
        HStack {
            VStack(alignment: .leading) {
                Text(text(session.held ? "held" : "queued", session.queue.count)).foregroundStyle(session.held ? Color.appDanger : .appMuted)
                Text(verbatim: describeQueued(first)).foregroundStyle(Color.appMuted).lineLimit(1)
            }
            .font(.caption)
            Spacer()
            if session.held {
                Button("send_next") { act { $0.sendNextQueued($1, onResult: $2) } }.buttonStyle(SideButtonStyle()).disabled(!isOnline)
            }
        }
        .padding(.horizontal, 8)
    }

    private func send(_ delivery: Delivery) {
        if !canSend { return }
        let message = input
        let forImages = text("look_at_images")
        input = ""
        queue.post { [computer, sessionKey] in computer.sendDraft(sessionKey, message, delivery, forImages: forImages) }
    }

    private func act(_ action: @escaping @LogicActor @Sendable (Computer, String, @escaping @LogicActor (ActionResult) -> Void) -> Void) {
        Task {
            let result: ActionResult = await queue.ask { [computer, sessionKey] in action(computer, sessionKey, $0) }
            notice = describe(result)
        }
    }
}
