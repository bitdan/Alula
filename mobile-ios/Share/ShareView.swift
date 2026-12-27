import SwiftUI

/// Which computer it goes to. The sending is up to the app.
struct ShareView: View {
    let model: ShareModel
    let onDone: () -> Void
    let onCancel: () -> Void

    var body: some View {
        NavigationStack {
            content
                .navigationTitle("share_title")
                .navigationBarTitleDisplayMode(.inline)
                .toolbar {
                    ToolbarItem(placement: .cancellationAction) {
                        Button("cancel") {
                            model.discard()
                            onCancel()
                        }
                    }
                }
        }
    }

    @ViewBuilder private var content: some View {
        switch model.phase {
        case .loading:
            ProgressView("share_loading").frame(maxWidth: .infinity, maxHeight: .infinity)
        case .failed(let why):
            Text(LocalizedStringKey(why)).multilineTextAlignment(.center).padding(24).frame(maxWidth: .infinity, maxHeight: .infinity)
        case .choosing:
            List {
                Section {
                    if let text = model.content.text { Text(text).lineLimit(4) }
                    ForEach(model.content.files, id: \.file) { Label($0.name, systemImage: "doc").lineLimit(1).truncationMode(.middle) }
                } footer: {
                    if model.isIncomplete { Text("share_incomplete") }
                }
                Section {
                    ForEach(model.targets) { target in
                        Button { if model.send(to: target) { onDone() } } label: { Label(target.name, systemImage: "desktopcomputer") }
                    }
                } header: {
                    Text("share_choose")
                } footer: {
                    Text("share_hint")
                }
            }
        }
    }
}
