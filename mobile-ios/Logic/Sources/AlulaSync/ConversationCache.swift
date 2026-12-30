// Keep a contiguous suffix. Always retain the newest entry so pagination has an anchor.
func cacheTail(_ conversation: Conversation, budget: Int = 512 * 1024) -> Conversation {
    var left = budget
    var kept = 0
    for entry in conversation.entries.reversed() {
        if kept == 50 { break }
        left -= entry.text.utf8.count
        left -= entry.tool?.detail.utf8.count ?? 0
        if left < 0 && kept > 0 { break }
        kept += 1
    }
    return trim(conversation, count: kept)
}

func validatedCache(_ conversation: Conversation) -> Conversation? {
    guard !conversation.gen.allSatisfy(\.isWhitespace), conversation.rev >= 0,
          !conversation.more || !conversation.entries.isEmpty else { return nil }
    var ids = Set<String>()
    var last: Int64 = -1
    for entry in conversation.entries {
        guard !entry.id.allSatisfy(\.isWhitespace), ids.insert(entry.id).inserted,
              entry.at > last, (0...conversation.rev).contains(entry.rev) else { return nil }
        last = entry.at
    }
    return cacheTail(conversation)
}
