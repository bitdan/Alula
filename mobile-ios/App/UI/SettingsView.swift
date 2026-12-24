import AlulaSync
import SwiftUI

struct SettingsView: View {
    let queue: LogicQueue
    let paired: PairedComputers
    let selectedId: String
    let onAddComputer: () -> Void
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        NavigationStack {
            List {
                Section("computers") {
                    ForEach(paired.observed.state.computers) { item in
                        ComputerRow(item: item, isSelected: item.id == selectedId) {
                            queue.post { [paired] in paired.select(item.id) }
                            dismiss()
                        } onRemove: {
                            queue.post { [paired] in paired.forget(item.id) }
                        }
                    }
                    Button("add_computer", systemImage: "plus", action: onAddComputer)
                }
                NotificationSettings(queue: queue, paired: paired)
            }
            .navigationTitle("settings")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar { ToolbarItem(placement: .confirmationAction) { Button("close") { dismiss() } } }
        }
        .presentationDetents([.medium, .large])
    }
}

private struct ComputerRow: View {
    let item: PairedComputer
    let isSelected: Bool
    let onSelect: () -> Void
    let onRemove: () -> Void
    @State private var isAsking = false

    var body: some View {
        let computer = item.computer.observed
        let name = computer.name.isEmpty ? item.addresses.first ?? "" : computer.name
        let waiting = computer.sessions.count { $0.session.state == .asking }
        HStack {
            Button(action: onSelect) {
                HStack {
                    VStack(alignment: .leading, spacing: 2) {
                        Text(name).foregroundStyle(Color.appText).lineLimit(1)
                        Text(describe(computer.status)).font(.footnote).foregroundStyle(Color.appMuted)
                        if waiting > 0 { Text("\(text("waiting_for_you")) · \(waiting)").font(.footnote).foregroundStyle(Color.appWarning) }
                    }
                    Spacer()
                    if isSelected { Image(systemName: "checkmark") }
                }
                .contentShape(.rect)
            }
            .accessibilityAddTraits(isSelected ? .isSelected : [])
            Button("remove_computer", role: .destructive) { isAsking = true }.font(.footnote)
        }
        // Otherwise a tap anywhere in the row presses both.
        .buttonStyle(.borderless)
        .alert("remove_computer", isPresented: $isAsking) {
            Button("cancel", role: .cancel) {}
            Button("remove_computer", role: .destructive, action: onRemove)
        } message: {
            Text(text("remove_confirm", name))
        }
    }
}
