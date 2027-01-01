import AlulaProtocol
import AlulaSync
import SwiftUI

private func scheduleLabel(_ value: String) -> String {
    switch value {
    case "daily": String(localized: "sched_daily")
    case "weekdays": String(localized: "sched_weekdays")
    case "once": String(localized: "sched_once")
    case "weekly": String(localized: "sched_weekly")
    case "weekly:1": String(localized: "sched_day1")
    case "weekly:2": String(localized: "sched_day2")
    case "weekly:3": String(localized: "sched_day3")
    case "weekly:4": String(localized: "sched_day4")
    case "weekly:5": String(localized: "sched_day5")
    case "weekly:6": String(localized: "sched_day6")
    case "weekly:7": String(localized: "sched_day7")
    case "default": String(localized: "sched_default")
    case "plan": String(localized: "sched_plan")
    case "acceptEdits": String(localized: "sched_edits")
    case "read-only": String(localized: "sched_read")
    case "auto": String(localized: "sched_auto")
    case "Running": String(localized: "sched_running")
    case "Asking": String(localized: "sched_asking")
    case "Done": String(localized: "sched_done")
    case "Failed": String(localized: "sched_failed")
    case "Missed": String(localized: "sched_missed")
    case "Busy": String(localized: "sched_busy")
    case "Interrupted": String(localized: "sched_interrupted")
    default: value.hasPrefix("once:") ? String(value.dropFirst(5)) : value
    }
}

struct ScheduleEntry: View {
    let queue: LogicQueue
    let paired: PairedComputer
    let ways: ChatWays
    let several: Bool
    @State private var presented = false
    @State private var data: Schedules?
    @State private var selected: String?

    var body: some View {
        if paired.computer.observed.access != .read {
            Section {
                ForEach(data?.tasks.filter { !$0.archived } ?? []) { task in
                    Button {
                        selected = task.id
                        presented = true
                    } label: {
                        homeRow(task)
                    }.buttonStyle(.plain)
                }
            } header: {
                HStack {
                    Text("sched_title")
                    if several { Text(computerName(paired)).lineLimit(1) }
                    Spacer()
                    Button("sched_manage") { selected = nil; presented = true }
                }.textCase(nil)
            }
            .task(id: paired.computer.observed.status == .online && !presented) {
                guard paired.computer.observed.status == .online, !presented else { return }
                while !Task.isCancelled {
                    let answer: Answer<Schedules> = await queue.ask { [computer = paired.computer] in
                        computer.schedules(action: "list", id: nil, plan: nil, onResult: $0)
                    }
                    if !Task.isCancelled, case .got(let value) = answer { data = value }
                    try? await Task.sleep(for: .seconds(30))
                }
            }
            .sheet(isPresented: $presented) {
                ScheduleList(queue: queue, paired: paired, data: $data, selected: $selected) { key in
                    presented = false
                    ways.onOpen(.session(computer: paired.id, key: key))
                }
            }
        }
    }

    private func homeRow(_ task: ScheduleTask) -> some View {
        let p = task.plan
        let project = p.project.split { $0 == "/" || $0 == "\\" }.last.map(String.init) ?? p.project
        let outcome = task.runs.first?.outcome
        let status = outcome.map(scheduleLabel) ?? String(localized: "sched_never")
        return ChatRow(title: p.name.isEmpty ? p.prompt : p.name,
                       time: task.paused ? String(localized: "sched_paused") : p.time,
                       line: project + " · " + status,
                       lineColor: ["Failed", "Asking", "Interrupted"].contains(outcome ?? "") ? .appWarning : .appMuted) {
            Image(systemName: "clock").foregroundStyle(.white).frame(width: 42, height: 42)
                .background(Color(red: 0.19, green: 0.47, blue: 0.44), in: RoundedRectangle(cornerRadius: 11))
        } ends: { EmptyView() }
    }
}

private struct ScheduleList: View {
    let queue: LogicQueue
    let paired: PairedComputer
    @Binding var data: Schedules?
    @Binding var selected: String?
    let show: (String) -> Void
    @Environment(\.dismiss) private var dismiss
    @State private var failure = ""
    @State private var busy = false
    @State private var archived = false
    @State private var project = ""
    @State private var query = ""

    private func matches(_ task: ScheduleTask) -> Bool {
        let p = task.plan
        let term = query.trimmingCharacters(in: .whitespacesAndNewlines)
        return task.archived == archived && (project.isEmpty || project == p.project) && (term.isEmpty ||
            [p.name, p.project, p.prompt, p.agent].contains { $0.localizedCaseInsensitiveContains(term) })
    }

    @State private var editing: String?
    @State private var draft: SchedulePlan?

