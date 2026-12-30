import AlulaConnection
import AlulaProtocol
import AlulaSync
import PhotosUI
import QuickLook
import SwiftUI
import UniformTypeIdentifiers

// Text and files between this device and a computer.

/// The chat with one computer.
struct ComputerView: View {
    let queue: LogicQueue
    let paired: PairedComputer
    /// Everything that has arrived is in front of the user.
    let onSeen: () -> Void
    @State private var quotes: [(id: String, words: String)] = []
    @State private var showsMedia = false
    @Environment(\.scenePhase) private var phase

    private struct Seen: Equatable {
        let latest: Int64
        let isActive: Bool
    }

    var body: some View {
        let computer = paired.computer.observed
        let transfers = paired.computer.transfers
        let latest = transfers.observed.records.filter(\.isReceived).map(\.receivedOrder).max() ?? 0
        VStack(spacing: 0) {
            TransferNotice(computer: computer, transfers: transfers.observed)
            RecordList(queue: queue, transfers: transfers, latestReceived: latest) { quotes.append(($0, $1)) }
            TransferComposer(queue: queue, transfers: transfers, quotes: $quotes)
        }
        .background(Color.appBackground)
        .navigationBarTitleDisplayMode(.inline)
        .toolbar {
            ToolbarItem(placement: .topBarTrailing) { Button("browse_title", systemImage: "photo.on.rectangle") { showsMedia = true } }
            ToolbarItem(placement: .principal) {
                VStack(spacing: 1) {
                    Text(verbatim: computerName(paired)).font(.headline).lineLimit(1).accessibilityAddTraits(.isHeader)
                    Text(verbatim: describe(computer.status)).font(.caption).foregroundStyle(Color.appMuted).lineLimit(1)
                }
            }
        }
        .sheet(isPresented: $showsMedia) {
            DeviceMedia(queue: queue, transfers: transfers) {
                quotes.append(($0, $1))
                showsMedia = false
            }
        }
        .onChange(of: Seen(latest: latest, isActive: phase == .active), initial: true) { if phase == .active { onSeen() } }
        // A locked device ends the connection, and a large file with it.
        .onChange(of: transfers.observed.isMoving, initial: true) { _, isMoving in UIApplication.shared.isIdleTimerDisabled = isMoving }
        .onDisappear { UIApplication.shared.isIdleTimerDisabled = false }
    }
}

/// Why nothing is on its way now.
private struct TransferNotice: View {
    let computer: ObservedComputer
    let transfers: ObservedTransfers

    var body: some View {
        if let words {
            Text(words)
                .font(.footnote)
                .foregroundStyle(Color.appMuted)
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding(.horizontal, 16)
                .padding(.vertical, 10)
                .background(Color.appCard)
                .overlay(alignment: .bottom) { Divider() }
        }
    }

    private var words: String? {
        switch computer.status {
        case .online: transfers.isTransferDisabled ? text("transfer_disabled") : nil
        case .connecting, .reconnecting: describe(computer.status)
        default: text("transfer_offline")
        }
    }
}

private struct RecordList: View {
    let queue: LogicQueue
    let transfers: Transfers
    let latestReceived: Int64
    let quote: (String, String) -> Void

    @Environment(\.timeZone) private var zone
    @State private var position: String? = "end"
    @State private var seen: Int64 = 0

