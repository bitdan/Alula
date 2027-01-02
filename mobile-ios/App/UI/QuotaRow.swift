import AlulaProtocol
import SwiftUI

struct QuotaRow: View {
    let quota: Quota
    let now: Date

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            Text(verbatim: agentName(quota.agent)).fontWeight(.medium)
            Grid(horizontalSpacing: 8, verticalSpacing: 6) {
                ForEach(quota.windows.indices, id: \.self) { index in
                    let window = quota.windows[index]
                    let low = window.left <= 10
                    GridRow {
                        Text(verbatim: window.name).gridCellAnchor(.leading)
                        Bar(share: Double(window.left) / 100, color: low ? .appDanger : .appAccent)
                            .frame(minWidth: 44, maxWidth: .infinity)
                        Text(verbatim: "\(window.left)%").monospacedDigit()
                            .foregroundStyle(low ? Color.appDanger : .appMuted)
                            .gridCellAnchor(.trailing)
                        Text(verbatim: quotaReset(window.resets)).foregroundStyle(Color.appMuted)
                            .multilineTextAlignment(.trailing).gridCellAnchor(.trailing)
                    }
                    .accessibilityElement(children: .combine)
                }
            }
            .font(.footnote)
        }
    }

    private func quotaReset(_ resets: Int64?) -> String {
        guard let resets else { return "" }
        let at = Date(timeIntervalSince1970: Double(resets) / 1000)
        guard at > now else { return "" }
        let calendar = Calendar.current
        let today = calendar.startOfDay(for: now)
        var style = Date.FormatStyle().hour().minute()
        if let nextWeek = calendar.date(byAdding: .day, value: 7, to: today), at >= nextWeek {
            style = style.month(.abbreviated).day()
        } else if !calendar.isDate(at, inSameDayAs: now) {
            style = style.weekday(.abbreviated)
        }
        return text("quota_reset", at.formatted(style))
    }
}
