import SwiftUI
import UIKit
import UniformTypeIdentifiers

/// What the system shows when the user shares something with Alula.
@objc(ShareViewController)
final class ShareViewController: UIViewController {
    private let model = ShareModel()

    override func viewDidLoad() {
        super.viewDidLoad()
        let context = extensionContext
        let view = ShareView(model: model) {
            context?.completeRequest(returningItems: nil)
        } onCancel: {
            context?.cancelRequest(withError: CancellationError())
        }
        let host = UIHostingController(rootView: view)
        addChild(host)
        host.view.frame = self.view.bounds
        host.view.autoresizingMask = [.flexibleWidth, .flexibleHeight]
        self.view.addSubview(host.view)
        host.didMove(toParent: self)
        let items = context?.inputItems.compactMap { $0 as? NSExtensionItem } ?? []
        Task { await model.load(items) }
    }
}

@MainActor
@Observable
final class ShareModel {
    enum Phase {
        case loading
        case choosing
        /// The key of a text that says why nothing can be sent.
        case failed(String)
    }

    private(set) var phase = Phase.loading
    private(set) var content = SharedContent()
    private(set) var targets: [ShareTarget] = []
    /// Some of it could not be read.
    private(set) var isIncomplete = false
    @ObservationIgnored private var parcel: SharedParcel?

    func load(_ items: [NSExtensionItem]) async {
        guard let inbox = Inbox(), let parcel = try? inbox.newParcel() else {
            phase = .failed("share_unavailable")
            return
        }
        self.parcel = parcel
        targets = inbox.targets
        if targets.isEmpty {
            fail("share_not_paired")
            return
        }
        var texts: [String] = []
        for item in items {
            // Large files, one after another: an extension gets little memory.
            for provider in item.attachments ?? [] {
                switch await read(provider, into: parcel) {
                case .text(let text): texts.append(text)
                case .file(let file): content.files.append(file)
                case nil: isIncomplete = true
                }
            }
            if item.attachments?.isEmpty ?? true, let text = item.attributedContentText?.string { texts.append(text) }
        }
        let text = texts.filter { !$0.allSatisfy(\.isWhitespace) }.joined(separator: "\n")
        if !text.isEmpty { content.text = text }
        if content.isEmpty { fail("share_nothing") } else { phase = .choosing }
    }

    /// Whether the app has it now.
    func send(to target: ShareTarget) -> Bool {
        content.computer = target.id
        do {
            try parcel?.send(content)
            parcel = nil
            return true
        } catch {
            fail("share_failed")
            return false
        }
    }

    func discard() {
        parcel?.discard()
        parcel = nil
    }

    private func fail(_ why: String) {
        discard()
        phase = .failed(why)
    }
}

private enum Shared: Sendable {
    case text(String)
    case file(SharedFile)
}

@MainActor
private func read(_ provider: NSItemProvider, into parcel: SharedParcel) async -> Shared? {
    let isFile = provider.hasItemConformingToTypeIdentifier(UTType.fileURL.identifier)
    if !isFile {
        if provider.hasItemConformingToTypeIdentifier(UTType.url.identifier) {
            if let link = await loadLink(from: provider) { return .text(link) }
        } else if provider.hasItemConformingToTypeIdentifier(UTType.text.identifier), provider.suggestedName == nil {
            if let text = await loadText(from: provider) { return .text(text) }
        }
    }
    let types = provider.registeredTypeIdentifiers.filter { id in
        guard let type = UTType(id) else { return true }
        return type.conforms(to: .data) && !type.conforms(to: .url)
    }
    for type in types {
        if let file = await takeFile(provider, type: type, into: parcel) { return .file(file) }
    }
    return nil
}

@MainActor
private func loadLink(from provider: NSItemProvider) async -> String? {
    await withCheckedContinuation { waiting in
        _ = provider.loadObject(ofClass: URL.self) { url, _ in waiting.resume(returning: url?.absoluteString) }
    }
}

@MainActor
private func loadText(from provider: NSItemProvider) async -> String? {
    await withCheckedContinuation { waiting in
        _ = provider.loadObject(ofClass: String.self) { text, _ in waiting.resume(returning: text) }
    }
}

/// The system deletes its file as soon as it has been handed over, so it is moved right there.
@MainActor
private func takeFile(_ provider: NSItemProvider, type: String, into parcel: SharedParcel) async -> SharedFile? {
    let suggested = provider.suggestedName
    return await withCheckedContinuation { waiting in
        _ = provider.loadFileRepresentation(forTypeIdentifier: type) { url, _ in
            waiting.resume(returning: url.flatMap { try? parcel.add($0, name: name(of: $0, suggested: suggested)) })
        }
    }
}

private func name(of file: URL, suggested: String?) -> String {
    let given = file.lastPathComponent
    guard let suggested, !suggested.isEmpty else { return given }
    let ending = file.pathExtension
    return ending.isEmpty || suggested.lowercased().hasSuffix(".\(ending.lowercased())") ? suggested : "\(suggested).\(ending)"
}