    var body: some View {
        NavigationStack {
            List {
                if let data { Text(computerName(paired) + " · " + data.zone).font(.footnote) }
                if busy && (data == nil || draft != nil) { ProgressView() }
                if !failure.isEmpty { Text(failure).foregroundStyle(.red) }
                if let plan = Binding($draft) {
                    ScheduleEditor(plan: plan).disabled(busy)
                } else if let data {
                    if let detail = data.tasks.first(where: { $0.id == selected }) {
                        Section {
                            summary(detail)
                            taskDetails(detail)
                        }
                        Section("sched_history") {
                            ForEach(detail.runs.indices, id: \.self) { i in runLink(detail.runs[i]) }
                        }
                    } else {
                        Picker("sched_title", selection: $archived) {
                            Text("sched_current").tag(false)
                            Text("sched_archived").tag(true)
                        }.pickerStyle(.segmented)
                        let projects = Set(data.tasks.map { $0.plan.project }).sorted()
                        HStack {
                            TextField("sched_search", text: $query)
                            if projects.count > 1 || !project.isEmpty {
                                Menu {
                                    Button("sched_all_projects") { project = "" }
                                    ForEach(projects, id: \.self) { path in
                                        Button(path) { project = path }
                                    }
                                } label: {
                                    if project.isEmpty { Text("sched_all_projects") }
                                    else { Text(project).lineLimit(1).truncationMode(.head) }
                                }.frame(maxWidth: 140)
                            }
                        }
                        let tasks = data.tasks.filter(matches)
                        if data.tasks.isEmpty { Text("sched_empty") }
                        else if tasks.isEmpty { Text("sched_none") }
                        ForEach(tasks) { task in summary(task) }
                    }
                }
            }
            .navigationTitle(draft == nil ? String(localized: "sched_title") : (editing == nil ? String(localized: "sched_add") : String(localized: "sched_edit")))
            .navigationBarTitleDisplayMode(.inline)
            .interactiveDismissDisabled(draft != nil)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    if draft == nil {
                        Button {
                            if selected != nil { selected = nil } else { dismiss() }
                        } label: { Label("sched_close", systemImage: "chevron.left") }
                    }
                    else { Button("sched_cancel") { draft = nil; failure = "" }.disabled(busy) }
                }
                ToolbarItem(placement: .confirmationAction) {
                    if let draft {
                        Button("sched_save") { request(editing == nil ? "create" : "edit", id: editing, plan: draft) }
                            .disabled(busy || [draft.prompt, draft.project, draft.time].contains { $0.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty })
                    } else {
                        HStack {
                            Button { request("list") } label: { Label("sched_refresh", systemImage: "arrow.clockwise") }
                            if selected == nil {
                                Button { edit(nil) } label: { Label("sched_add", systemImage: "plus") }.disabled(data == nil)
                            }
                        }.labelStyle(.iconOnly).disabled(busy)
                    }
                }
            }
            .task {
                request("list")
                while !Task.isCancelled {
                    do { try await Task.sleep(for: .seconds(5)) } catch { return }
                    if draft == nil && failure.isEmpty { request("list") }
                }
            }
        }
    }

    private func edit(_ task: ScheduleTask?) {
        failure = ""
        editing = task?.id
        draft = task?.plan ?? SchedulePlan()
    }

    private func request(_ action: String, id: String? = nil, plan: SchedulePlan? = nil) {
        guard !busy else { return }
        busy = true
        failure = ""
        Task {
            defer { busy = false }
            let answer: Answer<Schedules> = await queue.ask { [computer = paired.computer] in
                computer.schedules(action: action, id: id, plan: plan, onResult: $0)
            }
            switch answer {
            case .got(let result):
                data = result
                if plan != nil { draft = nil }
            case .failed(let result): failure = fullReason(of: result)
            }
        }
    }

    private func summary(_ task: ScheduleTask) -> some View {
        let p = task.plan
        let restricted = ["full-access", "bypassPermissions"].contains(p.mode)
        let project = p.project.split { $0 == "/" || $0 == "\\" }.last.map(String.init) ?? p.project
        let last = task.runs.first
        let status = last.map { scheduleLabel($0.outcome) + " · " + $0.at } ?? String(localized: "sched_never")
        let result = last?.outcome ?? ""
        let color: Color = result == "Done" ? .green : ["Failed", "Interrupted"].contains(result) ? .red :
            (["Running", "Asking"].contains(result) ? .accentColor : .secondary)
        return HStack {
            Button {
                selected = task.id
            } label: {
                VStack(alignment: .leading, spacing: 5) {
                    Text(p.name.isEmpty ? p.prompt : p.name).font(.headline).lineLimit(selected == nil ? 2 : nil)
                    Text([p.time, scheduleLabel(p.recurrence), project, p.agent].joined(separator: " · "))
                        .font(.footnote).foregroundStyle(.secondary)
                    Text((task.paused ? String(localized: "sched_paused") + " · " : "") + status)
                        .font(.caption.weight(.medium)).foregroundStyle(color)
                }.frame(maxWidth: .infinity, alignment: .leading).contentShape(Rectangle())
            }.buttonStyle(.plain).disabled(selected != nil)
            if (!restricted || !task.paused) && (task.paused || !task.next.isEmpty) {
                Toggle(isOn: Binding(get: { !task.paused }, set: { value in
                    request(value ? "resume" : "pause", id: task.id)
                })) {
                    Text((task.paused ? String(localized: "sched_resume") : String(localized: "sched_pause"))
                        + " " + (p.name.isEmpty ? p.prompt : p.name))
                }.labelsHidden().disabled(busy)
            }

        }
    }

    @ViewBuilder private func taskDetails(_ task: ScheduleTask) -> some View {
        let p = task.plan
        let restricted = ["full-access", "bypassPermissions"].contains(p.mode)
        let active = task.runs.contains { ["Running", "Asking"].contains($0.outcome) }
        VStack(alignment: .leading, spacing: 5) {
            Text([p.agent, scheduleLabel(p.mode), p.model, p.effort].filter { !$0.isEmpty }.joined(separator: " · ")).font(.subheadline)
            DisclosureGroup("sched_prompt") { Text(p.prompt).font(.body).textSelection(.enabled) }
            Text(p.project).font(.footnote).foregroundStyle(.secondary)
            if task.archived { Text("sched_archived") }
            if task.paused { Text("sched_paused") }
            if !task.paused && !task.next.isEmpty { Text(String(localized: "sched_next") + " · " + task.next) }
            if restricted { Text("sched_computer") }
        }
        HStack {
            if !restricted {
                Button("sched_run") { request("run", id: task.id) }.disabled(active)
                Button("sched_edit") { edit(task) }
            }
        }.buttonStyle(.bordered).disabled(busy)
    }

    @ViewBuilder private func runLink(_ run: ScheduleRun) -> some View {
        let line = HStack {
            Text(scheduleLabel(run.outcome)).foregroundStyle(run.outcome == "Done" ? Color.green : Color.primary)
            Spacer()
            VStack(alignment: .trailing) {
                Text(run.at).font(.subheadline).monospacedDigit()
                Text(run.zone).font(.caption).foregroundStyle(.secondary)
            }
        }
        if let local = paired.computer.observed.sessions.first(where: { !$0.isGone && $0.session.id == run.session }) {
            Button { show(local.key) } label: { HStack { line; Image(systemName: "chevron.right").font(.caption) } }
        } else { line }
    }
}

