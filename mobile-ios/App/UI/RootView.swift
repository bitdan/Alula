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
                    ShellView(queue: model.queue, paired: paired, state: state, selected: selected, onLook: model.lookAt) { isAdding = true }
                        // Another computer has other sessions, and nothing of this one may stay.
                        .id(selected.id)
                        .sheet(isPresented: $isAdding) {
                            PairView(queue: model.queue, paired: paired, onCancel: { isAdding = false }, onPaired: { isAdding = false })
                        }
                } else {
                    PairView(queue: model.queue, paired: paired, onCancel: nil, onPaired: {})
                }
            }
            .onChange(of: state.isOpening) { if state.isOpening { isAdding = false } }
            .alert(text("removed_by", state.removedBy ?? ""), isPresented: isRemoved(paired)) { Button("close") {} }
        }
    }

    private func isRemoved(_ paired: PairedComputers) -> Binding<Bool> {
        Binding {
            paired.observed.state.removedBy != nil
        } set: { isShown in
            if !isShown { model.queue.post { paired.dismissRemoved() } }
        }
    }
}
