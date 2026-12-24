import SwiftUI
import UIKit

/// A text box that grows. SwiftUI's own cannot tell whether an input method is still composing, and then
/// Return must finish the word instead of sending half of it.
struct MessageField: UIViewRepresentable {
    @Binding var text: String
    @Binding var isFocused: Bool
    let onSend: () -> Void

    final class Coordinator: NSObject, UITextViewDelegate {
        var field: MessageField

        init(_ field: MessageField) {
            self.field = field
        }

        func textViewDidChange(_ view: UITextView) {
            field.text = view.text
        }

        func textViewDidBeginEditing(_ view: UITextView) {
            field.isFocused = true
        }

        func textViewDidEndEditing(_ view: UITextView) {
            field.isFocused = false
        }
    }

    /// Only a keyboard made of keys reports presses. On the screen, Return starts a new line.
    final class TextView: UITextView {
        var onSend: () -> Void = {}

        override func pressesBegan(_ presses: Set<UIPress>, with event: UIPressesEvent?) {
            let isReturn = presses.contains { press in
                guard let key = press.key, key.modifierFlags.isDisjoint(with: [.shift, .control, .alternate, .command]) else { return false }
                return key.keyCode == .keyboardReturnOrEnter || key.keyCode == .keypadEnter
            }
            if isReturn && markedTextRange == nil { onSend() } else { super.pressesBegan(presses, with: event) }
        }
    }

    func makeCoordinator() -> Coordinator {
        Coordinator(self)
    }

    func makeUIView(context: Context) -> TextView {
        let view = TextView()
        view.delegate = context.coordinator
        view.backgroundColor = .clear
        view.textColor = UIColor(Color.appText)
        view.font = .preferredFont(forTextStyle: .body)
        view.adjustsFontForContentSizeCategory = true
        view.textContainerInset = UIEdgeInsets(top: 9, left: 7, bottom: 9, right: 7)
        view.accessibilityLabel = Bundle.main.localizedString(forKey: "message_label", value: nil, table: nil)
        view.text = text
        return view
    }

    func updateUIView(_ view: TextView, context: Context) {
        context.coordinator.field = self
        view.onSend = onSend
        // Only emptied from here. Writing back what was typed would disturb an input method.
        if view.text != text && view.markedTextRange == nil { view.text = text }
    }

    func sizeThatFits(_ proposal: ProposedViewSize, uiView view: TextView, context: Context) -> CGSize? {
        guard let width = proposal.width, width > 0, width.isFinite else { return nil }
        let height = view.sizeThatFits(CGSize(width: width, height: .greatestFiniteMagnitude)).height
        return CGSize(width: width, height: min(max(height, 40), 180))
    }
}
