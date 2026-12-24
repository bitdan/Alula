import SwiftUI
import UIKit

/// A whole message as plain text. In the conversation the system selects only inside one paragraph; here
/// a selection may go from anywhere to anywhere.
struct SelectText: View {
    let content: String
    /// Nil when nothing can be sent.
    let onQuote: ((String) -> Void)?
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        NavigationStack {
            SelectableText(content: content, onQuote: onQuote.map { quote in
                { part in
                    quote(part)
                    dismiss()
                }
            })
            .background(Color.appBackground)
            .navigationTitle("select_text")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar { ToolbarItem(placement: .confirmationAction) { Button("close") { dismiss() } } }
        }
    }
}

private struct SelectableText: UIViewRepresentable {
    let content: String
    let onQuote: ((String) -> Void)?

    final class Coordinator: NSObject, UITextViewDelegate {
        var onQuote: ((String) -> Void)?

        func textView(_ view: UITextView, editMenuForTextIn range: NSRange, suggestedActions: [UIMenuElement]) -> UIMenu? {
            guard let onQuote, range.length > 0 else { return UIMenu(children: suggestedActions) }
            let part = (view.text as NSString).substring(with: range)
            return UIMenu(children: [UIAction(title: text("quote")) { _ in onQuote(part) }] + suggestedActions)
        }
    }

    func makeCoordinator() -> Coordinator {
        Coordinator()
    }

    func makeUIView(context: Context) -> UITextView {
        let view = UITextView()
        view.isEditable = false
        view.delegate = context.coordinator
        view.backgroundColor = .clear
        view.textColor = UIColor(Color.appText)
        view.font = .preferredFont(forTextStyle: .body)
        view.adjustsFontForContentSizeCategory = true
        view.textContainerInset = UIEdgeInsets(top: 12, left: 12, bottom: 12, right: 12)
        view.text = content
        return view
    }

    func updateUIView(_ view: UITextView, context: Context) {
        context.coordinator.onQuote = onQuote
    }
}
