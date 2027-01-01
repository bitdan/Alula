import AlulaSync
import SwiftUI

struct NotificationSettings: View {
    let queue: LogicQueue
    let paired: PairedComputers
    @State private var isBlocked = false
    @Environment(\.scenePhase) private var phase
    @Environment(\.openURL) private var openURL

    var body: some View {
        Section {
            Toggle("notifies_done", isOn: Binding {
                paired.observed.state.settings.notifiesDone
            } set: { isOn in
                queue.post { [paired] in paired.changeSettings { $0.notifiesDone = isOn } }
            })
            Toggle("notifies_received", isOn: Binding {
                paired.observed.state.settings.notifiesReceived
            } set: { isOn in
                queue.post { [paired] in paired.changeSettings { $0.notifiesReceived = isOn } }
            })
            if isBlocked {
                Text("notifications_blocked").font(.footnote).foregroundStyle(Color.appMuted)
                Button("open_notification_settings") {
                    if let url = URL(string: UIApplication.openNotificationSettingsURLString) { openURL(url) }
                }
            }
        }
        .task(id: phase) { isBlocked = await areNoticesBlocked() }
        Section {
            DisclosureGroup("notification_status") {
                let computers = paired.observed.state.computers
                if computers.isEmpty { Text("notice_unpaired") }
                ForEach(computers, id: \.id) { one in
                    let computer = one.computer.observed
                    VStack(alignment: .leading) {
                        Text(computer.name)
                        Group {
                            if computer.status != .online { Text("notice_disconnected") }
                            else if computer.isPresent { Text("notice_present") }
                            else { Text("notice_away") }
                        }.font(.footnote).foregroundStyle(Color.appMuted)
                    }
                }
                Text("notifications_hint").font(.footnote).foregroundStyle(Color.appMuted)
            }
        }
    }
}
