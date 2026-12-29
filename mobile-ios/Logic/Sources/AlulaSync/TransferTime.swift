import Foundation

private func localCalendar(_ zone: TimeZone) -> Calendar {
    var calendar = Calendar(identifier: .gregorian)
    calendar.timeZone = zone
    return calendar
}

private func instant(_ at: Int64) -> Date {
    Date(timeIntervalSince1970: Double(at) / 1000)
}

public func transferClock(_ at: Int64, zone: TimeZone = .current) -> String {
    let parts = localCalendar(zone).dateComponents([.hour, .minute], from: instant(at))
    return String(format: "%02d:%02d", parts.hour ?? 0, parts.minute ?? 0)
}

/// Pass the preceding record in conversation order, even when the list is drawn in reverse.
public func transferDivider(_ at: Int64, _ previous: Int64?, zone: TimeZone = .current) -> String? {
    let calendar = localCalendar(zone)
    let date = instant(at)
    if let previous, calendar.isDate(date, inSameDayAs: instant(previous)) { return nil }
    let parts = calendar.dateComponents([.year, .month, .day], from: date)
    return String(format: "%04d-%02d-%02d", parts.year ?? 0, parts.month ?? 0, parts.day ?? 0)
}
