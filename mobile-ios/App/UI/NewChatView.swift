import AlulaConnection
import AlulaProtocol
import AlulaSync
import SwiftUI

struct NewChatRequest: Identifiable {
    let id = UUID()
    let paired: PairedComputer
    let start: NewChatStart
    let first: NewChatFirst?
}

/// What is chosen before anything else.
enum NewChatFirst {
    case folder, issue
}

private enum Page: Hashable {
    case project
    case folder
    case issue
    case issueText
    case place
    case agent
    case model
    case effort
    case mode
}

struct NewChatView: View {
    let queue: LogicQueue
    let paired: PairedComputer
    private var computer: Computer { paired.computer }
    private var defaultsKey: String { "new_chat.\(paired.id)" }
    let start: NewChatStart
    let first: NewChatFirst?
    /// Gets the new session, once the computer lists it.
    let onOpen: (String) -> Void
    @Environment(\.dismiss) private var dismiss
    @State private var pages: [Page] = []
    /// The project for the issue was chosen.
    @State private var hasProject = false
    @State private var options: StartOptions?
    @State private var chat: NewChat?
    @State private var message = ""
    @State private var branch = ""
    @State private var problem: String?
    @State private var query = ""
    @State private var isFailed = false
    @State private var isStarting = false
    @State private var isAdding = false
    @State private var notice: Notice?

    private var trees: [LocalSession] { chat?.trees(options, computer.observed.sessions) ?? [] }
    private var validPlace: Bool { chat?.validPlace(trees) != false && (chat?.isWorktree != true || options?.canUseWorktree == true) }
    private var isOnline: Bool { computer.observed.status == .online }
    private var images: [LocalImage] { computer.observed.drafts[newChatKey]?.images ?? [] }
    private var trimmed: String { message.trimmingCharacters(in: .whitespacesAndNewlines) }
    private var access: Access { computer.observed.access }
    private var agent: AgentOptions? { options?.agents.first { $0.id == chat?.agent } }
    private var model: Model? { agent?.options.models.first { $0.id == chat?.model } }
    private var mode: PermissionMode? { agent?.modes.first { $0.id == chat?.mode } }

