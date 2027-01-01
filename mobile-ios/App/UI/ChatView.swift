import AlulaProtocol
import AlulaSync
import SwiftUI

/// Everything in here belongs to one computer and one session.
struct ChatView: View {
    let queue: LogicQueue
    let computer: Computer
    let sessionKey: String
    @Binding var anchor: String?
    /// Goes to another session.
    let onOpen: (String) -> Void
    let onNewChat: (NewChatStart) -> Void
    let onDiagnose: () -> Void
    let onAction: (LocalSession, SessionAction) -> Void
    @State private var showsMedia = false
    @State private var isChoosing = false
    @State private var files: FilesPage?
    @State private var progressPage: ProgressPage?
    /// Where to go once the options are gone: the system shows only one sheet at a time.
    @State private var next: (() -> Void)?
    @Environment(\.scenePhase) private var phase

    var body: some View {
        let local = computer.observed.sessions.first { $0.key == sessionKey }
        let isUnseen = local?.session.isUnseen == true && computer.observed.status == .online && phase == .active
        let canSeeFiles = computer.observed.canSeeFiles && local?.isGone == false
        let canOpen = canSeeFiles && computer.observed.access != .read
        ConversationPane(queue: queue, computer: computer, sessionKey: sessionKey, local: local, anchor: $anchor, onOpen: onOpen)
            .openingFiles(canOpen ? { @MainActor file in files = .text(file) } : nil)
            .safeAreaInset(edge: .top, spacing: 0) { StatusBanner(queue: queue, computer: computer, onDiagnose: onDiagnose) }
            .safeAreaInset(edge: .bottom, spacing: 0) {
                VStack(spacing: 0) {
                    if let local, !local.isGone {
                        ProgressStrip(progress: computer.observed.conversations[sessionKey]?.progress, pulls: local.session.pulls) { progressPage = $0 }
                    }
                    bottom(local)
                }
                .background(Color.appBackground)
            }
            .background(Color.appBackground)
            .navigationBarTitleDisplayMode(.inline)
            .toolbar { 
                ToolbarItem(placement: .principal) {
                    if let local, !local.isGone, let branch = local.session.branch {
                        Menu {
                            Text(place(of: local.session))
                            if canSeeFiles { Button("changes", systemImage: "plus.forwardslash.minus") { files = .list } }
                            let actions = actionsFor(local.session, access: computer.observed.access, isInView: true)
                            SessionMenu(actions: actions.filter { $0 == .openPull || $0 == .removeTree }) { onAction(local, $0) }
                                .disabled(computer.observed.status != .online)
                        } label: {
                            ChatTitle(session: local.session, branch: branch)
                        }
                        .buttonStyle(.plain)
                    } else {
                        ChatTitle(session: local?.session)
                    }
                }
                ToolbarItem(placement: .topBarTrailing) { Button("browse_title", systemImage: "photo.on.rectangle") { showsMedia = true } }
                if canSeeFiles {
                    ToolbarItem(placement: .topBarTrailing) { Button("changes", systemImage: "plus.forwardslash.minus") { files = .list } }
                }
                if local?.isGone == false {
                    ToolbarItem(placement: .topBarTrailing) { Button("session_options", systemImage: "slider.horizontal.3") { isChoosing = true } }
                }
            }
            .sheet(isPresented: $showsMedia) {
                AgentMedia(queue: queue, computer: computer, sessionKey: sessionKey) { entry in
                    anchor = entry
                    showsMedia = false
                }
            }
            .sheet(isPresented: $isChoosing) {
                next?()
                next = nil
            } content: {
                if let local { options(local) }
            }
            .sheet(item: $files) { FilesView(queue: queue, computer: computer, sessionKey: sessionKey, first: $0) }
            .sheet(item: $progressPage) {
                next?()
                next = nil
            } content: { page in
                ProgressPages(queue: queue, computer: computer, sessionKey: sessionKey, first: page) {
                    if let local { next = { onAction(local, .openPull) } }
                    progressPage = nil
                }
            }
            .onChange(of: isUnseen, initial: true) {
                if isUnseen { queue.post { [computer, sessionKey] in computer.markSeen(sessionKey) } }
            }
    }

    private func options(_ local: LocalSession) -> some View {
        let session = local.session
        return SessionOptionsView(queue: queue, computer: computer, sessionKey: sessionKey, session: session) { key in
            next = { onOpen(key) }
            isChoosing = false
        } onNewChat: { agent in
            next = { onNewChat(NewChatStart(project: session.project, agent: agent)) }
            isChoosing = false
        } onAction: { action in
            next = { onAction(local, action) }
            isChoosing = false
        }
    }

    @ViewBuilder private func bottom(_ local: LocalSession?) -> some View {
        if let local {
            if local.isGone {
                UnsentDraft(queue: queue, computer: computer, sessionKey: sessionKey)
            } else if computer.observed.access == .read {
                Text("read_only").font(.footnote).foregroundStyle(Color.appMuted).multilineTextAlignment(.center).padding(14).frame(maxWidth: .infinity)
            } else {
                ComposerView(queue: queue, computer: computer, sessionKey: sessionKey, session: local.session) { isChoosing = true }
            }
        }
    }
}

private struct ChatTitle: View {
    let session: Session?
    var branch: String? = nil

    var body: some View {
        VStack(spacing: 1) {
            Text(session?.title ?? "").font(.headline).lineLimit(1).accessibilityAddTraits(.isHeader)
            HStack(spacing: 4) {
                if session?.fullAuto == true { FullAutoMark() }
                Text(branch ?? session.map { place(of: $0) } ?? "").foregroundStyle(Color.appMuted).lineLimit(1)
                if branch != nil { Image(systemName: "chevron.down").foregroundStyle(Color.appMuted) }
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
        let draft = computer.observed.drafts[sessionKey] ?? Draft()
        let words = composeMessage(draft.quotes, draft.text)
        VStack(alignment: .leading, spacing: 8) {
            Text("gone_hint").font(.footnote).foregroundStyle(Color.appMuted)
            if !draft.isEmpty {
                if !draft.images.isEmpty { ImageStrip(images: draft.images) }
                if !words.isEmpty { Text(words).font(.subheadline).lineLimit(6) }
                HStack {
                    if !words.isEmpty { Button("copy_draft") { UIPasteboard.general.string = words }.buttonStyle(SideButtonStyle()) }
                    Button("delete_draft") { queue.post { [computer, sessionKey] in computer.deleteDraft(sessionKey) } }
                }
            }
        }
        .padding(14)
        .frame(maxWidth: .infinity, alignment: .leading)
        .overlay(alignment: .top) { Divider() }
    }
}
