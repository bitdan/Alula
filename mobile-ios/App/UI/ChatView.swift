import AlulaProtocol
import AlulaSync
import SwiftUI

/// Everything in here belongs to one computer and one session.
struct ChatView: View {
    let queue: LogicQueue
    let computer: Computer
    let sessionKey: String
    @Binding var anchor: String?
    @Environment(\.scenePhase) private var phase

    var body: some View {
        let local = computer.observed.sessions.first { $0.key == sessionKey }
        let isUnseen = local?.session.state == .done && computer.observed.status == .online && phase == .active
        ConversationPane(queue: queue, computer: computer, sessionKey: sessionKey, local: local, anchor: $anchor)
            .safeAreaInset(edge: .top, spacing: 0) { StatusBanner(queue: queue, computer: computer) }
            .safeAreaInset(edge: .bottom, spacing: 0) { bottom(local).background(Color.appBackground) }
            .background(Color.appBackground)
            .navigationBarTitleDisplayMode(.inline)
            .toolbar { ToolbarItem(placement: .principal) { ChatTitle(session: local?.session) } }
            .onAppear { queue.post { [computer, sessionKey] in computer.openSession(sessionKey) } }
            .onDisappear { queue.post { [computer, sessionKey] in computer.closeSession(sessionKey) } }
            .onChange(of: isUnseen, initial: true) {
                if isUnseen { queue.post { [computer, sessionKey] in computer.markSeen(sessionKey) } }
            }
    }

    @ViewBuilder private func bottom(_ local: LocalSession?) -> some View {
        if let local {
            if local.isGone {
                UnsentDraft(queue: queue, computer: computer, sessionKey: sessionKey)
            } else if computer.observed.access == .read {
                Text("read_only").font(.footnote).foregroundStyle(Color.appMuted).multilineTextAlignment(.center).padding(14).frame(maxWidth: .infinity)
            } else {
                ComposerView(queue: queue, computer: computer, sessionKey: sessionKey, session: local.session)
            }
        }
    }
}

private struct ChatTitle: View {
    let session: Session?

    var body: some View {
        VStack(spacing: 1) {
            Text(session?.title ?? "").font(.headline).lineLimit(1).accessibilityAddTraits(.isHeader)
            HStack(spacing: 4) {
                if session?.fullAuto == true {
                    Image(systemName: "exclamationmark.shield").foregroundStyle(Color.appWarning).accessibilityLabel("full_auto")
                }
                Text(session.map { place(of: $0) } ?? "").foregroundStyle(Color.appMuted).lineLimit(1)
            }
            .font(.caption)
        }
    }
}

/// In place of the text box once the session has left the computer: nothing can be sent, but nothing is lost.
private struct UnsentDraft: View {
    let queue: LogicQueue
    let computer: Computer
    let sessionKey: String

    var body: some View {
        let draft = computer.observed.drafts[sessionKey] ?? ""
        VStack(alignment: .leading, spacing: 8) {
            Text("gone_hint").font(.footnote).foregroundStyle(Color.appMuted)
            if !draft.isEmpty {
                Text(draft).font(.subheadline).lineLimit(6)
                HStack {
                    Button("copy_draft") { UIPasteboard.general.string = draft }.buttonStyle(SideButtonStyle())
                    Button("delete_draft") { queue.post { [computer, sessionKey] in computer.setDraft(sessionKey, "") } }
                }
            }
        }
        .padding(14)
        .frame(maxWidth: .infinity, alignment: .leading)
        .overlay(alignment: .top) { Divider() }
    }
}
