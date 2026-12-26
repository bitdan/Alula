import AlulaConnection
import AlulaProtocol
import AlulaSync
import SwiftUI

/// Asks when it is first shown, and again once the connection is back. What `renews` is also asked for when `reason` changes.
struct Asked<Value: Sendable, Reason: Equatable & Sendable, Content: View>: View {
    private struct Question: Equatable {
        let isOnline: Bool
        let reason: Reason?
        let tries: Int
    }

    let queue: LogicQueue
    let computer: Computer
    let reason: Reason?
    var renews = false
    var whenMissing = "file_missing"
    var loading = "loading_short"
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
                    Text(text(failure ?? loading)).font(.subheadline).foregroundStyle(Color.appMuted)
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
        case .failed(let result): failure = fullReason(of: result, whenMissing: whenMissing)
        }
    }
}
