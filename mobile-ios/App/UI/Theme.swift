import SwiftUI

/// The colors of Alula, the same as in the app before this one.
extension Color {
    static let appBackground = Color(light: 0xffffff, dark: 0x161615)
    /// Behind cards that lie on `appSurface`.
    static let appGrouped = Color(light: 0xf2f2f0, dark: 0x1a1a18)
    static let appSurface = Color(light: 0xffffff, dark: 0x282826)
    static let appCard = Color(light: 0xf5f5f4, dark: 0x222220)
    static let appBubble = Color(light: 0xe9eefb, dark: 0x26324d)
    static let appBorder = Color(light: 0xdededb, dark: 0x373734)
    static let appText = Color(light: 0x1c1c1a, dark: 0xececea)
    static let appMuted = Color(light: 0x6b6b66, dark: 0xa0a09a)
    static let appAccent = Color(light: 0x2f5fd0, dark: 0x7ea2f5)
    /// The one main button of a screen.
    static let appPrimary = Color(light: 0x1c1c1a, dark: 0xececea)
    static let appOnPrimary = Color(light: 0xffffff, dark: 0x161615)
    static let appCode = Color(light: 0xf0f0ee, dark: 0x262624)
    static let appSelected = Color(light: 0xe3e8f5, dark: 0x2b3347)
    static let appDanger = Color(light: 0xb3261e, dark: 0xf2867e)
    static let appWarning = Color(light: 0xa86500, dark: 0xe5ae4a)
    static let appOk = Color(light: 0x2b7a3f, dark: 0x7ecb91)
    /// Only for pull requests, where everyone knows it.
    static let appMerged = Color(light: 0x7a45c0, dark: 0xc0a0f5)

    private init(light: UInt32, dark: UInt32) {
        self.init(uiColor: UIColor { UIColor(rgb: $0.userInterfaceStyle == .dark ? dark : light) })
    }
}

private extension UIColor {
    convenience init(rgb: UInt32) {
        func part(_ shift: UInt32) -> CGFloat { CGFloat((rgb >> shift) & 0xff) / 255 }
        self.init(red: part(16), green: part(8), blue: part(0), alpha: 1)
    }
}

/// The one main button of a screen. In a row of buttons it stays small.
struct MainButtonStyle: ButtonStyle {
    @Environment(\.isEnabled) private var isEnabled

    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .font(.subheadline.weight(.semibold))
            .padding(.horizontal, 16)
            .frame(minWidth: 40, minHeight: 40)
            .foregroundStyle(isEnabled ? Color.appOnPrimary : .appMuted)
            .background(isEnabled ? Color.appPrimary : .appBorder, in: .capsule)
            .opacity(configuration.isPressed ? 0.7 : 1)
            .contentShape(.capsule)
    }
}

struct SideButtonStyle: ButtonStyle {
    @Environment(\.isEnabled) private var isEnabled

    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .font(.subheadline.weight(.semibold))
            .padding(.horizontal, 16)
            .frame(minHeight: 40)
            .foregroundStyle(isEnabled ? Color.appText : .appMuted)
            .overlay(Capsule().strokeBorder(Color.appBorder))
            .opacity(configuration.isPressed ? 0.7 : 1)
            .contentShape(.capsule)
    }
}

/// A round button with only a symbol on it. Its label is for those who cannot see it.
struct RoundButtonStyle: ButtonStyle {
    @Environment(\.isEnabled) private var isEnabled

    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .labelStyle(.iconOnly)
            .font(.body.weight(.semibold))
            .frame(width: 40, height: 40)
            .foregroundStyle(isEnabled ? Color.appOnPrimary : .appMuted)
            .background(isEnabled ? Color.appPrimary : .appBorder, in: .circle)
            .opacity(configuration.isPressed ? 0.7 : 1)
            .contentShape(.circle)
    }
}

/// A message to read, by the key of its text.
struct Notice: Identifiable {
    let id: String
}

extension View {
    func notice(_ notice: Binding<Notice?>) -> some View {
        let isShown = Binding { notice.wrappedValue != nil } set: { if !$0 { notice.wrappedValue = nil } }
        return alert(text(notice.wrappedValue?.id ?? ""), isPresented: isShown) { Button("close") {} }
    }
}