private struct ScheduleEditor: View {
    @Binding var plan: SchedulePlan

    // The host interprets the selected wall time in its own time zone.
    private var clock: Binding<Date> {
        var calendar = Calendar(identifier: .gregorian)
        calendar.timeZone = TimeZone(secondsFromGMT: 0)!
        let fixed = calendar
        return Binding(get: {
            let parts = plan.time.split(separator: ":").compactMap { Int($0) }
            let minutes = parts.count == 2 ? parts[0] * 60 + parts[1] : 540
            return Date(timeIntervalSince1970: Double(minutes * 60))
        }, set: { date in
            plan.time = String(format: "%02d:%02d", fixed.component(.hour, from: date), fixed.component(.minute, from: date))
        })
    }

    var body: some View {
        Section {
            TextField("sched_name", text: $plan.name)
            TextField("sched_project", text: $plan.project).textInputAutocapitalization(.never).autocorrectionDisabled()
            Text("sched_prompt").font(.caption).foregroundStyle(.secondary)
            TextField("", text: $plan.prompt, axis: .vertical).lineLimit(3...10).accessibilityLabel("sched_prompt")
        }
        Section {
            DatePicker("sched_time", selection: clock, displayedComponents: .hourAndMinute)
                .environment(\.timeZone, TimeZone(secondsFromGMT: 0)!)
            Picker("sched_repeat", selection: Binding(get: { String(plan.recurrence.prefix { $0 != ":" }) }, set: { value in
                plan.recurrence = value == "weekly" ? "weekly:1" : value == "once" ? "once:" : value
            })) {
                ForEach(["daily", "weekdays", "weekly", "once"], id: \.self) { Text(scheduleLabel($0)).tag($0) }
            }
            if plan.recurrence.hasPrefix("weekly:") {
                Picker("sched_weekly", selection: $plan.recurrence) {
                    ForEach(1...7, id: \.self) { day in Text(scheduleLabel("weekly:\(day)")).tag("weekly:\(day)") }
                }
            }
            if plan.recurrence.hasPrefix("once:") {
                TextField("sched_date", text: Binding(get: { String(plan.recurrence.dropFirst(5)) }, set: { plan.recurrence = "once:" + $0 }))
            }
        }
        Section {
            Picker("sched_agent", selection: $plan.agent) {
                ForEach(["Claude", "Codex"], id: \.self) { Text(verbatim: $0).tag($0) }
            }.onChange(of: plan.agent) {
                plan.mode = plan.agent == "Claude" ? "default" : "read-only"
                plan.model = ""
                plan.effort = ""
            }
            Picker("sched_mode", selection: $plan.mode) {
                ForEach(plan.agent == "Claude" ? ["default", "plan", "acceptEdits"] : ["read-only", "plan", "auto"], id: \.self) {
                    Text(scheduleLabel($0)).tag($0)
                }
            }
            TextField("sched_model", text: $plan.model).textInputAutocapitalization(.never).autocorrectionDisabled()
            TextField("sched_effort", text: $plan.effort).textInputAutocapitalization(.never).autocorrectionDisabled()
        }
    }
}
