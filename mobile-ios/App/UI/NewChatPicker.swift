import AlulaProtocol
import AlulaSync
import SwiftUI

/// Who the new chat is with: an agent in a project, or a computer.
struct NewChatPicker: View {
    private struct Place: Identifiable {
        let paired: PairedComputer
        let group: ProjectGroup

        var id: ProjectPlace { ProjectPlace(computer: paired.id, key: group.key) }
    }

    let state: PairedState
    /// The computer used last.
    let selected: PairedComputer
    let onAgent: (PairedComputer, NewChatStart, NewChatFirst?) -> Void
    let onComputer: (PairedComputer) -> Void
    let onAddComputer: () -> Void
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        let places = places
        let isSeveral = state.computers.count > 1
        NavigationStack {
            List {
                if !places.isEmpty {
                    Section("new_for_agent") {
                        ForEach(places) { place in
                            let count = text("session_count", place.group.sessions.count)
                            ChoiceRow(label: place.group.name, note: isSeveral ? "\(computerName(place.paired)) · \(count)" : count, symbol: "folder") {
                                onAgent(place.paired, NewChatStart(project: place.group.sessions.first?.session.project, folder: place.group.name), nil)
                            }
                        }
                    }
                }
                Section("new_for_device") {
                    ForEach(state.computers) { paired in
                        let isOnline = paired.computer.observed.status == .online
                        ChoiceRow(label: computerName(paired), note: text(isOnline ? "status_online" : "device_offline"), symbol: "desktopcomputer") { onComputer(paired) }
                    }
                }
                Section("new_other") {
                    let note = isSeveral ? computerName(selected) : ""
                    if selected.computer.observed.access != .read {
                        ChoiceRow(label: text("new_from_issue"), note: note, symbol: "smallcircle.filled.circle") { onAgent(selected, NewChatStart(), .issue) }
                        ChoiceRow(label: text("open_folder"), note: note, symbol: "folder") { onAgent(selected, NewChatStart(), .folder) }
                    }
                    ChoiceRow(label: text("connect_computer"), symbol: "plus", onChoose: onAddComputer)
                }
            }
            .modifier(OptionsPage(title: "new_chat", isEnabled: true))
            .toolbar { ToolbarItem(placement: .cancellationAction) { Button("close") { dismiss() } } }
        }
    }

    private var places: [Place] {
        state.computers.flatMap { paired -> [Place] in
            if paired.computer.observed.access == .read { return [] }
            // Pinned ones as well: they are in a project like any other.
            let sessions = paired.computer.observed.sessions.map { local in
                var local = local
                local.session.pinned = false
                return local
            }
            return groupSessions(sessions).projects.map { Place(paired: paired, group: $0) }
        }
        .sorted { $0.group.at > $1.group.at }
    }
}
