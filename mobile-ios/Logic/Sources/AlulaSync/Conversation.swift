import AlulaProtocol

/// This device's copy of the end of one conversation. Entries are in order of `at`.
public struct Conversation: Equatable, Sendable {
    public var gen: String
    public var rev: Int64
    public var more: Bool
    public var entries: [Entry]
}

/// The answer to `session.open`. Nil means the copy cannot take it: open again without one.
func applyOpened(_ current: Conversation?, _ update: EntriesUpdate) -> Conversation? {
    if update.reset { return Conversation(gen: update.gen, rev: update.rev, more: update.more, entries: update.entries) }
    guard var next = current, next.gen == update.gen else { return nil }
    next.rev = max(next.rev, update.rev)
    mergeEntries(&next.entries, update.entries)
    return next
}

/// An `entries` event. Nil means something was missed: keep the copy as it is and open again with its
/// `gen` and `rev`. Nothing of the event is applied then, or the new `rev` would hide the very change
/// that was missed.
func applyUpdate(_ current: Conversation?, _ update: EntriesUpdate) -> Conversation? {
    guard var next = applyOpened(current, update) else { return nil }
    if update.reset { return next }
    for append in update.append {
        guard let index = index(of: append.id, in: next.entries), next.entries[index].rev < append.rev else { continue }
        if next.entries[index].rev != append.base { return nil }
        add(append, to: &next.entries[index])
    }
    return next
}

/// An older page. Ignored when the conversation was replaced while it was on its way.
func applyEarlier(_ current: Conversation, gen: String, _ page: EarlierEntries) -> Conversation {
    if current.gen != gen { return current }
    let known = Set(current.entries.map(\.id))
    var next = current
    next.more = page.more
    next.entries = (page.entries.filter { !known.contains($0.id) } + current.entries).sorted { $0.at < $1.at }
    return next
}

/// The newest entries, few enough to keep on the device.
func trim(_ conversation: Conversation, count: Int) -> Conversation {
    if conversation.entries.count <= count { return conversation }
    var next = conversation
    next.more = true
    next.entries = Array(conversation.entries.suffix(count))
    return next
}

private func mergeEntries(_ entries: inout [Entry], _ incoming: [Entry]) {
    let earliest = entries.first?.at ?? -1
    for entry in incoming {
        if let index = index(of: entry.id, in: entries) {
            if entry.rev >= entries[index].rev { entries[index] = entry }
            continue
        }
        // Older than everything here: it belongs to a page that was not loaded yet.
        if entry.at < earliest { continue }
        let position = entries.lastIndex { $0.at <= entry.at }.map { $0 + 1 } ?? 0
        entries.insert(entry, at: position)
    }
}

/// From the end, because changes nearly always hit the newest entries.
private func index(of id: String, in entries: [Entry]) -> Int? {
    entries.lastIndex { $0.id == id }
}

private func add(_ append: EntryAppend, to entry: inout Entry) {
    entry.rev = append.rev
    entry.text += append.text
    entry.cut = append.cut
    entry.tool?.detail += append.detail
    entry.tool?.cut = append.detailCut
}
