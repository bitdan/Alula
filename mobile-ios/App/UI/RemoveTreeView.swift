import AlulaConnection
import AlulaProtocol
import AlulaSync
import SwiftUI

/// After this long, the computer may be waiting for somebody in front of it.
private let perhapsAskingAfter = Duration.seconds(10)

/// First what would be lost, then which way, then a last question: nothing brings back what is lost.
struct RemoveTreeView: View {
    private struct Look: Equatable {
        let isOnline: Bool
        let count: Int
    }

    let queue: LogicQueue
    let computer: Computer
    let local: LocalSession
    let hasUnsent: Bool
    /// The session is gone.
    let onRemoved: () -> Void
    @State private var looks = 0
    @State private var isLooking = false
    @State private var check: TreeCheck?
    @State private var failure: String?
    /// Whether the branch goes too, once that was chosen.
    @State private var deletesBranch = false
    @State private var isAsking = false
    @State private var isRemoving = false
    @State private var isPerhapsAsking = false
    @State private var isGone = false
    @Environment(\.dismiss) private var dismiss

    private var isOnline: Bool { computer.observed.status == .online }

    var body: some View {
        NavigationStack {
            List { content }
                .scrollContentBackground(.hidden)
                .background(Color.appGrouped)
                .navigationTitle("remove_tree")
                .navigationBarTitleDisplayMode(.inline)
                .toolbar { ToolbarItem(placement: .confirmationAction) { Button("close") { dismiss() } } }
        }
        .alert("tree_confirm", isPresented: $isAsking, presenting: check) { seen in
            Button(text(deletesBranch ? "tree_delete_branch" : "tree_keep_branch"), role: .destructive) { remove(seen) }
            Button("cancel", role: .cancel) {}
        } message: { seen in
            Text(verbatim: explain(seen))
        }
        .task(id: Look(isOnline: isOnline, count: looks)) { await look() }
        .task(id: isRemoving) { await wait() }
    }

    @ViewBuilder private var content: some View {
        Section {
            Text(verbatim: local.session.title).fontWeight(.semibold)
            if let failure { Failure(words: failure) }
        }
        if isRemoving {
            Section {
                Progressing(key: "tree_removing")
                if isPerhapsAsking { Text("tree_perhaps_asking").font(.footnote).foregroundStyle(Color.appWarning) }
            }
        } else if isGone {
            Button("close") { dismiss() }
        } else if let check {
            Section {
                let all = losses(of: check)
                ForEach(all.indices, id: \.self) { Text(verbatim: all[$0].words).font(.subheadline).foregroundStyle(all[$0].color) }
            }
            Section {
                Button("tree_keep_branch", role: .destructive) { ask(deletesBranch: false) }
                if check.canDeleteBranch { Button("tree_delete_branch", role: .destructive) { ask(deletesBranch: true) } }
            } footer: {
                if check.canDeleteBranch && check.losesBranch { Text("tree_branch_lost") }
            }
            .disabled(!isOnline)
        } else if isLooking || failure == nil {
            Progressing(key: isOnline ? "tree_checking" : "error_offline")
        } else {
            Button("look_again") {
                failure = nil
                looks += 1
            }
            .disabled(!isOnline)
        }
    }

    /// What goes, the worst in another colour.
    private func losses(of seen: TreeCheck) -> [(words: String, color: Color)] {
        var all: [(words: String, color: Color)] = []
        func say(_ words: String, _ color: Color = .appText) { all.append((words, color)) }
        if seen.goesToTrash { say(text("tree_to_trash")) } else { say(text("tree_for_good"), .appDanger) }
        if seen.changed > 0 { say(text("tree_changed", seen.changed), .appWarning) }
        if seen.untracked > 0 { say(text("tree_untracked", seen.untracked), .appWarning) }
        if seen.ignored > 0 { say(text("tree_ignored", seen.ignored), .appWarning) }
        if seen.hidden > 0 { say(text("tree_hidden", seen.hidden), .appWarning) }
        if seen.localOnly > 0 { say(text("tree_local_only", seen.localOnly), .appWarning) }
        if seen.unreachable > 0 { say(text("tree_unreachable", seen.unreachable), .appWarning) }
        if seen.hasBackground { say(text("tree_background"), .appWarning) }
        if let branch = seen.branch { say(text(seen.isMerged ? "tree_merged" : "tree_not_merged", branch)) }
        if let kept = seen.kept { say(kept) }
        if seen.sessions > 1 { say(text("tree_sessions", seen.sessions)) }
        if hasUnsent { say(text("delete_unsent"), .appWarning) }
        return all
    }

    private func explain(_ seen: TreeCheck) -> String {
        let branch = deletesBranch ? [text(seen.losesBranch ? "tree_branch_lost" : "tree_branch_goes")] : []
        return (losses(of: seen).map(\.words) + branch).joined(separator: "\n\n")
    }

    private func ask(deletesBranch: Bool) {
        self.deletesBranch = deletesBranch
        isAsking = true
    }

    private func look() async {
        if !isOnline || check != nil || isRemoving || isGone { return }
        isLooking = true
        let answer: Answer<TreeCheck> = await queue.ask { [computer, key = local.key] in computer.checkTree(key, onResult: $0) }
        if Task.isCancelled { return }
        switch answer {
        case .got(let found): check = found
        case .failed(let result): failure = fullReason(of: result)
        }
        isLooking = false
    }

    private func wait() async {
        isPerhapsAsking = false
        if !isRemoving || check?.goesToTrash != true { return }
        try? await Task.sleep(for: perhapsAskingAfter)
        if !Task.isCancelled { isPerhapsAsking = true }
    }

    private func remove(_ seen: TreeCheck) {
        isRemoving = true
        failure = nil
        Task {
            let result: ActionResult = await queue.ask { [computer, key = local.key, deletesBranch] in
                computer.removeTree(key, mark: seen.mark, deletesBranch: deletesBranch, onResult: $0)
            }
            isRemoving = false
            if result == .done {
                onRemoved()
                dismiss()
                return
            }
            failure = result == .lost ? text("tree_lost") : fullReason(of: result)
            // What was seen counts only once.
            check = nil
            guard case .stopped(let stop) = result else { return }
            if stop.why.isRemoved {
                isGone = true
                onRemoved()
            }
            if stop.why == .changed { looks += 1 }
        }
    }
}
