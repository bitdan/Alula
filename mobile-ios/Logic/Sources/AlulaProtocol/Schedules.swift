public struct SchedulePlan: Equatable, Sendable {
    public var name = ""
    public var prompt = ""
    public var project = ""
    public var agent = "Claude"
    public var mode = "default"
    public var model = ""
    public var effort = ""
    public var time = "09:00"
    public var recurrence = "daily"

    public init() {}
}

public struct ScheduleRun: Equatable, Sendable {
    public let at, zone, outcome, session: String
}

public struct ScheduleTask: Identifiable, Equatable, Sendable {
    public let id: String
    public let plan: SchedulePlan
    public let paused, archived: Bool
    public let next: String
    public let runs: [ScheduleRun]
}

public struct Schedules: Equatable, Sendable {
    public let zone: String
    public let tasks: [ScheduleTask]
}

public func decodeSchedules(_ data: JSONValue?) -> Schedules {
    let root = data.fields
    return Schedules(zone: root["zone"].text, tasks: root["tasks"].list.map { task in
        let row = Optional(task).fields
        var plan = SchedulePlan()
        plan.name = row["name"].text
        plan.prompt = row["prompt"].text
        plan.project = row["project"].text
        plan.agent = row["agent"].text
        plan.mode = row["mode"].text
        plan.model = row["model"].text
        plan.effort = row["effort"].text
        plan.time = row["time"].text
        plan.recurrence = row["repeat"].text
        let runs = row["runs"].list.map { run in
            let r = Optional(run).fields
            return ScheduleRun(at: r["at"].text, zone: r["zone"].text, outcome: r["outcome"].text, session: r["session"].text)
        }
        return ScheduleTask(id: row["id"].text, plan: plan, paused: row["paused"].flag,
                            archived: row["archived"].flag, next: row["next"].text, runs: runs)
    })
}
