import SwiftUI

@main
struct AlulaApp: App {
    @State private var model = AppModel()
    @Environment(\.scenePhase) private var phase

    init() {
        deleteShared()
    }

    var body: some Scene {
        WindowGroup {
            RootView(model: model)
        }
        .onChange(of: phase) {
            // In between, the app is only covered for a moment.
            if phase != .inactive { model.setForeground(phase == .active) }
        }
    }
}
