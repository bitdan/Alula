import AlulaSync
import Foundation
import Testing

struct TransferTimeTests {
    @Test func localMidnightDependsOnTheSelectedZone() throws {
        let midnight: Int64 = 1_767_283_200_000
        let shanghai = try #require(TimeZone(identifier: "Asia/Shanghai"))
        let utc = try #require(TimeZone(identifier: "UTC"))
        #expect(transferClock(midnight, zone: shanghai) == "00:00")
        #expect(transferClock(midnight, zone: utc) == "16:00")
        #expect(transferDivider(midnight, nil, zone: shanghai) == "2026-01-02")
        #expect(transferDivider(midnight, midnight - 1, zone: shanghai) == "2026-01-02")
        #expect(transferDivider(midnight, midnight - 1, zone: utc) == nil)
    }

    @Test func skippedAndRepeatedHoursStayOnTheSameDay() throws {
        let zone = try #require(TimeZone(identifier: "America/New_York"))
        let spring: Int64 = 1_772_953_200_000
        #expect(transferClock(spring - 1, zone: zone) == "01:59")
        #expect(transferClock(spring, zone: zone) == "03:00")
        #expect(transferDivider(spring, spring - 1, zone: zone) == nil)
        let autumn: Int64 = 1_793_511_000_000
        let later = autumn + 3_600_000
        #expect(transferClock(autumn, zone: zone) == "01:30")
        #expect(transferClock(later, zone: zone) == "01:30")
        #expect(transferDivider(later, autumn, zone: zone) == nil)
    }

    @Test func sameClockOnDifferentSidesOfTheDateLineChangesTheDivider() throws {
        let midnight: Int64 = 1_767_261_600_000
        let west = try #require(TimeZone(identifier: "Pacific/Honolulu"))
        let east = try #require(TimeZone(identifier: "Pacific/Kiritimati"))
        let utc = try #require(TimeZone(identifier: "UTC"))
        #expect(transferClock(midnight, zone: west) == "00:00")
        #expect(transferClock(midnight, zone: east) == "00:00")
        #expect(transferDivider(midnight, midnight - 1, zone: west) == "2026-01-01")
        #expect(transferDivider(midnight, midnight - 1, zone: east) == "2026-01-02")
        #expect(transferDivider(midnight, midnight - 1, zone: utc) == nil)
    }

    @Test func switchingToAHalfHourDstZoneUsesTheOffsetAtEachInstant() throws {
        let jump: Int64 = 1_791_041_400_000
        let zone = try #require(TimeZone(identifier: "Australia/Lord_Howe"))
        #expect(transferClock(jump - 1, zone: zone) == "01:59")
        #expect(transferClock(jump, zone: zone) == "02:30")
        #expect(transferDivider(jump, jump - 1, zone: zone) == nil)
    }
}