    var body: some View {
        NavigationStack(path: $pages) {
            List {
                Section {
                    TextField("new_chat_placeholder", text: $message, axis: .vertical).lineLimit(3...8).accessibilityLabel("message_label")
                    pictures
                } footer: {
                    if let hint { Text(text(hint)) }
                }
                if isFailed && isOnline { Button("retry") { isFailed = false } }
                if let issue = chat?.issue {
                    IssueCard(issue: issue, page: Page.issueText) { choose { $0.issue = nil } }
                }
                if let options, let chat { summary(options, chat) }
                if chat?.issue != nil {
                    Section("issue_branch") { TextField("issue_branch", text: $branch).textInputAutocapitalization(.never).autocorrectionDisabled() }
                }
                if options != nil && !validPlace { Section { Failure(words: text("reuse_gone")) } }
                if let problem { Section { Failure(words: problem) } }
            }
            .modifier(OptionsPage(title: "new_chat", isEnabled: !isStarting))
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("cancel") { dismiss() } }
                ToolbarItem(placement: .confirmationAction) {
                    Button(isStarting ? "starting" : "start") { send() }.disabled(!canStart)
                }
            }
            .navigationDestination(for: Page.self) { page in
                if let options, let chat { choices(page, options, chat) }
            }
        }
        .interactiveDismissDisabled(!message.isEmpty || !images.isEmpty || isAdding)
        .notice($notice)
        .task(id: isOnline && !isFailed) { await load() }
    }

    private var hint: String? {
        if !isOnline { return "error_offline" }
        if isFailed { return "no_start_options" }
        guard let options else { return "loading_short" }
        return options.projects.isEmpty && chat?.project == nil ? "no_projects" : nil
    }

    private var canStart: Bool {
        options != nil && validPlace && chat?.project != nil && isOnline && !isStarting && !isAdding && !(trimmed.isEmpty && images.isEmpty)
    }

    @ViewBuilder private var pictures: some View {
        if !images.isEmpty {
            ImageStrip(images: images, onRemove: isStarting ? nil : { image in queue.post { [computer] in computer.removeImage(newChatKey, image.id) } })
                // Otherwise a tap anywhere in the row removes a picture.
                .buttonStyle(.borderless)
        }
        if isAdding { Text("adding_images").font(.footnote).foregroundStyle(Color.appMuted) }
        if options?.canUseImages == true, let limits = computer.observed.imageLimits {
            AddImages(
                queue: queue, computer: computer, sessionKey: newChatKey, limits: limits, room: isStarting ? 0 : Int(limits.count) - images.count,
                isAdding: $isAdding, notice: $notice
            )
        }
    }

    @ViewBuilder private func summary(_ options: StartOptions, _ chat: NewChat) -> some View {
        Section {
            ValueRow(label: text("project"), value: chat.project?.name ?? text("choose_folder"), page: Page.project)
            if options.canUseIssues && chat.project != nil {
                ValueRow(label: "Issue", value: chat.issue.map { "#\($0.number)" } ?? text("issue_none_chosen"), page: Page.issue)
            }
            if chat.issue != nil {
                // An issue is always worked on in a worktree of its own.
                LabeledContent("work_in") { Text("new_worktree") }
            } else if options.canUseWorktree || chat.isWorktree || !trees.isEmpty || chat.reuse != nil {
                ValueRow(label: text("work_in"), value: chat.reuse?.session.branch ?? text(chat.isWorktree ? "new_worktree" : "project_folder"), page: Page.place)
            }
            ValueRow(label: text("agent"), value: agentName(chat.agent), page: Page.agent)
            if let agent, !agent.options.models.isEmpty { ValueRow(label: text("model"), value: model?.name ?? text("usual"), page: Page.model) }
            if let model, !model.efforts.isEmpty {
                ValueRow(label: text("effort"), value: model.efforts.first { $0.id == chat.effort }?.name ?? text("usual"), page: Page.effort)
            }
            if let agent, !agent.modes.isEmpty {
                ValueRow(label: text("mode"), value: mode?.name ?? text("usual"), page: Page.mode, isWarning: mode?.fullAuto == true)
            }
        }
    }

    @ViewBuilder private func choices(_ page: Page, _ options: StartOptions, _ chat: NewChat) -> some View {
        switch page {
        case .project: List { projects(options, chat) }.modifier(OptionsPage(title: "project", isEnabled: true))
        case .folder:
            FolderPicker(queue: queue, computer: computer) { choose($0) }
                .modifier(OptionsPage(title: "choose_folder", isEnabled: true))
        case .issue:
            if let project = chat.project {
                IssuePicker(queue: queue, computer: computer, project: project, onChoose: chooseIssue)
                    .modifier(OptionsPage(title: "choose_issue", isEnabled: true))
            }
        case .issueText:
            if let issue = chat.issue { IssueText(issue: issue).modifier(OptionsPage(title: "issue_text", isEnabled: true)) }
        case .place:
            List {
                ChoiceRow(label: text("project_folder"), note: text("project_folder_note"), isChosen: !chat.isWorktree && chat.reuse == nil) {
                    choose {
                        $0.isWorktree = false
                        $0.reuse = nil
                    }
                }
                if options.canUseWorktree {
                    ChoiceRow(label: text("new_worktree"), note: text("new_worktree_note"), isChosen: chat.isWorktree) {
                        choose {
                            $0.isWorktree = true
                            $0.reuse = nil
                        }
                    }
                }
                ForEach(trees) { tree in
                    ChoiceRow(label: tree.session.branch ?? "", note: text("reuse_note"), isChosen: chat.reuse?.key == tree.key) {
                        choose {
                            $0.isWorktree = false
                            $0.reuse = tree
                        }
                    }
                }
            }
            .modifier(OptionsPage(title: "work_in", isEnabled: true))
        case .agent:
            List {
                ForEach(options.agents, id: \.id) { agent in
                    ChoiceRow(label: agentName(agent.id), note: agent.isMissing ? (agent.help.isEmpty ? text("agent_missing") : agent.help) : "", isChosen: agent.id == chat.agent) {
                        choose { $0 = $0.with(agent, access: access) }
                    }
                    .disabled(agent.isMissing)
                }
            }
            .modifier(OptionsPage(title: "agent", isEnabled: true))
        case .model:
            List { ModelChoices(models: agent?.options.models ?? [], current: chat.model) { model in choose { $0 = $0.withModel(model.id, options) } } }
                .modifier(OptionsPage(title: "model", isEnabled: true))
        case .effort:
            List { EffortChoices(efforts: model?.efforts ?? [], current: chat.effort) { effort in choose { $0.effort = effort.id } } }
                .modifier(OptionsPage(title: "effort", isEnabled: true))
        case .mode:
            List { ModeChoices(modes: agent?.modes ?? [], current: chat.mode, access: access) { mode in choose { $0.mode = mode.id } } }
                .modifier(OptionsPage(title: "mode", isEnabled: true))
        }
    }

    @ViewBuilder private func projects(_ options: StartOptions, _ chat: NewChat) -> some View {
        // One that the computer does not list comes from a session or from the folders.
        let own = [chat.project].compactMap { $0 }.filter { one in !options.projects.contains { $0.path == one.path } }
        let all = own + options.projects
        Section {
            NavigationLink(value: Page.folder) { Label("other_folder", systemImage: "folder").foregroundStyle(Color.appText) }
        }
        Section {
            if all.count >= searchedFrom { SearchRow(query: $query) }
            ForEach(all.filter { matches(query, $0.name, $0.path) }, id: \.path) { project in
                ChoiceRow(label: project.name, note: project.path, isChosen: project.path == chat.project?.path) { choose(project) }
            }
        }
    }

    private func choose(_ change: (inout NewChat) -> Void) {
        if var next = chat {
            change(&next)
            // Words that nobody touched go with the issue they are about.
            if next.issue == nil && message == chat?.issue?.ask { message = "" }
            chat = next
        }
        problem = nil
        query = ""
        pages = []
    }

    private func choose(_ project: Project) {
        choose { $0 = $0.withProject(project) }
        // The user came for an issue, and it is known by now of which project.
        if first == .issue && !hasProject && options?.canUseIssues == true { pages = [.issue] }
        hasProject = true
    }

    private func chooseIssue(_ issue: IssueView) {
        if trimmed.isEmpty || message == chat?.issue?.ask { message = issue.ask }
        branch = issue.branch
        choose {
            $0.issue = issue
            $0.reuse = nil
        }
    }

    private func load() async {
        if !isOnline {
            options = nil
            pages = []
            return
        }
        if options != nil || isFailed { return }
        let answer: Answer<StartOptions> = await queue.ask { [computer] in computer.getStartOptions(onResult: $0) }
        if Task.isCancelled { return }
        switch answer {
        case .got(let found):
            options = found
            if chat != nil { return }
            let last = UserDefaults.standard.data(forKey: defaultsKey).flatMap { try? JSONDecoder().decode(ChatDefaults.self, from: $0) }
            chat = firstChoice(found, start, access: access, last: last)
            switch first {
            case .folder: pages = [.project, .folder]
            case .issue: pages = [.project]
            case nil: break
            }
        case .failed(.refused): isFailed = true
        case .failed: break
        }
    }

    private func send() {
        guard var chat else { return }
        chat.branch = branch
        guard let operation = chat.start(trimmed.isEmpty ? text("look_at_images") : trimmed) else { return }
        isStarting = true
        problem = nil
        let sent = chat
        Task {
            defer { isStarting = false }
            let answer: Answer<String> = await queue.ask { [computer] in computer.startSession(operation, onResult: $0) }
            switch answer {
            case .got(let key):
                if let data = try? JSONEncoder().encode(ChatDefaults(sent)) {
                    UserDefaults.standard.set(data, forKey: defaultsKey)
                }
                dismiss()
                onOpen(key)
            case .failed(.stopped(let stop)):
                if stop.why == .changed, let seen = sent.issue {
                    await readAgain(seen, sent)
                } else {
                    problem = fullReason(of: .stopped(stop))
                }
            case .failed(.refused(.notPossible)) where sent.reuse != nil: problem = text("reuse_gone")
            case .failed(let result): notice = whyNotStarted(result, isWorktree: sent.isWorktree || sent.reuse != nil || sent.issue != nil)
            }
        }
    }

    /// Nothing starts from an issue that the user did not see.
    private func readAgain(_ seen: IssueView, _ sent: NewChat) async {
        let project = sent.project?.path ?? ""
        let answer: Answer<IssueView> = await queue.ask { [computer] in computer.getIssue(project, seen.repo, String(seen.number), onResult: $0) }
        switch answer {
        case .got(let issue):
            chat?.issue = issue
            problem = text("issue_changed")
        case .failed(let result): problem = fullReason(of: result, whenMissing: "project_gone")
        }
    }
}

private func whyNotStarted(_ result: ActionResult, isWorktree: Bool) -> Notice? {
    switch result {
    case .refused(.notFound): Notice(id: "project_gone")
    case .refused(.notPossible): Notice(id: isWorktree ? "no_worktree" : "not_started")
    case .refused(.needsComputer) where isWorktree: Notice(id: "setup_unapproved")
    case .refused(.failed): Notice(id: "not_started")
    default: describe(result)
    }
}
