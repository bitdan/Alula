import AlulaSync
import SwiftUI

struct RootView: View {
    let model: AppModel
    @State private var isAdding = false

    var body: some View {
        content
            .foregroundStyle(Color.appText)
            .tint(.appAccent)
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .background(Color.appBackground)
    }

    @ViewBuilder private var content: some View {
        if model.loadFailed {
            VStack(spacing: 12) {
                Text("load_error").multilineTextAlignment(.center)
                Button("retry") { model.load() }.buttonStyle(MainButtonStyle())
            }
            .padding(24)
        } else if let paired = model.paired, paired.observed.state.isReady {
            let state = paired.observed.state
            Group {
                if let selected = state.selected {
                    ShellView(queue: model.queue, paired: paired, state: state, selected: selected, onLook: model.lookAt, onTransfer: { model.isTransferOpen = true }) { isAdding = true }
                        // Another computer has other sessions, and nothing of this one may stay.
                        .id(selected.id)
                        .sheet(isPresented: $isAdding) {
                            PairView(queue: model.queue, paired: paired, onCancel: { isAdding = false }, onPaired: { isAdding = false })
                        }
                } else {
                    PairView(queue: model.queue, paired: paired, onCancel: nil, onPaired: {})
                }
            }
            .onChange(of: state.isOpening) {
                if !state.isOpening { return }
                isAdding = false
                model.isTransferOpen = false
            }
            // Not in the view of one computer: sharing may choose another one.
            .sheet(isPresented: Bindable(model).isTransferOpen) {
                if let selected = state.selected { TransferView(queue: model.queue, paired: selected).id(selected.id) }
            }
            .onChange(of: targets(in: state), initial: true) { _, targets in model.offer(targets) }
            .alert(text("removed_by", state.removedBy ?? ""), isPresented: isRemoved(paired)) { Button("close") {} }
        }
    }

    private func targets(in state: PairedState) -> [ShareTarget] {
        state.computers.map { ShareTarget(id: $0.id, name: $0.computer.observed.name.isEmpty ? $0.addresses.first ?? "" : $0.computer.observed.name) }
    }

    private func isRemoved(_ paired: PairedComputers) -> Binding<Bool> {
        Binding {
            paired.observed.state.removedBy != nil
        } set: { isShown in
            if !isShown { model.queue.post { paired.dismissRemoved() } }
        }
    }
}
