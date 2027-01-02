import AlulaProtocol
import AlulaSync
import SwiftUI

/// A snapshot of saved text, independent of the live chat and its read receipts.
struct ArchivePreviewView: View {
    let queue: LogicQueue
    let computer: Computer
    let record: String
    let title: String
    let agent: String
    @State private var preview: ArchivePreview?
    @State private var failure: String?
    @State private var tries = 0

    private var isOnline: Bool { computer.observed.status == .online }

    var body: some View {
        ScrollView {
            LazyVStack(spacing: 14) {
                Label("archive_preview", systemImage: "eye").font(.footnote).foregroundStyle(Color.appMuted)
                if let preview {
                    if preview.more { Text("archive_preview_more").font(.footnote).foregroundStyle(Color.appMuted) }
                    if preview.messages.isEmpty { Text("archive_preview_empty").foregroundStyle(Color.appMuted) }
                    ForEach(preview.messages.indices, id: \.self) { index in
                        message(preview.messages[index])
                    }
                } else if let failure {
                    Text(text(failure)).foregroundStyle(Color.appMuted)
                    if isOnline { Button("retry") { tries += 1 } }
                } else {
                    ProgressView("loading_short")
                }
            }
            .padding()
        }
        .background(Color.appGrouped)
        .navigationTitle(title)
        .navigationBarTitleDisplayMode(.inline)
        .task(id: tries) { await load() }
        .onChange(of: isOnline) { if isOnline && preview == nil { tries += 1 } }
    }

    private func message(_ message: ArchivePreview.Message) -> some View {
        let user = message.role == .user
        return VStack(alignment: .leading, spacing: 5) {
            Text(verbatim: user ? text("archive_preview_you") : agentName(agent))
                .font(.caption.bold()).foregroundStyle(Color.appMuted)
            Text(verbatim: message.text).foregroundStyle(Color.appText).textSelection(.enabled)
                .accessibilityIdentifier("archive_preview_message")
        }
        .padding(12)
        .background(user ? Color.appSelected : Color.appBackground, in: .rect(cornerRadius: 14))
        .frame(maxWidth: .infinity, alignment: user ? .trailing : .leading)
    }

    private func load() async {
        failure = nil
        let answer: Answer<ArchivePreview> = await queue.ask { [computer, record] in computer.previewArchived(record, onResult: $0) }
        guard !Task.isCancelled else { return }
        switch answer {
        case .got(let value): preview = value
        case .failed(let result): failure = describe(result)?.id ?? "error_failed"
        }
    }
}
