import AlulaConnection
import AlulaProtocol
import AlulaSync
import SwiftUI

private enum Page: Hashable {
    case agent
    case model
    case effort
}

private let agents = ["claude", "codex", "antigravity"]

/// Agent, model, effort and permissions of a session, and what the menu in the list offers.
struct SessionOptionsView: View {
    let queue: LogicQueue
    let computer: Computer
    let sessionKey: String
    let session: Session
    /// Closes this first, then goes to another session.
    let onOpen: (String) -> Void
    /// The history cannot go along: start an empty one with this agent.
    let onNewChat: (String) -> Void
    /// Closes this first, too: it may ask something.
    let onAction: (SessionAction) -> Void
    @Environment(\.dismiss) private var dismiss
    @State private var pages: [Page] = []
    @State private var options: ModelOptions?
    @State private var isChanging = false
    @State private var notice: Notice?

    private var isOnline: Bool { computer.observed.status == .online }
    private var efforts: [Effort] { options?.models.first { $0.id == options?.model }?.efforts ?? [] }

    var body: some View {
        NavigationStack(path: $pages) {
            List { main }
                .modifier(OptionsPage(title: "session_options", isEnabled: isEnabled))
                .toolbar { ToolbarItem(placement: .confirmationAction) { Button("close") { dismiss() } } }
                .navigationDestination(for: Page.self) { page in
                    switch page {
                    case .agent: List { agentRows }.modifier(OptionsPage(title: "agent", isEnabled: isEnabled))
                    case .model:
                        List { ModelChoices(models: options?.models ?? [], current: options?.model) { change(model: $0.id) } }
                            .modifier(OptionsPage(title: "model", isEnabled: isEnabled))
                    case .effort:
                        List { EffortChoices(efforts: efforts, current: options?.effort) { change(effort: $0.id) } }
                            .modifier(OptionsPage(title: "effort", isEnabled: isEnabled))
                    }
                }
        }
        .presentationDetents([.medium, .large])
        .notice($notice)
        .task(id: ModelQuestion(model: session.model, effort: session.effort, isOnline: isOnline)) { await askForModels() }
    }

    private var isEnabled: Bool { computer.observed.access != .read && isOnline && !isChanging }

    @ViewBuilder private var main: some View {
        if let model = session.model {
            Section {
                ValueRow(label: text("agent"), value: agentName(session.agent), page: Page.agent)
                ValueRow(label: text("model"), value: model.isEmpty ? text("usual") : model, page: Page.model)
                if !session.effort.isEmpty || !efforts.isEmpty {
                    ValueRow(label: text("effort"), value: session.effort.isEmpty ? text("usual") : session.effort, page: Page.effort).disabled(efforts.isEmpty)
                }
            }
        }
        ModeChoices(modes: session.modes, current: session.mode, access: computer.observed.access) { choose($0) }
        Section {
            Toggle("mute", isOn: Binding { session.muted } set: { isMuted in run { await act { $0.setMuted($1, isMuted, onResult: $2) } } })
        } footer: {
            Text("mute_hint")
        }
        manage
    }

    /// The menu of the list again, for whoever does not know about it. Muting has its own switch, and what is on the screen counts as seen.
    @ViewBuilder private var manage: some View {
        let offered = actionsFor(session, access: computer.observed.access, isInView: true).filter { ![.mute, .unmute, .markSeen].contains($0) }
        if !offered.isEmpty {
            Section {
                ForEach(offered, id: \.self) { action in
                    Button(name(of: action)) { onAction(action) }.foregroundStyle(action.isDangerous ? Color.appDanger : .appText)
                }
            } footer: {
                if [.running, .asking, .preparing].contains(session.state) && !offered.contains(.delete) { Text("stop_first") }
            }
        }
    }

    private var agentRows: some View {
        ForEach(agents, id: \.self) { agent in
            let isCurrent = agent == session.agent
            let note = isCurrent ? "" : text(session.carry.contains(agent) ? "carries" : "starts_empty")
            ChoiceRow(label: agentName(agent), note: note, isChosen: isCurrent) { choose(agent: agent) }
        }
    }

    private func run(_ action: @escaping @MainActor () async -> Void) {
        isChanging = true
        Task {
            await action()
            isChanging = false
        }
    }

    private func act(
        _ action: @escaping @LogicActor @Sendable (Computer, String, @escaping @LogicActor (ActionResult) -> Void) -> Void
    ) async {
        let result: ActionResult = await queue.ask { [computer, sessionKey] in action(computer, sessionKey, $0) }
        notice = describe(result)
        if result == .done { pages = [] }
    }

    private func change(model: String? = nil, effort: String? = nil) {
        run { await act { $0.setModel($1, model: model, effort: effort, onResult: $2) } }
    }

    private func choose(_ mode: PermissionMode) {
        if mode.id == session.mode { return }
        run {
            let result: ActionResult = await queue.ask { [computer, sessionKey] in computer.setMode(sessionKey, mode.id, onResult: $0) }
            notice = result == .refused(.failed) ? Notice(id: "mode_not_changed") : describe(result)
        }
    }

    private func choose(agent: String) {
        if agent == session.agent {
            pages = []
        } else if !session.carry.contains(agent) {
            onNewChat(agent)
        } else {
            run {
                let answer: Answer<String> = await queue.ask { [computer, sessionKey] in computer.carrySession(sessionKey, agent, onResult: $0) }
                switch answer {
                case .got(let key): onOpen(key)
                case .failed(let result): notice = describe(result)
                }
            }
        }
    }

    private struct ModelQuestion: Equatable {
        let model: String?
        let effort: String
        let isOnline: Bool
    }

    /// Asked again when the choice changed, and as long as the agent has not said what there is.
    private func askForModels() async {
        if session.model == nil || !isOnline { return }
        while !Task.isCancelled {
            let answer: Answer<ModelOptions> = await queue.ask { [computer, sessionKey] in computer.getModelOptions(sessionKey, onResult: $0) }
            if Task.isCancelled { return }
            if case .got(let found) = answer { options = found }
            if options?.models.isEmpty == false { return }
            try? await Task.sleep(for: .seconds(2))
        }
    }
}

struct OptionsPage: ViewModifier {
    let title: String
    let isEnabled: Bool

    func body(content: Content) -> some View {
        content
            .disabled(!isEnabled)
            .scrollContentBackground(.hidden)
            .background(Color.appGrouped)
            .navigationTitle(text(title))
            .navigationBarTitleDisplayMode(.inline)
    }
}
