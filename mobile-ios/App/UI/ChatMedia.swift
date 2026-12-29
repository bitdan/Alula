import AlulaProtocol
import AlulaSync
import QuickLook
import SwiftUI

@MainActor func copyPicture(_ bytes: [UInt8]) async -> String {
    guard let image = await PictureDecoder.shared.decode(bytes) else { return "picture_broken" }
    UIPasteboard.general.image = image
    return "copied"
}

func availablePictures(_ id: String, _ images: [EntryImage]) -> [ViewedPicture] {
    images.compactMap { image in
        guard case .here(let picture) = image else { return nil }
        return ViewedPicture(entry: id, picture: picture)
    }
}

/// A missing tile has a position in the grid, but is skipped when swiping through originals.
func viewedPictures(_ groups: [(String, [EntryImage])], _ entry: String, _ index: Int) -> ViewedPictures? {
    var all: [ViewedPicture] = []
    var start: Int?
    for (id, images) in groups {
        for (at, image) in images.enumerated() {
            guard case .here(let picture) = image else { continue }
            if id == entry && at == index { start = all.count }
            all.append(ViewedPicture(entry: id, picture: picture))
        }
    }
    return start.map { ViewedPictures(all: all, start: $0) }
}

/// Export as a copy. The original stays in the conversation.
struct ExportFile: Identifiable, UIViewControllerRepresentable {
    let file: URL
    let id = UUID()

    func makeUIViewController(context: Context) -> UIDocumentPickerViewController {
        UIDocumentPickerViewController(forExporting: [file], asCopy: true)
    }

    func updateUIViewController(_ controller: UIDocumentPickerViewController, context: Context) {}
}

private struct MediaPage<Content: View>: View {
    let empty: Bool
    @ViewBuilder let content: () -> Content
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        NavigationStack {
            ScrollView {
                VStack(spacing: 14) {
                    if empty {
                        Text("chat_media_empty").foregroundStyle(Color.appMuted).multilineTextAlignment(.center).padding(24)
                    }
                    content()
                }.padding(12)
            }
            .background(Color.appBackground)
            .navigationTitle("chat_media")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar { ToolbarItem(placement: .confirmationAction) { Button("close") { dismiss() } } }
        }
    }
}

private let columns = [GridItem(.adaptive(minimum: 96), spacing: 5)]

struct AgentMedia: View {
    let queue: LogicQueue
    let computer: Computer
    let sessionKey: String
    @Environment(\.loadsPictures) private var loadsPictures
    @State private var viewed: ViewedPictures?

    var body: some View {
        let view = computer.observed.conversations[sessionKey]
        let entries = view?.conversation?.entries ?? []
        let unsent = computer.observed.outbox.filter { $0.sessionKey == sessionKey }
        let sent = entries.filter { !$0.images.isEmpty }.map { ($0.id, $0.images) }
        let pending = unsent.filter { !$0.images.isEmpty }.map { message in
            (message.id, message.images.map { EntryImage.here($0.picture) })
        }
        let groups = sent + pending
        let canLoad = computer.observed.status == .online && view?.state == .current
        let pictures = Pictures(queue: queue, computer: computer, sessionKey: sessionKey, canLoad: canLoad, isAutomatic: loadsPictures) { entry, index in
            viewed = viewedPictures(groups, entry, index)
        }
        MediaPage(empty: groups.isEmpty) {
            LazyVGrid(columns: columns, spacing: 5) {
                ForEach(groups.indices.reversed(), id: \.self) { group in
                    let (entry, images) = groups[group]
                    ForEach(images.indices, id: \.self) { index in
                        PictureTile(entry: entry, image: images[index], index: index, preview: nil)
                            .aspectRatio(1, contentMode: .fit)
                            .id("\(entry)/\(index)")
                    }
                }
            }
            if view?.conversation?.more == true {
                if view?.isLoadingEarlier == true {
                    ProgressView("loading_earlier")
                } else {
                    Button("chat_media_earlier") { queue.post { [computer, sessionKey] in computer.loadEarlier(sessionKey) } }.disabled(!canLoad)
                }
            }
        }
        .environment(\.pictures, pictures)
        .fullScreenCover(item: $viewed) { PictureViewer(pictures: pictures, viewed: $0) }
    }
}

extension TransferRecord {
    /// The app's folder has another path after every update, so only the name was kept.
    var receivedFile: URL? {
        guard case .file = item.content, state == .done, let place, !place.isEmpty else { return nil }
        return .documentsDirectory.appending(path: place)
    }

    var previewURL: URL? { imageURL ?? sentPreview.map { URL(filePath: $0) } }

