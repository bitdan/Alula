import AlulaSync
import SwiftUI

struct SettingsView: View {
    let queue: LogicQueue
    let paired: PairedComputers
    let selectedId: String
    let onAddComputer: () -> Void
    @Environment(\.dismiss) private var dismiss
    @State private var diagnosedId: String?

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
                        } onDiagnose: {
                            diagnosedId = item.id
                        }
                    }
                    Button("add_computer", systemImage: "plus", action: onAddComputer)
                }
                NotificationSettings(queue: queue, paired: paired)
            }
            .navigationDestination(item: $diagnosedId) { DiagnosisView(queue: queue, paired: paired, id: $0) }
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
    let onDiagnose: () -> Void
    @State private var isAsking = false

    var body: some View {
        let computer = item.computer.observed
        let name = computer.name.isEmpty ? item.addresses.first ?? "" : computer.name
        let waiting = computer.sessions.count { $0.session.state == .asking }
        let inUse = item.knownAddresses.filter { $0.address == computer.address }
        VStack(alignment: .leading, spacing: 10) {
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
            // The one in use comes first.
            ForEach(inUse + item.knownAddresses.filter { $0.address != computer.address }, id: \.address) {
                AddressRow(known: $0, isInUse: $0.address == computer.address)
            }
            Button("diagnosis", action: onDiagnose).font(.footnote.weight(.semibold))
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

private struct AddressRow: View {
    let known: KnownAddress
    let isInUse: Bool

    var body: some View {
        HStack {
            VStack(alignment: .leading, spacing: 2) {
                Text(describe(known, isInUse: isInUse)).font(.footnote).foregroundStyle(isInUse ? Color.appAccent : Color.appMuted)
                Text(known.address).font(.footnote.monospaced()).foregroundStyle(Color.appText)
            }
            Spacer()
            Button { UIPasteboard.general.string = known.address } label: { Image(systemName: "square.on.square") }
                .accessibilityLabel(text("copy_address", known.address))
        }
    }
}
