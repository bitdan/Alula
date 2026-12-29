private let units = ["B", "KiB", "MiB", "GiB", "TiB"]

func transferSize(_ bytes: Int64) -> String {
    guard bytes >= 1024 else { return "\(bytes) B" }
    var value = Double(bytes)
    var unit = 0
    while value >= 1024 && unit < units.count - 1 {
        value /= 1024
        unit += 1
    }
    return "\((value * 10).rounded(.toNearestOrEven) / 10) \(units[unit])"
}

// Completion requires acknowledgement even when all bytes have been sent.
func transferPercent(_ have: Int64, _ size: Int64) -> Int64 {
    guard size > 0 else { return 0 }
    return Int64(min(99, max(0, Double(have) * 100 / Double(size))))
}
