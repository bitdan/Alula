import AlulaSync
import SwiftUI

struct RootView: View {
    let model: AppModel
    @State private var isAdding = false

    var body: some View {
        let settings = model.paired?.observed.state.settings ?? PairedSettings()
        content
            .environment(\.loadsPictures, settings.pictures == .always || (settings.pictures == .wifi && !model.isNetworkMetered))
            .modifier(Look(settings: settings))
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
                    ShellView(queue: model.queue, paired: paired, state: state, selected: selected, sharedWith: Bindable(model).sharedWith, onLook: model.lookAt) { isAdding = true }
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
            }
            .onChange(of: targets(in: state), initial: true) { _, targets in model.offer(targets) }
            .alert(text("removed_by", state.removedBy ?? ""), isPresented: isRemoved(paired)) { Button("close") {} }
        }
    }

    private func targets(in state: PairedState) -> [ShareTarget] {
        state.computers.map { ShareTarget(id: $0.id, name: computerName($0)) }
    }

    private func isRemoved(_ paired: PairedComputers) -> Binding<Bool> {
        Binding {
            paired.observed.state.removedBy != nil
        } set: { isShown in
            if !isShown { model.queue.post { paired.dismissRemoved() } }
        }
    }
}

/// The colors and the size of the text that the user chose. By default both are the system's.
private struct Look: ViewModifier {
    let settings: PairedSettings

    func body(content: Content) -> some View {
        content.preferredColorScheme(scheme).dynamicTypeSize(smallest...)
    }

    private var scheme: ColorScheme? {
        switch settings.colors {
        case .system: nil
        case .light: .light
        case .dark: .dark
        }
    }

    private var smallest: DynamicTypeSize {
        switch settings.textSize {
        case .usual: .xSmall
        case .large: .xLarge
        case .largest: .xxxLarge
        }
    }
}
