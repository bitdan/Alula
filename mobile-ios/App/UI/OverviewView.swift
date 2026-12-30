import AlulaProtocol
import AlulaSync
import SwiftUI

/// The computer says nothing when this changes.
private let quotaAskedEvery = Duration.seconds(60)
/// In percent.
private let few = 10

/// How many sessions wait for the user, on all computers.
@MainActor
func waiting(on state: PairedState) -> Int {
    state.computers.reduce(0) { sum, paired in sum + paired.computer.observed.sessions.count { !$0.isGone && $0.session.needsUser } }
}

/// What happens on all computers. Everything comes from what the sessions say already, except for the quota.
struct OverviewView: View {
    private struct MovingFile: Identifiable {
        let paired: PairedComputer
        let record: TransferRecord

        var id: String { "\(paired.id)/\(record.id)" }
    }

    let queue: LogicQueue
    let state: PairedState
    let ways: ChatWays

    var body: some View {
        let overviews = Dictionary(uniqueKeysWithValues: state.computers.map { ($0.id, Overview($0.computer.observed.sessions)) })
        let waiting = mixed(state.computers) { overviews[$0.id]?.waiting ?? [] }
        let running = mixed(state.computers) { overviews[$0.id]?.running ?? [] }
        let finished = mixed(state.computers) { overviews[$0.id]?.finished ?? [] }
        let moving = state.computers.flatMap { paired in
            paired.computer.transfers.observed.records.filter { $0.state == .moving }.map { MovingFile(paired: paired, record: $0) }
        }
        TimelineView(.periodic(from: .now, by: 30)) { time in
            ScrollView {
                VStack(alignment: .leading, spacing: 10) {
                    if waiting.isEmpty {
                        Text("overview_calm").font(.subheadline).foregroundStyle(Color.appMuted).padding(.horizontal, 6)
                    } else {
                        OverviewTitle(title: "waiting_for_you", count: waiting.count)
                        ForEach(waiting) { WaitingCard(queue: queue, one: $0, showsComputer: isSeveral, now: time.date, ways: ways) }
                    }
                    ForEach(state.computers) { ScheduleEntry(queue: queue, paired: $0, ways: ways) }
                    if !running.isEmpty || !moving.isEmpty {
                        OverviewTitle(title: "overview_running", count: running.count + moving.count)
                        OverviewGroup {
                            ForEach(running) { SessionLine(one: $0, showsComputer: isSeveral, now: time.date, ways: ways) }
                            ForEach(moving) { FileLine(paired: $0.paired, record: $0.record, ways: ways) }
                        }
                    }
                    if !finished.isEmpty {
                        OverviewTitle(title: "overview_finished")
                        OverviewGroup {
                            ForEach(finished) { SessionLine(one: $0, showsComputer: isSeveral, now: time.date, ways: ways) }
                        }
                    }
                    OverviewTitle(title: "overview_quota")
                    ForEach(state.computers) { QuotaCard(queue: queue, paired: $0, showsComputer: isSeveral, now: time.date) }
                }
                .padding(.horizontal, 12)
                .padding(.bottom, 16)
            }
            .scrollDismissesKeyboard(.interactively)
        }
        .background(Color.appGrouped)
        .navigationTitle("overview")
    }

    private var isSeveral: Bool { state.computers.count > 1 }
}

private struct OverviewTitle: View {
    let title: LocalizedStringKey
    var count: Int?

    var body: some View {
        HStack(spacing: 8) {
            Text(title).font(.subheadline.weight(.semibold)).accessibilityAddTraits(.isHeader)
            if let count { Text(verbatim: String(count)).font(.footnote).foregroundStyle(Color.appMuted) }
        }
        .padding(.horizontal, 6)
        .padding(.top, 10)
    }
}

/// Several rows on one card.
private struct OverviewGroup<Content: View>: View {
    @ViewBuilder let content: Content

    var body: some View {
        VStack(spacing: 0) { content }.background(Color.appSurface, in: .rect(cornerRadius: 14))
    }
}

@MainActor
private func place(of one: PlacedSession, showsComputer: Bool) -> String {
    let session = one.local.session
    return [session.project?.name ?? session.folder, showsComputer ? computerName(one.paired) : ""].filter { !$0.isEmpty }.joined(separator: " · ")
}

/// With everything that has to be decided on, so that nobody has to open the session for it.
private struct WaitingCard: View {
    let queue: LogicQueue
    let one: PlacedSession
    let showsComputer: Bool
    let now: Date
    let ways: ChatWays

    var body: some View {
        let session = one.local.session
        VStack(alignment: .leading, spacing: 10) {
            Button { ways.onOpen(one.id) } label: {
                ChatRow(
                    title: session.title, time: describeAgo(session.placedAt, now: now),
                    line: "\(place(of: one, showsComputer: showsComputer)) · \(agentName(session.agent))"
                ) {
                    AgentAvatar(local: one.local)
                } ends: {
                    EmptyView()
                }
            }
            .buttonStyle(.plain)
            ForEach(session.cards, id: \.id) { CardView(queue: queue, computer: one.paired.computer, sessionKey: one.local.key, card: $0) }
            if one.paired.computer.observed.access == .read { Text("read_only").font(.footnote).foregroundStyle(Color.appMuted) }
        }
        .padding(10)
        .background(Color.appSurface, in: .rect(cornerRadius: 14))
    }
}

