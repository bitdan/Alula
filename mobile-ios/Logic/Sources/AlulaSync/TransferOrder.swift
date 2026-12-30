import AlulaProtocol

// Stable ordering keeps unacknowledged sends in FIFO order.
func transferOrder(_ left: TransferRecord, _ right: TransferRecord) -> Bool {
    (left.item.seq ?? Int64.max) < (right.item.seq ?? Int64.max)
}
