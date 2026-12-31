public struct DesktopUpdate: Equatable, Sendable {
    public let current, target, state, progress, notes: String
}

public func decodeDesktopUpdate(_ data: JSONValue?) -> DesktopUpdate {
    let root = data.fields
    return DesktopUpdate(current: root["current"].text, target: root["target"].text,
                         state: root["state"].text, progress: root["progress"].text, notes: root["notes"].text)
}