    var imageURL: URL? {
        guard let url = receivedFile, url.isChatImage else { return nil }
        return url
    }
}

struct DeviceMedia: View {
    @Environment(\.timeZone) private var zone
    let queue: LogicQueue
    let transfers: Transfers
    let quote: (String) -> Void

    var body: some View {
        let files = transfers.observed.records.reversed().filter { if case .file = $0.item.content { true } else { false } }
        let images = files.filter { $0.imageURL != nil }
        MediaPage(empty: files.isEmpty) {
            LazyVGrid(columns: columns, spacing: 5) {
                ForEach(images) { record in
                    if let url = record.imageURL {
                        ReceivedThumbnail(file: url, id: record.id)
                            .modifier(RecordActions(queue: queue, transfers: transfers, record: record, quote: quote))
                    }
                }
            }
            LazyVStack(spacing: 14) {
                ForEach(files.filter { $0.imageURL == nil }) { record in
                    RecordRow(record: record, queue: queue, transfers: transfers, quote: quote, zone: zone)
                }
            }
        }
    }
}

private struct ReceivedThumbnail: View {
    let file: URL
    let id: String
    @State private var image: UIImage?
    @State private var shown: URL?
    @State private var notice: Notice?

    var body: some View {
        Button {
            if FileManager.default.fileExists(atPath: file.path) { shown = file } else { notice = Notice(id: "transfer_file_missing") }
        } label: {
            Color.appBorder.aspectRatio(1, contentMode: .fit)
                .overlay {
                    if let image { Image(uiImage: image).resizable().scaledToFill() }
                    else { Text(file.lastPathComponent).font(.caption).lineLimit(3).padding(6) }
                }
                .clipShape(.rect(cornerRadius: 13))
        }
        .buttonStyle(.plain)
        .accessibilityLabel(file.lastPathComponent)
        .quickLookPreview($shown)
        .notice($notice)
        .task(id: file) { image = await PictureDecoder.shared.receivedThumbnail(file, id: id) }
    }
}

struct RecordActions: ViewModifier {
    let queue: LogicQueue
    let transfers: Transfers
    let record: TransferRecord
    let quote: (String) -> Void
    @State private var exporting: ExportFile?
    @State private var selecting = false
    @State private var forwarding: ForwardMessage?
    @State private var shown: URL?
    @State private var notice: Notice?

    func body(content: Content) -> some View {
        content.contextMenu {
            switch record.item.content {
            case .text(let words):
                Button("quote", systemImage: "text.quote") { quote(words) }
                Button("copy", systemImage: "square.on.square") { UIPasteboard.general.string = words }
                Button("select_text", systemImage: "selection.pin.in.out") { selecting = true }
                Button("forward", systemImage: "arrowshape.turn.up.right") { forwarding = ForwardMessage(words: words) }
            case .file(let name, _, _):
                Button("quote", systemImage: "text.quote") { quote(safeFileName(name)) }
                if let file = record.receivedFile, FileManager.default.fileExists(atPath: file.path) {
                    Button("transfer_open", systemImage: "doc") { shown = file }
                    Button("save_as", systemImage: "folder") { exporting = ExportFile(file: file) }
                    ShareLink(item: file) { Label("transfer_share", systemImage: "square.and.arrow.up") }
                    Button("forward", systemImage: "arrowshape.turn.up.right") {
                        forwarding = ForwardMessage(file: file, name: safeFileName(name))
                    }
                    if file.isChatImage {
                        Button("copy_picture", systemImage: "square.on.square") { useImage(file, save: false) }
                        Button("picture_save", systemImage: "square.and.arrow.down") { useImage(file, save: true) }
                    }
                } else if !record.state.isOver && record.state != .unknown {
                    Button("cancel", systemImage: "xmark", role: .destructive) { queue.post { [transfers, id = record.id] in transfers.cancel(id) } }
                }
            case .unknown: EmptyView()
            }
        }
        .sheet(item: $exporting) { $0 }
        .sheet(isPresented: $selecting) {
            if case .text(let words) = record.item.content { SelectText(content: words, onQuote: quote) }
        }
        .sheet(item: $forwarding) { ForwardView(queue: queue, message: $0) }
        .quickLookPreview($shown)
        .notice($notice)
    }

    private func useImage(_ file: URL, save: Bool) {
        Task {
            if save {
                notice = Notice(id: await saveReceivedPicture(file))
            } else if let image = await PictureDecoder.shared.thumbnail(file, edge: nil) {
                UIPasteboard.general.image = image
                notice = Notice(id: "copied")
            } else {
                notice = Notice(id: "picture_broken")
            }
        }
    }
}
