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
    @State private var presented = false

    var body: some View {
        if paired.computer.observed.access != .read {
            Button { presented = true } label: {
                HStack {
                    Label("sched_title", systemImage: "calendar.badge.clock")
                    Text(computerName(paired)).foregroundStyle(.secondary)
                    Spacer()
                    Image(systemName: "chevron.right")
                }.padding(.vertical, 8)
            }
            .sheet(isPresented: $presented) {
                ScheduleList(queue: queue, paired: paired) { key in
                    presented = false
                    ways.onOpen(.session(computer: paired.id, key: key))
                }
            }
        }
    }
}

private struct ScheduleList: View {
    let queue: LogicQueue
    let paired: PairedComputer
    let show: (String) -> Void
    @Environment(\.dismiss) private var dismiss
    @State private var data: Schedules?
    @State private var failure = ""
    @State private var busy = false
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
                    Button("sched_add") { edit(nil) }.disabled(busy)
                    if data.tasks.isEmpty { Text("sched_empty") }
                    ForEach(data.tasks) { task in
                        Section {
                            taskDetails(task)
                            if let first = task.runs.first { runLink(first) }
                            if task.runs.count > 1 {
                                DisclosureGroup("sched_history") {
                                    ForEach(task.runs.indices.dropFirst(), id: \.self) { i in runLink(task.runs[i]) }
                                }
                            }
                        }
                    }
                }
            }
            .navigationTitle("sched_title")
            .navigationBarTitleDisplayMode(.inline)
            .interactiveDismissDisabled(draft != nil)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    if draft == nil { Button("sched_close") { dismiss() } }
                    else { Button("sched_cancel") { draft = nil; failure = "" }.disabled(busy) }
                }
                ToolbarItem(placement: .confirmationAction) {
                    if let draft {
                        Button("sched_save") { request(editing == nil ? "create" : "edit", id: editing, plan: draft) }
                            .disabled(busy || [draft.prompt, draft.project, draft.time].contains { $0.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty })
                    } else {
                        Button("sched_refresh") { request("list") }.disabled(busy)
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

    @ViewBuilder private func taskDetails(_ task: ScheduleTask) -> some View {
        let p = task.plan
        let restricted = ["full-access", "bypassPermissions"].contains(p.mode)
        let active = task.runs.contains { ["Running", "Asking"].contains($0.outcome) }
        VStack(alignment: .leading, spacing: 5) {
            Text(p.name.isEmpty ? p.prompt : p.name).font(.headline).lineLimit(2)
            Text(p.time + "  ·  " + scheduleLabel(p.recurrence)).font(.headline).foregroundStyle(Color.accentColor)
            Text([p.agent, scheduleLabel(p.mode), p.model, p.effort].filter { !$0.isEmpty }.joined(separator: " · ")).font(.subheadline)
            DisclosureGroup("sched_prompt") { Text(p.prompt).font(.body).textSelection(.enabled) }
            Text(p.project).font(.footnote).foregroundStyle(.secondary)
            if task.archived { Text("sched_archived") }
            if task.paused { Text("sched_paused") }
            if !task.paused && !task.next.isEmpty { Text(String(localized: "sched_next") + " · " + task.next) }
            if restricted { Text("sched_computer") }
        }
        HStack {
            if !restricted || !task.paused {
                Button { request(task.paused ? "resume" : "pause", id: task.id) } label: {
                    if task.paused { Text("sched_resume") } else { Text("sched_pause") }
                }
            }
            if !restricted {
                Button("sched_run") { request("run", id: task.id) }.disabled(active)
                Button("sched_edit") { edit(task) }
            }
        }.buttonStyle(.borderless).disabled(busy)
    }

    @ViewBuilder private func runLink(_ run: ScheduleRun) -> some View {
        let line = scheduleLabel(run.outcome) + " · " + run.at + " " + run.zone
        if let local = paired.computer.observed.sessions.first(where: { !$0.isGone && $0.session.id == run.session }) {
            Button(line + " ›") { show(local.key) }
        } else { Text(line) }
    }
}

private struct ScheduleEditor: View {
    @Binding var plan: SchedulePlan

    var body: some View {
        Section {
            TextField("sched_name", text: $plan.name)
            TextField("sched_project", text: $plan.project).textInputAutocapitalization(.never).autocorrectionDisabled()
            TextField("sched_prompt", text: $plan.prompt, axis: .vertical).lineLimit(3...10)
        }
        Section {
            TextField("sched_time", text: $plan.time)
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
