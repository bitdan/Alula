import SwiftUI

struct RootView: View {
    var body: some View {
        Text("not_connected")
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .background(Color(.systemBackground))
    }
}

#Preview {
    RootView()
}