    var body: some View {
        let records = transfers.observed.records
        let following = position == nil || position == "end"
        ScrollView {
            LazyVStack(spacing: 0) {
                VStack(alignment: .leading, spacing: 4) {
                    if records.isEmpty { Text("transfer_empty") }
                    Text("transfer_folder")
                }
                .font(.footnote)
                .foregroundStyle(Color.appMuted)
                .frame(maxWidth: .infinity, alignment: .leading)
                .id("about")
                ForEach(Array(records.enumerated()), id: \.element.id) { index, record in
                    let previous = index > 0 ? records[index - 1].item : nil
                    let divider = transferDivider(record.item.at, previous?.at, zone: zone)
                    let grouped = divider == nil && previous.map { older in
                        older.isIncoming == record.item.isIncoming && older.at > 0 &&
                            record.item.at >= older.at && record.item.at - older.at <= 120_000
                    } == true
                    VStack(spacing: 8) {
                        if let date = divider {
                            Text(date).font(.caption).foregroundStyle(Color.appMuted).padding(.vertical, 8)
                        }
                        RecordRow(record: record, queue: queue, transfers: transfers, quote: quote, zone: zone)
                    }
                    .padding(.top, grouped ? 3 : 8)
                    .id(record.id)
                }
                Color.clear.frame(height: 1).id("end").accessibilityHidden(true)
            }
            .scrollTargetLayout()
            .padding([.horizontal, .top], 16)
            .padding(.bottom, 7)
        }
        .scrollPosition(id: $position, anchor: .bottom)
        .defaultScrollAnchor(.bottom)
        .scrollDismissesKeyboard(.interactively)
        .onChange(of: following) { if !following { seen = latestReceived } }
        .overlay(alignment: .bottom) {
            if !following {
                let unread = latestReceived > seen
                Button { position = "end" } label: {
                    HStack(spacing: 6) {
                        Image(systemName: "arrow.down")
                        if unread { Text("unread").foregroundStyle(Color.appAccent) }
                        Text("latest")
                    }
                    .font(.subheadline)
                    .foregroundStyle(Color.appText)
                    .padding(.horizontal, 14)
                    .frame(minHeight: 40)
                    .background(Color.appBackground, in: Capsule())
                    .overlay(Capsule().stroke(unread ? Color.appAccent : .appBorder))
                }
                .padding(12)
            }
        }
    }
}

struct RecordRow: View {
    let record: TransferRecord
    let queue: LogicQueue
    let transfers: Transfers
    let quote: (String, String) -> Void
    let zone: TimeZone
    @State private var hasCopied = false

    var body: some View {
        let isIncoming = record.item.isIncoming
        let clock = transferClock(record.item.at, zone: zone)
        VStack(alignment: .trailing, spacing: 3) {
            Group {
                switch record.item.content {
                case .text(let content):
                    TransferText(content: content) { copy(content) }
                case .file(let name, let size, _): FileBubble(record: record, name: safeFileName(name), size: size)
                case .unknown: Text("transfer_unknown").foregroundStyle(Color.appMuted)
                }
            }
            HStack(spacing: 12) {
                Text(words(clock)).accessibilityLabel(clock + " · " + describe(record)).foregroundStyle(record.state == .failed || record.state == .expired ? Color.appDanger : .appMuted)
                if !record.state.isOver && record.state != .unknown {
                    Button("cancel") { queue.post { [transfers, id = record.id] in transfers.cancel(id) } }.fontWeight(.semibold)
                }
            }
            .font(.caption)
        }
        .padding(.horizontal, 12)
        .padding(.vertical, 7)
        .background(isIncoming ? Color.appCard : .appBubble, in: .rect(cornerRadius: 16))
        .modifier(RecordActions(queue: queue, transfers: transfers, record: record, quote: quote))
        .frame(maxWidth: .infinity, alignment: isIncoming ? .leading : .trailing)
        .padding(isIncoming ? .trailing : .leading, 40)
    }

    private func words(_ clock: String) -> String {
        if hasCopied { return clock + " · " + text("copied") }
        if record.state == .done { return record.item.isIncoming ? clock : clock + " ✓✓" }
        if record.state == .waiting && !record.isPreparing && record.item.have == 0 { return clock + " ◷" }
        return clock + " · " + describe(record)
    }

    private func copy(_ content: String) {
        UIPasteboard.general.string = content
        hasCopied = true
        Task {
            try? await Task.sleep(for: .seconds(2))
            hasCopied = false
        }
    }
}

private struct FileBubble: View {
    let record: TransferRecord
    let name: String
    let size: Int64
    @State private var image: UIImage?
    @State private var shown: URL?
    @State private var notice: Notice?

