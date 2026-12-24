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
    @State private var input: String
    @State private var isFocused = false
    @State private var notice: Notice?

    init(queue: LogicQueue, computer: Computer, sessionKey: String, session: Session) {
        self.queue = queue
        self.computer = computer
        self.sessionKey = sessionKey
        self.session = session
        _input = State(initialValue: computer.observed.drafts[sessionKey] ?? "")
    }

    private var trimmed: String { input.trimmingCharacters(in: .whitespacesAndNewlines) }
    private var isBusy: Bool { session.state == .running || session.state == .asking || session.state == .preparing }
    private var isOnline: Bool { computer.observed.status == .online }

    var body: some View {
        VStack(spacing: 6) {
            if let first = session.queue.first { waiting(first) }
            let isExpanded = isFocused || !trimmed.isEmpty
            VStack(spacing: 4) {
                HStack(spacing: 6) {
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
        .notice($notice)
    }

    @ViewBuilder private var buttons: some View {
        if isBusy {
            if !trimmed.isEmpty {
                if session.canSteer { Button("steer") { send(.now) }.buttonStyle(SideButtonStyle()) }
                Button("enqueue") { send(.queue) }.buttonStyle(MainButtonStyle())
            }
            Button("stop", systemImage: "stop.fill") { act { $0.stopTurn($1, onResult: $2) } }.buttonStyle(RoundButtonStyle()).disabled(!isOnline)
        } else {
            Button("send", systemImage: "arrow.up") { send(.queue) }.buttonStyle(RoundButtonStyle()).disabled(trimmed.isEmpty)
        }
    }

    private var setup: some View {
        let model = session.model ?? ""
        let parts = [model.isEmpty ? agentName(session.agent) : model, session.effort, session.modeName ?? ""]
        return HStack(spacing: 5) {
            if session.fullAuto { Image(systemName: "exclamationmark.shield").foregroundStyle(Color.appWarning).accessibilityLabel("full_auto") }
            Text(parts.filter { !$0.isEmpty }.joined(separator: " · ")).foregroundStyle(Color.appMuted).lineLimit(1)
        }
        .font(.footnote)
        .padding(.leading, 12)
    }

    /// What waits on the computer for the end of this turn.
    private func waiting(_ first: QueuedMessage) -> some View {
        HStack {
            VStack(alignment: .leading) {
                Text(text(session.held ? "held" : "queued", session.queue.count)).foregroundStyle(session.held ? Color.appDanger : .appMuted)
                Text(first.text).foregroundStyle(Color.appMuted).lineLimit(1)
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
        let message = trimmed
        if message.isEmpty { return }
        input = ""
        // The message is saved before the draft is gone.
        queue.post { [computer, sessionKey] in
            computer.sendMessage(sessionKey, message, delivery)
            computer.setDraft(sessionKey, "")
        }
    }

    private func act(_ action: @escaping @LogicActor @Sendable (Computer, String, @escaping @LogicActor (ActionResult) -> Void) -> Void) {
        Task {
            let result: ActionResult = await queue.ask { [computer, sessionKey] in action(computer, sessionKey, $0) }
            notice = describe(result)
        }
    }
}
