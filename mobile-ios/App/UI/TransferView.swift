import AlulaConnection
import AlulaProtocol
import AlulaSync
import PhotosUI
import QuickLook
import SwiftUI
import UniformTypeIdentifiers

// Text and files between this device and a computer. Nothing in here reaches an agent.

/// Above the sessions, with how many are still on their way.
struct TransferLink: View {
    let transfers: ObservedTransfers
    let onOpen: () -> Void

    var body: some View {
        Button(action: onOpen) {
            HStack(spacing: 10) {
                Label("transfer", systemImage: "arrow.left.arrow.right").foregroundStyle(Color.appText)
                Spacer(minLength: 0)
                if transfers.unfinished > 0 { Text(text("transfer_unfinished", transfers.unfinished)).font(.footnote).foregroundStyle(Color.appMuted) }
                Image(systemName: "chevron.right").font(.caption.bold()).foregroundStyle(Color.appMuted).accessibilityHidden(true)
            }
            .contentShape(.rect)
        }
        .accessibilityIdentifier("open_transfers")
        .listRowBackground(Color.appSurface)
    }
}

/// Above everything else.
struct TransferView: View {
    let queue: LogicQueue
    let paired: PairedComputer
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        let computer = paired.computer.observed
        let transfers = paired.computer.transfers
        NavigationStack {
            VStack(spacing: 0) {
                TransferNotice(computer: computer, transfers: transfers.observed)
                RecordList(queue: queue, transfers: transfers)
                TransferComposer(queue: queue, transfers: transfers)
            }
            .background(Color.appBackground)
            .foregroundStyle(Color.appText)
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .principal) {
                    VStack(spacing: 0) {
                        Text("transfer").font(.headline)
                        Text(computer.name.isEmpty ? paired.addresses.first ?? "" : computer.name).font(.caption).foregroundStyle(Color.appMuted).lineLimit(1)
                    }
                }
                ToolbarItem(placement: .confirmationAction) { Button("close") { dismiss() } }
            }
        }
        .tint(.appAccent)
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
        case .online: transfers.isTooOld ? text("transfer_too_old") : nil
        case .connecting, .reconnecting: describe(computer.status)
        default: text("transfer_offline")
        }
    }
}

private struct RecordList: View {
    let queue: LogicQueue
    let transfers: Transfers

    var body: some View {
        let records = transfers.observed.records
        TimelineView(.periodic(from: .now, by: 30)) { time in
            ScrollViewReader { scroll in
                ScrollView {
                    LazyVStack(spacing: 14) {
                        VStack(alignment: .leading, spacing: 4) {
                            if records.isEmpty { Text("transfer_empty") }
                            Text("transfer_folder")
                        }
                        .font(.footnote)
                        .foregroundStyle(Color.appMuted)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        ForEach(records) { RecordRow(record: $0, now: time.date, queue: queue, transfers: transfers) }
                    }
                    .padding(16)
                }
                .defaultScrollAnchor(.bottom)
                .scrollDismissesKeyboard(.interactively)
                .onChange(of: records.last?.id) { _, newest in
                    if let newest { withAnimation { scroll.scrollTo(newest, anchor: .bottom) } }
                }
            }
        }
    }
}

private struct RecordRow: View {
    let record: TransferRecord
    let now: Date
    let queue: LogicQueue
    let transfers: Transfers
    @State private var hasCopied = false

    var body: some View {
        let isIncoming = record.item.isIncoming
        VStack(alignment: isIncoming ? .leading : .trailing, spacing: 4) {
            Group {
                switch record.item.content {
                case .text(let content):
                    Button { copy(content) } label: { Text(content).multilineTextAlignment(.leading) }
                        .buttonStyle(.plain)
                        .accessibilityHint("copy")
                case .file(let name, let size, _): FileBubble(record: record, name: safeFileName(name), size: size)
                case .unknown: Text("transfer_unknown").foregroundStyle(Color.appMuted)
                }
            }
            .padding(.horizontal, 14)
            .padding(.vertical, 10)
            .background(isIncoming ? Color.appCard : .appBubble, in: .rect(cornerRadius: 16))
            HStack(spacing: 12) {
                Text(words).foregroundStyle(record.state == .failed || record.state == .expired ? Color.appDanger : .appMuted)
                if !record.state.isOver && record.state != .unknown {
                    Button("cancel") { queue.post { [transfers, id = record.id] in transfers.cancel(id) } }.fontWeight(.semibold)
                }
            }
            .font(.footnote)
            .padding(.horizontal, 6)
        }
        .frame(maxWidth: .infinity, alignment: isIncoming ? .leading : .trailing)
        .padding(isIncoming ? .trailing : .leading, 40)
    }

    private var words: String {
        [describeAgo(record.item.at, now: now), hasCopied ? text("copied") : describe(record)].filter { !$0.isEmpty }.joined(separator: " · ")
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
    @State private var shown: URL?
    @State private var notice: Notice?

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            HStack(spacing: 10) {
                Image(systemName: "doc.text").font(.title3).foregroundStyle(Color.appMuted)
                VStack(alignment: .leading, spacing: 2) {
                    Text(name).lineLimit(2).truncationMode(.middle)
                    // Nobody knows it yet while the file is still being copied.
                    if !record.isPreparing || size > 0 { Text(size, format: .byteCount(style: .file)).font(.footnote).foregroundStyle(Color.appMuted) }
                }
            }
            if record.state == .moving && size > 0 {
                ProgressView(value: min(Double(record.item.have), Double(size)), total: Double(size)).accessibilityLabel(describe(record))
            }
            if let received {
                HStack(spacing: 8) {
                    Button("transfer_open") {
                        if FileManager.default.fileExists(atPath: received.path) { shown = received } else { notice = Notice(id: "transfer_file_missing") }
                    }
                    ShareLink(item: received) { Text("transfer_share") }
                }
                .buttonStyle(SideButtonStyle())
            }
        }
        .quickLookPreview($shown)
        .notice($notice)
    }

    /// The app's folder has another path after every update, so only the name was kept.
    private var received: URL? {
        guard record.state == .done, let place = record.place, !place.isEmpty else { return nil }
        return .documentsDirectory.appending(path: place)
    }
}

private struct TransferComposer: View {
    let queue: LogicQueue
    let transfers: Transfers
    @State private var input = ""

    var body: some View {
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
        queue.post { [transfers, input] in transfers.sendText(input, fileName: name) }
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
    @State private var isPickingFiles = false
    @State private var isPickingPhotos = false
    @State private var picked: [PhotosPickerItem] = []
    @State private var notice: Notice?

    var body: some View {
        Menu {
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
        .fileImporter(isPresented: $isPickingFiles, allowedContentTypes: [.data], allowsMultipleSelection: true) { result in
            guard let urls = try? result.get() else { return }
            for url in urls { send(url.lastPathComponent, FileAtURL(url: url)) }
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

    private func send(_ name: String, _ source: FileAtURL) {
        queue.post { [transfers] in transfers.sendFile(name, from: source, size: nil) }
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

private func describe(_ record: TransferRecord) -> String {
    let item = record.item
    var percent: Int64 = 0
    if case .file(_, let size, _) = item.content, size > 0 { percent = item.have * 100 / size }
    switch record.state {
    case .waiting:
        if record.isPreparing { return text("transfer_preparing") }
        return percent > 0 ? text("transfer_paused", percent) : text("transfer_waiting")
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