private struct SessionLine: View {
    let one: PlacedSession
    let showsComputer: Bool
    let now: Date
    let ways: ChatWays

    var body: some View {
        let session = one.local.session
        let place = place(of: one, showsComputer: showsComputer)
        let said = sessionLine(one.local)
        Button { ways.onOpen(one.id) } label: {
            VStack(spacing: 8) {
                ChatRow(
                    title: session.title, time: describeAgo(session.placedAt, now: now),
                    line: said.isEmpty ? "\(place) · \(agentName(session.agent))" : text("line_in", place, said), lineColor: lineColor(of: one.local)
                ) {
                    AgentAvatar(local: one.local)
                } ends: {
                    EmptyView()
                }
                // The one that is being done is not done yet.
                if case .step(let step, let steps, _) = ChatProgress(session), steps > 0 { Bar(share: Double(step - 1) / Double(steps)).padding(.leading, 51) }
            }
            .padding(10)
        }
        .buttonStyle(.plain)
    }
}

private struct FileLine: View {
    let paired: PairedComputer
    let record: TransferRecord
    let ways: ChatWays

    var body: some View {
        if case .file(let file, let size, _) = record.item.content {
            let share = size > 0 ? Double(record.item.have) / Double(size) : 0
            Button { ways.onOpen(.computer(paired.id)) } label: {
                VStack(spacing: 8) {
                    ChatRow(
                        title: safeFileName(file), time: "\(Int(share * 100))%",
                        line: text(record.item.isIncoming ? "file_from" : "file_to", computerName(paired), size.formatted(.byteCount(style: .file)))
                    ) {
                        ComputerAvatar(paired: paired)
                    } ends: {
                        EmptyView()
                    }
                    Bar(share: share).padding(.leading, 51)
                }
                .padding(10)
            }
            .buttonStyle(.plain)
        }
    }
}

/// The words next to it say the same.
private struct Bar: View {
    let share: Double
    var color = Color.appAccent

    var body: some View {
        ProgressView(value: min(max(share, 0), 1)).tint(color).accessibilityHidden(true)
    }
}

private struct QuotaCard: View {
    let queue: LogicQueue
    let paired: PairedComputer
    let showsComputer: Bool
    let now: Date
    @State private var quotas: [Quota]?
    @Environment(\.scenePhase) private var phase

    var body: some View {
        let isOnline = paired.computer.observed.status == .online
        VStack(alignment: .leading, spacing: 14) {
            if showsComputer { Text(verbatim: computerName(paired)).font(.footnote).foregroundStyle(Color.appMuted) }
            if let quotas {
                if quotas.isEmpty { hint("quota_none") }
                ForEach(quotas, id: \.agent) { QuotaRow(quota: $0, now: now) }
            } else {
                hint(isOnline ? "loading_short" : "quota_offline")
            }
        }
        .padding(14)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(Color.appSurface, in: .rect(cornerRadius: 14))
        .task(id: isOnline && phase == .active) {
            while isOnline && phase == .active && !Task.isCancelled {
                let answer: Answer<[Quota]> = await queue.ask { [computer = paired.computer] in computer.getQuotas(onResult: $0) }
                if case .got(let found) = answer { quotas = found }
                try? await Task.sleep(for: quotaAskedEvery)
            }
        }
    }

    private func hint(_ key: LocalizedStringKey) -> some View {
        Text(key).font(.subheadline).foregroundStyle(Color.appMuted)
    }
}

private struct QuotaRow: View {
    let quota: Quota
    let now: Date

    var body: some View {
        // The one that ends first counts.
        if let first = quota.windows.first {
            let isLow = first.left <= few
            VStack(alignment: .leading, spacing: 6) {
                HStack {
                    Text(verbatim: agentName(quota.agent)).fontWeight(.medium)
                    Spacer()
                    Text(verbatim: describe(first)).font(.footnote).foregroundStyle(isLow ? Color.appDanger : .appMuted)
                }
                Bar(share: Double(first.left) / 100, color: isLow ? .appDanger : .appAccent)
                ForEach(quota.windows.dropFirst(), id: \.name) { Text(verbatim: describe($0)).font(.footnote).foregroundStyle(Color.appMuted) }
            }
        }
    }

    private func describe(_ window: QuotaWindow) -> String {
        let left = text("quota_window", window.name, window.left)
        guard let resets = window.resets else { return left }
        let minutes = (resets - Int64(now.timeIntervalSince1970 * 1000)) / 60_000
        if minutes < 1 { return left }
        let when = if minutes < 60 {
            text("resets_minutes", minutes)
        } else if minutes < 48 * 60 {
            text("resets_hours", minutes / 60)
        } else {
            text("resets_days", minutes / (24 * 60))
        }
        return "\(left) · \(when)"
    }
}
