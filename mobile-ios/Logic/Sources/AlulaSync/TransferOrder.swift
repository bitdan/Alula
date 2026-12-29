import AlulaProtocol

// Legacy history first, then the computer's sequence, then local sends in saved FIFO order.
// Equal local keys rely on stable sorting and insertion after existing equals.
private extension TransferRecord {
    var order: Int64 { item.seq ?? (isKnown ? 0 : Int64.max) }
}

func transferOrder(_ left: TransferRecord, _ right: TransferRecord) -> Bool {
    if left.order != right.order { return left.order < right.order }
    if left.order == Int64.max { return false }
    if left.order == 0 && left.item.at != right.item.at { return left.item.at < right.item.at }
    return left.id.utf8.lexicographicallyPrecedes(right.id.utf8)
}