    var body: some View {
        Group {
            if let image, record.state == .done {
                VStack(alignment: .leading, spacing: 4) {
                    let preview = Image(uiImage: image).resizable().scaledToFit()
                        .frame(maxWidth: 240, maxHeight: 180)
                        .clipShape(.rect(cornerRadius: 12))
                        .accessibilityLabel(name)
                    if let file = record.imageURL ?? record.videoURL {
                        Button { open(file) } label: {
                            preview.overlay {
                                if record.videoURL != nil {
                                    Image(systemName: "play.circle.fill").font(.largeTitle).foregroundStyle(.white).shadow(radius: 3)
                                }
                            }
                        }.buttonStyle(.plain)
                        if record.videoURL != nil { Text(verbatim: name).font(.caption).lineLimit(1) }
                    } else {
                        preview
                    }
                    Text(transferSize(size)).font(.footnote).foregroundStyle(Color.appMuted)
                }
            } else {
                fileCard
            }
        }
        .task(id: record.previewURL) {
            image = nil
            guard let file = record.previewURL else { return }
            let thumbnail: UIImage?
            if record.videoURL != nil {
                thumbnail = await PictureDecoder.shared.videoThumbnail(file, id: record.id)
            } else {
                thumbnail = await PictureDecoder.shared.receivedThumbnail(file, id: record.id)
            }
            if !Task.isCancelled { image = thumbnail }
        }
        .quickLookPreview($shown)
        .notice($notice)
    }

    private func open(_ file: URL) {
        if FileManager.default.fileExists(atPath: file.path) { shown = file } else { notice = Notice(id: "transfer_file_missing") }
    }

    private var fileCard: some View {
        let active = size > 0 && (record.state == .moving ||
            (record.state == .waiting && !record.isPreparing && record.item.have > 0))
        let have = max(0, min(record.item.have, size))
        return VStack(alignment: .leading, spacing: 8) {
            if let part = record.partialPhoto {
                PartialPhotoView(part: part, name: name).id(part.path)
            } else if let image, !record.state.isOver {
                Image(uiImage: image).resizable().scaledToFit()
                    .frame(maxWidth: 240, maxHeight: 180)
                    .clipShape(.rect(cornerRadius: 12))
                    .accessibilityLabel(name)
            }
            HStack(spacing: 10) {
                Image(systemName: "doc.text").font(.title3).foregroundStyle(Color.appMuted)
                VStack(alignment: .leading, spacing: 2) {
                    Text(name).lineLimit(2).truncationMode(.middle)
                    // Nobody knows it yet while the file is still being copied.
                    if !record.isPreparing || size > 0 {
                        let bytes = active ? transferSize(have) + " / " + transferSize(size) : transferSize(size)
                        Text(bytes).font(.footnote).foregroundStyle(Color.appMuted)
                    }
                }
            }
            if active {
                ProgressView(value: Double(have), total: Double(size)).accessibilityLabel(describe(record))
            }
            if let received = record.receivedFile {
                Button("transfer_open") { open(received) }.buttonStyle(SideButtonStyle())
            }
        }
    }
}

private struct TransferComposer: View {
    let queue: LogicQueue
    let transfers: Transfers
    @Binding var quotes: [(id: String, words: String)]
    @State private var input = ""

    var body: some View {
        if !quotes.isEmpty {
            Quotes(quotes: quotes.map { $0.words }) { quotes.remove(at: $0) }.padding(.horizontal, 12)
        }
        HStack(alignment: .bottom, spacing: 6) {
            AddFiles(queue: queue, transfers: transfers)
            TextField("transfer_hint", text: $input, axis: .vertical).accessibilityIdentifier("transfer_input").lineLimit(1...6).padding(.vertical, 9)
            Button("send", systemImage: "arrow.up") { send() }.buttonStyle(RoundButtonStyle()).disabled(input.allSatisfy(\.isWhitespace))
        }
        .padding(5)
        .background(Color.appSurface, in: .rect(cornerRadius: 26))
        .overlay(RoundedRectangle(cornerRadius: 26).strokeBorder(Color.appBorder))
        .padding(.horizontal, 12)
        .padding(.vertical, 8)
    }

    private func send() {
        let name = transferTextName()
        let message = quotes.isEmpty ? input : composeMessage(quotes.map { $0.words }, input)
        let replyTo = quotes.last?.id
        queue.post { [transfers] in transfers.sendText(message, fileName: name, replyTo: replyTo) }
        quotes = []
        input = ""
    }
}

/// For text that is too long to be sent as such.
@MainActor
func transferTextName() -> String {
    "\(text("transfer_text_name"))-\(Int64(Date.now.timeIntervalSince1970 * 1000)).txt"
}

