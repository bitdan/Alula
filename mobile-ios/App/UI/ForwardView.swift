import AlulaProtocol
import AlulaSync
import SwiftUI
import UniformTypeIdentifiers

private enum ForwardComputers: EnvironmentKey {
    static let defaultValue: [PairedComputer] = []
}

extension EnvironmentValues {
    var forwardComputers: [PairedComputer] {
        get { self[ForwardComputers.self] }
        set { self[ForwardComputers.self] = newValue }
    }
}

extension URL {
    var isChatImage: Bool { UTType(filenameExtension: pathExtension)?.conforms(to: .image) == true }
}

struct ForwardMessage: Identifiable {
    let id = UUID()
    var words = ""
    var file: URL?
    var name: String?
    var pictures: Pictures?
    var images: [ViewedPicture] = []

    var preview: String {
        [name ?? "", images.isEmpty ? "" : text("pictures", images.count), String(words.prefix(140))]
            .filter { !$0.isEmpty }.joined(separator: "\n")
    }
}

private struct ForwardTarget: Identifiable {
    let paired: PairedComputer
    let session: LocalSession?
    let title: String
    let detail: String

    var id: String { paired.id + "/" + (session?.key ?? "") }
    var label: String { [title, detail].filter { !$0.isEmpty }.joined(separator: " · ") }
}

/// Select first. Files and original images are read only after confirmation.
struct ForwardView: View {
    let queue: LogicQueue
    let message: ForwardMessage
    @Environment(\.forwardComputers) private var computers
    @Environment(\.dismiss) private var dismiss
    @State private var search = ""
    @State private var chosen: ForwardTarget?
    @State private var queued = false
    @State private var sending = false
    @State private var notice: Notice?

    var body: some View {
        NavigationStack {
            let choices = targets
            List {
                Text(verbatim: message.preview).lineLimit(4).foregroundStyle(Color.appMuted)
                if choices.isEmpty { Text("forward_empty").foregroundStyle(Color.appMuted) }
                section("forward_devices", choices.filter { $0.session == nil })
                section("forward_agents", choices.filter { $0.session != nil })
            }
            .searchable(text: $search, prompt: "search")
            .navigationTitle("forward_to")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar { ToolbarItem(placement: .cancellationAction) { Button("cancel") { dismiss() } } }
            .disabled(sending)
            .overlay {
                if sending {
                    Group {
                        if queued { Label("forwarded", systemImage: "checkmark") }
                        else { ProgressView() }
                    }
                    .padding()
                    .background(.regularMaterial, in: .rect(cornerRadius: 14))
                }
            }
            .alert(Text(text("forward_confirm", chosen?.label ?? "")),
                   isPresented: Binding(get: { chosen != nil }, set: { if !$0 { chosen = nil } }), presenting: chosen) { target in
                Button("forward") { sending = true; Task { await send(to: target) } }
                Button("cancel", role: .cancel) {}
            } message: { _ in Text(verbatim: message.preview) }
            .notice($notice)
        }
        .interactiveDismissDisabled(sending)
    }

    @ViewBuilder private func section(_ key: LocalizedStringKey, _ choices: [ForwardTarget]) -> some View {
        if !choices.isEmpty {
            Section(key) {
                ForEach(choices) { target in
                    Button { chosen = target } label: {
                        Label {
                            VStack(alignment: .leading) {
                                Text(verbatim: target.title).lineLimit(2)
                                if !target.detail.isEmpty { Text(verbatim: target.detail).font(.caption).foregroundStyle(Color.appMuted) }
                            }
                        } icon: { Image(systemName: target.session == nil ? "desktopcomputer" : "bubble.left") }
                    }
                    .foregroundStyle(Color.appText)
                }
            }
        }
    }

    private var targets: [ForwardTarget] {
        var all: [ForwardTarget] = []
        for paired in computers {
            let name = computerName(paired)
            let observed = paired.computer.observed
            if !paired.computer.transfers.observed.isTransferDisabled {
                all.append(ForwardTarget(paired: paired, session: nil, title: name, detail: ""))
            }
            let count = message.images.count + (message.file == nil ? 0 : 1)
            guard observed.access != .read, message.file?.isChatImage != false, count <= (observed.imageLimits?.count ?? 0) else { continue }
            for local in observed.sessions where !local.isGone {
                let detail = name + " · " + place(of: local.session)
                all.append(ForwardTarget(paired: paired, session: local, title: local.session.title, detail: detail))
            }
        }
        return all.filter { search.isEmpty || $0.label.localizedCaseInsensitiveContains(search) }
    }

    private func send(to target: ForwardTarget) async {
        defer { sending = false }
        let computer = target.paired.computer
        var data: [Data] = []
        if let file = message.file {
            guard FileManager.default.fileExists(atPath: file.path) else { return notice = Notice(id: "transfer_file_missing") }
            if target.session != nil {
                guard let bytes = await Task.detached(operation: { try? Data(contentsOf: file, options: .mappedIfSafe) }).value else {
                    return notice = Notice(id: "transfer_file_missing")
                }
                data.append(bytes)
            }
        }
        if let pictures = message.pictures {
            for one in message.images {
                let result = await pictures.get(one.entry, one.picture, .full)
                guard case .got(let bytes) = result else { return notice = Notice(id: NoPicture(result)?.reason ?? "picture_failed") }
                data.append(Data(bytes))
            }
        }
        if let session = target.session {
            let limit = computer.observed.imageLimits?.bytes ?? 0
            let prepared = await Task.detached { [data] in data.compactMap { preparePicture($0, maxBytes: limit) } }.value
            guard prepared.count == data.count else { return notice = Notice(id: "image_failed") }
            let words = message.words.allSatisfy(\.isWhitespace) ? text("look_at_images") : message.words
            let sent: Bool = await queue.ask { $0(computer.forwardMessage(session.key, words, images: prepared)) }
            if !sent { return notice = Notice(id: "forward_failed") }
        } else {
            guard computers.contains(where: { $0.id == target.paired.id }), !computer.transfers.observed.isTransferDisabled else {
                return notice = Notice(id: "forward_failed")
            }
            let textName = transferTextName()
            let sent: Bool = await queue.ask { [words = message.words, file = message.file, name = message.name, images = message.images, data] done in
                let transfers = computer.transfers
                guard !transfers.state.isTransferDisabled else { return done(false) }
                if !words.allSatisfy(\.isWhitespace) { transfers.sendText(words, fileName: textName) }
                if let file { transfers.sendFile(name ?? file.lastPathComponent, from: FileAtURL(url: file), size: nil) }
                for (one, bytes) in zip(images, data) {
                    let fileName = "Alula-\(one.picture.id.prefix(12)).\(ending(of: Array(bytes.prefix(12))))"
                    transfers.sendFile(fileName, from: DataSource(data: bytes), size: Int64(bytes.count))
                }
                done(true)
            }
            if !sent { return notice = Notice(id: "forward_failed") }
        }
        queued = true
        try? await Task.sleep(for: .milliseconds(700))
        dismiss()
    }
}