private struct AddFiles: View {
    let queue: LogicQueue
    let transfers: Transfers
    @State private var isPasting = false
    @State private var isPickingFiles = false
    @State private var isPickingPhotos = false
    @State private var picked: [PhotosPickerItem] = []
    @State private var notice: Notice?

    var body: some View {
        Menu {
            Button("transfer_paste_image", systemImage: "doc.on.clipboard") { isPasting = true }
            Button("transfer_choose_files", systemImage: "folder") { isPickingFiles = true }
            Button("transfer_choose_photos", systemImage: "photo.on.rectangle") { isPickingPhotos = true }
        } label: {
            Label("transfer_add", systemImage: "plus")
                .labelStyle(.iconOnly)
                .font(.body.weight(.semibold))
                .frame(width: 40, height: 40)
                .foregroundStyle(Color.appText)
                .contentShape(.circle)
        }
        .sheet(isPresented: $isPasting) { PasteImage(queue: queue, transfers: transfers) }
        .fileImporter(isPresented: $isPickingFiles, allowedContentTypes: [.data], allowsMultipleSelection: true) { result in
            guard let urls = try? result.get() else { return }
            for url in urls { send(url.lastPathComponent, FileAtURL(url: url), asFile: true) }
        }
        // The system's own picker hands over only what is chosen, so the album needs no permission.
        .photosPicker(isPresented: $isPickingPhotos, selection: $picked, selectionBehavior: .ordered, preferredItemEncoding: .current)
        .onChange(of: picked) {
            let items = picked
            if items.isEmpty { return }
            picked = []
            Task {
                for item in items {
                    if let file = try? await item.loadTransferable(type: PickedFile.self) {
                        send(file.url.lastPathComponent, FileAtURL(url: file.url, isOurs: true))
                    } else {
                        notice = Notice(id: "transfer_changed")
                    }
                }
            }
        }
        .notice($notice)
    }

    private func send(_ name: String, _ source: FileAtURL, asFile: Bool = false) {
        queue.post { [transfers] in transfers.sendFile(name, from: source, size: nil, asFile: asFile) }
    }
}

/// A photo or a video as it is in the album. The system deletes its file soon, so this has one of its own.
private struct PickedFile: Transferable {
    let url: URL

    static var transferRepresentation: some TransferRepresentation {
        FileRepresentation(importedContentType: .movie, importing: take)
        FileRepresentation(importedContentType: .image, importing: take)
    }

    private static func take(_ received: ReceivedTransferredFile) throws -> PickedFile {
        let folder = FileManager.default.temporaryDirectory.appending(path: UUID().uuidString)
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        let url = folder.appending(path: received.file.lastPathComponent)
        try FileManager.default.copyItem(at: received.file, to: url)
        return PickedFile(url: url)
    }
}

func describe(_ record: TransferRecord) -> String {
    let item = record.item
    var percent: Int64 = 0
    if case .file(_, let size, _) = item.content, size > 0 { percent = transferPercent(item.have, size) }
    switch record.state {
    case .waiting:
        if record.isPreparing { return text("transfer_preparing") }
        return item.have > 0 ? text("transfer_paused", percent) : text("transfer_waiting")
    case .moving: return text("transfer_moving", percent)
    case .done: return text(item.isIncoming ? "transfer_received" : "transfer_sent")
    case .cancelled: return text("transfer_cancelled")
    case .expired: return text("transfer_expired")
    case .failed: return text(key(of: item.loss ?? .other, isHere: item.isIncoming || !record.isKnown, isIncoming: item.isIncoming))
    case .unknown: return text("transfer_unknown")
    }
}

/// `isHere`: this device is the one that ran into it.
private func key(of loss: TransferLoss, isHere: Bool, isIncoming: Bool) -> String {
    switch loss {
    case .noSpace: isHere ? "transfer_no_space" : "transfer_no_space_there"
    case .noFolder: isHere ? "transfer_unwritable" : "transfer_no_folder_there"
    case .unwritable: isHere ? "transfer_unwritable" : "transfer_unwritable_there"
    case .tooLarge: "transfer_too_large"
    case .changed: isIncoming ? "transfer_changed_there" : "transfer_changed"
    case .mismatch: "transfer_mismatch"
    case .other: "transfer_other"
    }
}
