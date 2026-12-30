import AlulaConnection
import AlulaProtocol
import Observation

/// Something the user chose to send. Only the `FileStore` knows how to read it.
public protocol FileSource: Sendable {}

public enum Taken: Equatable, Sendable {
    case ready(size: Int64, sha256: String)
    case lost(TransferLoss)
}

public enum Kept: Equatable, Sendable {
    /// How the system finds it again.
    case at(place: String)
    case lost(TransferLoss)
}

/// The files of one computer: copies of what waits to be sent, and what has arrived in part. They can be
/// large, so they are only ever read and written piece by piece. An item is any text, and not safe as a name.
@LogicActor
public protocol FileStore: AnyObject {
    /// Copies `source`, which may be gone by the time the computer can be reached. Takes a while, so it is
    /// done elsewhere, and `onEnd` is called after this has returned.
    func take(_ item: String, from source: any FileSource, most: Int64, name: String, onEnd: @escaping @LogicActor (Taken) -> Void)
    /// Text that is too long to be sent as such.
    func source(of text: String) -> any FileSource
    /// The copy of what is sent. Nil when it is gone.
    func reader(_ item: String) -> (any FileReader)?
    /// How much of what is received is already here.
    func have(_ item: String) -> Int64
    /// Nil when nothing can be written.
    func writer(_ item: String) -> (any FileWriter)?
    /// Whether all of an incoming file fits on the device.
    func hasSpace(_ item: String, size: Int64) -> Bool
    /// Checks what has arrived, and only then gives it a name and puts it where the user finds it. Like `take`, done elsewhere.
    func keep(_ item: String, name: String, sha256: String, onEnd: @escaping @LogicActor (Kept) -> Void)
    /// Deletes the copy, or the part that is here. Not what was kept.
    func drop(_ item: String, keepPreview: Bool)
    /// Deletes what belongs to none of these.
    func keepOnly(_ items: Set<String>, previews: Set<String>)
    func incomingPath(_ item: String) -> String
    func sentPreview(_ item: String) -> String?
    func destroy()
}

public struct TransferRecord: Equatable, Sendable, Identifiable {
    public var item: TransferItem
    /// The computer has it on its list.
    public var isKnown = true
    /// Still being copied, so nothing is sent yet.
    public var isPreparing = false
    /// Where a received file is. For a received text just not nil. The computer may not have heard of it yet.
    public var place: String?
    /// Local thumbnail only. Never persisted or used as the original file.
    public var sentPreview: String?
    var part: String?
    var receipt: Int64?

    public var id: String { item.id }

    /// Local read cursor. Before receipts were numbered, the computer's timestamp was the cursor.
    public var receivedOrder: Int64 { receipt ?? item.at }

    /// As it is for this device: what is here has arrived, whether the computer knows or not.
    public var state: TransferState { place != nil && !item.state.isOver ? .done : item.state }
}

public struct TransfersState: Equatable, Sendable {
    /// The oldest first.
    public var records: [TransferRecord] = []
    /// Nil until the computer has said so.
    public var limits: TransferLimits?
    /// The computer is there, and does not know how to send and take files.
    public var isTransferDisabled = false
    /// A file is on its way right now.
    public var isMoving = false

    public init() {}

    /// What has arrived from the computer.
    public var received: [TransferRecord] { records.filter(\.isReceived) }
}

public extension TransferRecord {
    var isReceived: Bool { item.isIncoming && state == .done }
}

/// The state for the interface: a copy on the main thread, a moment behind `Transfers.state`.
@MainActor
@Observable
public final class ObservedTransfers {
    public private(set) var records: [TransferRecord] = []
    public private(set) var isTransferDisabled = false
    public private(set) var isMoving = false

    nonisolated init() {}

    func show(_ state: TransfersState) {
        if records != state.records { records = state.records }
        if isTransferDisabled != state.isTransferDisabled { isTransferDisabled = state.isTransferDisabled }
        if isMoving != state.isMoving { isMoving = state.isMoving }
    }
}

/// What a computer takes, as long as it has not said so itself.
private let usualLimits = TransferLimits(bytes: 2 * 1024 * 1024 * 1024, text: 64 * 1024, window: 8 * 1024 * 1024)
/// For what the computer has not heard of. For everything else it keeps the time itself.
private let keptFor: Int64 = 7 * 24 * 60 * 60 * 1000
private let maxRecords = 500
private let maxText = 4 * 1024 * 1024
private let saveAfter: Int64 = 1500
/// Drawing the progress more often would only cost battery.
private let showEvery: Int64 = 250
private let moveAgainAfter: [Int64] = [1000, 2000, 5000, 15_000, 30_000]
private let transfersFile = "transfers"

/// Text and files between this device and one computer. Nothing in here reaches an agent.
@LogicActor
public final class Transfers {
    /// One direction.
    @LogicActor
    private final class Lane {
        let mover: FileMover
        /// What is moved, or being checked.
        var item: String?
        var failures = 0
        var retry: (any Cancellable)?
        var shownAt: Int64 = 0

        init(_ mover: FileMover) {
            self.mover = mover
        }

        func rest() {
            retry?.cancel()
            retry = nil
        }
    }

    private let store: any Store
    private let files: any FileStore
    private let tools: any ConnectionTools
    /// Two of them, so that a large file one way does not hold up the other.
    private let upload: Lane
    private let download: Lane
    private let request: @LogicActor (RemoteOperation, @escaping @LogicActor (Reply) -> Void) -> Void
    /// The computer's address while it is there and can do this.
    private var address: String?
    /// Items with a request on its way.
    private var asking: Set<String> = []
    /// The computer has as many unfinished ones as it takes.
    private var isFull = false
    private var saveTimer: (any Cancellable)?
    private var isDestroyed = false
    private var lastReceipt: Int64 = 0
    private var isShowing = false

    public nonisolated let observed = ObservedTransfers()

    /// Something has arrived.
    var onChange: @LogicActor () -> Void = {}

    public private(set) var state = TransfersState() {
        didSet {
            show()
            if oldValue.received.count != state.received.count { onChange() }
        }
    }

    init(
        store: any Store,
        files: any FileStore,
        tools: any ConnectionTools,
        uploads: FileMover,
        downloads: FileMover,
        request: @escaping @LogicActor (RemoteOperation, @escaping @LogicActor (Reply) -> Void) -> Void
    ) {
        self.store = store
        self.files = files
        self.tools = tools
        upload = Lane(uploads)
        download = Lane(downloads)
        self.request = request
    }

    private var lanes: [Lane] { [upload, download] }
    private var limits: TransferLimits { state.limits ?? usualLimits }

    /// Many changes in a row reach the interface as one.
    private func show() {
        if isShowing { return }
        isShowing = true
        Task { @LogicActor in
            isShowing = false
            let state = state
            onMain { [observed] in observed.show(state) }
        }
    }

    private func preview(_ item: TransferItem) -> String? {
        guard !item.isIncoming, !item.state.isOver || item.state == .done, case .file = item.content else { return nil }
        return files.sentPreview(item.id)
    }

    func restore() {
        state.records = store.readJson(transfersFile).list.map { value in
            var record = decodeRecord(value)
            // The app ended while it was copying, and what it copied from may be out of reach by now.
            if record.isPreparing {
                record.isPreparing = false
                record.item = record.item.failed(.other)
            }
            record.sentPreview = preview(record.item)
            return record
        }.sorted(by: transferOrder)
        lastReceipt = state.received.map(\.receivedOrder).max() ?? 0
        expire()
        files.keepOnly(
            Set(state.records.filter { !$0.state.isOver }.map(\.id)),
            previews: Set(state.records.filter { $0.sentPreview != nil }.map(\.id))
        )
    }

    /// The last read record may already have been trimmed.
    func restoreSeen(_ seen: Int64?) -> Int64 {
        let cursor = seen ?? state.received.filter { $0.receipt == nil }.map(\.receivedOrder).max() ?? 0
        lastReceipt = max(lastReceipt, cursor)
        return cursor
    }

    func online(_ address: String, _ limits: TransferLimits?) {
        self.address = limits == nil ? nil : address
        state.limits = limits
        state.isTransferDisabled = limits == nil
        asking = []
        isFull = false
        for lane in lanes {
            lane.rest()
            lane.failures = 0
        }
        if limits == nil { return }
        expire()
        catchUp()
    }

    /// What is being moved has a connection of its own, and may go on.
    func offline() {
        address = nil
        asking = []
        if state.isTransferDisabled { state.isTransferDisabled = false }
    }

    func received(_ items: [TransferItem]) {
        items.forEach { merge($0) }
        trim()
        saveSoon()
        work()
    }

    func stop() {
        for lane in lanes {
            lane.rest()
            lane.mover.close()
        }
        saveNow()
    }

    func destroy() {
        isDestroyed = true
        stop()
        saveTimer?.cancel()
        state = TransfersState()
        files.destroy()
    }

    // MARK: What the user does

    /// Text that is too long goes as a file with this name.
    public func sendText(_ text: String, fileName: String, replyTo: String? = nil) {
        if isDestroyed || text.allSatisfy(\.isWhitespace) { return }
        if text.utf8.count > limits.text { return sendFile(fileName, from: files.source(of: text), size: nil) }
        add(TransferRecord(item: outgoing(.text(text), replyTo: replyTo), isKnown: false))
        saveNow()
        work()
    }

    /// `size` is nil when nobody knows before it is read.
    public func sendFile(_ name: String, from source: any FileSource, size: Int64?, asFile: Bool = false) {
        if isDestroyed { return }
        let item = outgoing(.file(name: safeFileName(name), size: size ?? 0, sha256: ""), asFile: asFile)
        let most = limits.bytes
        if let size, size > most {
            add(TransferRecord(item: item.failed(.tooLarge), isKnown: false))
            return saveNow()
        }
        add(TransferRecord(item: item, isKnown: false, isPreparing: true))
        saveNow()
        files.take(item.id, from: source, most: most, name: asFile ? "" : name) { [weak self] taken in
            guard let self else { return }
            // Cancelled meanwhile.
            guard find(item.id)?.isPreparing == true else { return files.drop(item.id, keepPreview: false) }
            switch taken {
            case .ready(let size, let sha256):
                change(item.id) {
                    $0.isPreparing = false
                    $0.sentPreview = files.sentPreview(item.id)
                    $0.item.content = .file(name: safeFileName(name), size: size, sha256: sha256)
                }
            case .lost(let loss):
                settle(item.id, item.failed(loss))
            }
            saveNow()
            work()
        }
    }

    public func cancel(_ id: String) {
        guard let record = find(id), !record.state.isOver else { return }
        settle(id, record.item.ended(.cancelled))
        saveNow()
        if record.isKnown { tell(id, .transferCancel(item: id)) }
        work()
    }

    private func outgoing(_ content: TransferContent, replyTo: String? = nil, asFile: Bool = false) -> TransferItem {
        let now = tools.now()
        return TransferItem(id: tools.createId(), from: .me, to: .computer, at: now, content: content, state: .waiting, until: now + keptFor, replyTo: replyTo, asFile: asFile)
    }

    // MARK: In step with the computer

    /// What ended while this device was away does not come by itself.
    private func catchUp() {
        ask(before: nil, open: Set(state.records.filter { $0.isKnown && !$0.item.state.isOver }.map(\.id)))
    }

    private func ask(before: String?, open: Set<String>) {
        request(.transferList(before: before)) { [weak self] reply in
            guard let self else { return }
            switch reply {
            case .success(let data):
                let page = decodeTransferPage(data)
                guard page.items.allSatisfy({ $0.seq != nil }) else { return work() }
                page.items.forEach { merge($0) }
                let open = open.subtracting(page.items.map(\.id))
                if !open.isEmpty && page.more, let last = page.items.last { return ask(before: last.id, open: open) }
                open.forEach { forgotten($0) }
                trim()
                saveNow()
                work()
            case .failure, .tooLong: work()
            case .lost: break
            }
        }
    }

    /// The computer lost its list, or tidied it up.
    private func forgotten(_ id: String) {
        guard let record = find(id), !record.item.state.isOver else { return }
        if !record.item.isIncoming {
            change(id) { $0.isKnown = false }
        } else {
            settle(id, record.item.ended(record.place != nil ? .done : .cancelled))
        }
    }

    private func merge(_ item: TransferItem) {
        guard item.seq != nil else { return }
        guard let known = find(item.id) else { return add(TransferRecord(item: item)) }
        if known.item.state.isOver && !known.isKnown {
            change(item.id) {
                $0.item.at = item.at
                $0.item.seq = item.seq
                $0.isKnown = true
            }
        }
        if known.item.state == .done {
            // A replay may predate the receipt. Never cancel a completed delivery or settle it twice.
            if item.state == .waiting && known.item.isIncoming && known.place != nil {
                tell(item.id, .transferFinish(item: item.id))
            }
            return
        }
        if known.item.state.isOver {
            // This device gave up on it while nobody could hear, or too late.
            if !item.state.isOver { tellAgain(known) } else if item.state == .done { settle(item.id, item) }
        } else if item.state.isOver {
            settle(item.id, item, fromComputer: true)
        } else {
            change(item.id) { record in
                let have = max(item.have, record.item.have)
                record.item = item
                record.item.have = have
                record.isKnown = true
            }
        }
    }

    private func tellAgain(_ record: TransferRecord) {
        if record.item.isIncoming, let loss = record.item.loss {
            tell(record.id, .transferFinish(item: record.id, why: loss))
        } else {
            tell(record.id, .transferCancel(item: record.id))
        }
    }

    private func tell(_ id: String, _ operation: RemoteOperation) {
        guard address != nil, asking.insert(id).inserted else { return }
        request(operation) { [weak self] reply in
            guard let self else { return }
            // Otherwise the next connection has cleared it.
            if case .lost = reply { return }
            asking.remove(id)
            // One that is only now being put in place cannot be called off. The computer says so when it is done.
            if let item = answer(reply) {
                guard item.id == id, item.seq != nil else { return }
                if item.state.isOver { merge(item) }
            }
            // Whatever it said, asking the same again would not help.
            forgotten(id)
            saveSoon()
            work()
        }
    }

    private func answer(_ reply: Reply) -> TransferItem? {
        if case .success(let data) = reply { decodeTransferred(data) } else { nil }
    }

    /// Starts whatever can go on now.
    private func work() {
        if address == nil || isDestroyed { return }
        for record in state.records {
            if record.item.state.isOver || record.item.state == .unknown || record.isPreparing || asking.contains(record.id) { continue }
            if record.item.isIncoming { take(record) } else if !record.isKnown && !isFull { offer(record) }
        }
        startUpload()
        startDownload()
    }

    private func offer(_ record: TransferRecord) {
        let id = record.id
        let operation: RemoteOperation
        switch record.item.content {
        case .text(let text): operation = .transferText(item: id, to: record.item.to, text: text, replyTo: record.item.replyTo)
        case .file(let name, let size, let sha256):
            operation = .transferOffer(item: id, to: record.item.to, name: name, size: size, sha256: sha256, asFile: record.item.asFile)
        case .unknown: return
        }
        asking.insert(id)
        request(operation) { [weak self] reply in
            guard let self else { return }
            switch reply {
            case .lost: return
            case .success:
                asking.remove(id)
                if let item = answer(reply), item.id == id, item.seq != nil { merge(item) } else { settle(id, record.item.failed(.other)) }
            case .failure(let error) where error.code == .notPossible:
                asking.remove(id)
                isFull = true
            case .failure, .tooLong:
                asking.remove(id)
                settle(id, record.item.failed(.other))
            }
            saveNow()
            work()
        }
    }

    private func take(_ record: TransferRecord) {
        if case .text = record.item.content, record.place == nil {
            change(record.id) { $0.place = "" }
            // The computer deletes nothing, but it stops sending once it knows.
            saveNow()
        }
        if find(record.id)?.place != nil { tell(record.id, .transferFinish(item: record.id)) }
    }

    // MARK: Moving files

    private struct NextFile {
        let item: TransferItem
        let name: String
        let size: Int64
        let sha256: String
    }

    private func next(isIncoming: Bool) -> NextFile? {
        for record in state.records {
            guard case .file(let name, let size, let sha256) = record.item.content else { continue }
            let canMove = record.item.state == .waiting || record.item.state == .moving
            if canMove && record.isKnown && record.place == nil && record.item.isIncoming == isIncoming {
                return NextFile(item: record.item, name: name, size: size, sha256: sha256)
            }
        }
        return nil
    }

    private func startUpload() {
        guard let address, upload.item == nil, upload.retry == nil, let file = next(isIncoming: false) else { return }
        let id = file.item.id
        guard let reader = files.reader(id) else { return lose(file.item, .changed) }
        begin(upload, id)
        upload.mover.send(address, item: id, size: file.size, window: limits.window, from: reader) { [weak self] have in
            guard let self else { return }
            progress(upload, id, have)
        } onEnd: { [weak self] end in
            guard let self else { return }
            upload.item = nil
            switch end {
            case .settled(let item): received([item])
            case .deviceFailed: lose(file.item, .changed)
            default: goOnLater(upload, id, end)
            }
            showMoving()
        }
    }

    private func startDownload() {
        guard let address, download.item == nil, download.retry == nil, let file = next(isIncoming: true) else { return }
        let id = file.item.id
        if files.have(id) > file.size { files.drop(id, keepPreview: false) }
        let at = files.have(id)
        guard files.hasSpace(id, size: file.size) else { return lose(file.item, .noSpace) }
        guard let writer = files.writer(id) else { return lose(file.item, .unwritable) }
        begin(download, id)
        if isPreviewPhoto(file.name) { change(id) { $0.part = files.incomingPath(id) } }
        if at == file.size {
            writer.close()
            return check(file)
        }
        download.mover.receive(address, item: id, size: file.size, at: at, into: writer) { [weak self] have in
            guard let self else { return }
            progress(download, id, have)
        } onEnd: { [weak self] end in
            guard let self else { return }
            if end == .received { return check(file) }
            download.item = nil
            switch end {
            case .settled(let item): received([item])
            case .deviceFailed: lose(file.item, files.hasSpace(id, size: file.size) ? .unwritable : .noSpace)
            default: goOnLater(download, id, end)
            }
            showMoving()
        }
    }

    /// The lane stays taken meanwhile, so that it is not fetched again.
    private func check(_ file: NextFile) {
        let id = file.item.id
        files.keep(id, name: safeFileName(file.name), sha256: file.sha256) { [weak self] kept in
            guard let self else { return }
            if download.item == id { download.item = nil }
            // After a cancel the file stays: it is complete, and the user sees it was cancelled too late.
            guard !isDestroyed, let record = find(id) else { return }
            switch kept {
            case .at(let place):
                change(id) {
                    $0.place = place
                    $0.part = nil
                    $0.item.have = file.size
                    if $0.item.state.isOver { $0.item.state = .done }
                }
            case .lost(let loss):
                if !record.item.state.isOver { lose(record.item, loss) }
            }
            showMoving()
            saveNow()
            work()
        }
    }

    private func begin(_ lane: Lane, _ id: String) {
        lane.item = id
        lane.shownAt = 0
        showMoving()
    }

    private func progress(_ lane: Lane, _ id: String, _ have: Int64) {
        lane.failures = 0
        let now = tools.uptime()
        guard let record = find(id) else { return }
        var size: Int64?
        if case .file(_, let whole, _) = record.item.content { size = whole }
        let firstPreview = record.part != nil && record.item.have < previewStart && have >= previewStart
        if !firstPreview && lane.shownAt != 0 && now - lane.shownAt < showEvery && have != size { return }
        lane.shownAt = max(now, 1)
        change(id) {
            $0.item.state = .moving
            $0.item.have = have
        }
        saveSoon()
    }

    private func goOnLater(_ lane: Lane, _ id: String, _ end: MoveEnd) {
        if find(id)?.item.state == .moving {
            change(id) {
                if lane === download { $0.item.have = files.have(id) }
                $0.item.state = .waiting
            }
        }
        // The next connection goes on at once.
        if address == nil { return }
        let delay = moveAgainAfter[min(lane.failures, moveAgainAfter.count - 1)]
        lane.failures += 1
        lane.retry = tools.after(delay) { [weak self] in
            guard let self else { return }
            lane.retry = nil
            // It may have ended on the computer, or not be known there any more.
            if end == .refused { catchUp() } else { work() }
        }
    }

    /// This device cannot send it, or not take it.
    private func lose(_ item: TransferItem, _ loss: TransferLoss) {
        settle(item.id, item.failed(loss))
        saveNow()
        if let record = find(item.id) { tellAgain(record) }
        work()
    }

    // MARK: The list

    private func find(_ id: String) -> TransferRecord? {
        state.records.first { $0.id == id }
    }

    private func add(_ record: TransferRecord) {
        let index = state.records.lastIndex { !transferOrder(record, $0) }.map { $0 + 1 } ?? 0
        var added = record
        if added.isReceived {
            lastReceipt += 1
            added.receipt = lastReceipt
        }
        state.records.insert(added, at: index)
    }

    private func change(_ id: String, _ change: (inout TransferRecord) -> Void) {
        guard let index = state.records.firstIndex(where: { $0.id == id }) else { return }
        let previous = state.records[index]
        var record = previous
        change(&record)
        if !previous.isReceived && record.isReceived && record.receipt == nil {
            lastReceipt += 1
            record.receipt = lastReceipt
        }
        // An older response can arrive after the event that supplied the sequence.
        record.item.seq = previous.item.seq ?? record.item.seq
        var changed = state.records
        changed[index] = record
        if transferOrder(previous, record) || transferOrder(record, previous) { changed.sort(by: transferOrder) }
        state.records = changed
    }

    /// Ends it here, with what belongs to it.
    private func settle(_ id: String, _ item: TransferItem, fromComputer: Bool = false) {
        let thumbnail = preview(item)
        change(id) {
            $0.sentPreview = thumbnail
            $0.part = nil
            $0.isKnown = $0.isKnown || fromComputer
            $0.item = item
            $0.isPreparing = false
        }
        isFull = false
        // What is being checked is let finish: it is not a part any more.
        for lane in lanes where lane.item == id && lane.mover.isMoving {
            lane.item = nil
            lane.mover.cancel()
        }
        if download.item != id { files.drop(id, keepPreview: thumbnail != nil) }
        showMoving()
    }

    private func showMoving() {
        let isMoving = upload.item != nil || download.item != nil
        if state.isMoving != isMoving { state.isMoving = isMoving }
    }

    private func expire() {
        let now = tools.now()
        for record in state.records where !record.isKnown && !record.item.state.isOver && now - record.item.at >= keptFor {
            settle(record.id, record.item.ended(.expired))
        }
    }

    private func trim() {
        var count = state.records.count
        var text = state.records.reduce(0) { $0 + textSize($1) }
        if count <= maxRecords && text <= maxText { return }
        var kept: [TransferRecord] = []
        for record in state.records {
            if (count > maxRecords || text > maxText) && record.item.state.isOver {
                count -= 1
                if record.sentPreview != nil { files.drop(record.id, keepPreview: false) }
                text -= textSize(record)
            } else {
                kept.append(record)
            }
        }
        state.records = kept
    }

    private func textSize(_ record: TransferRecord) -> Int {
        if case .text(let text) = record.item.content { text.utf8.count } else { 0 }
    }

    func saveNow() {
        saveTimer?.cancel()
        saveTimer = nil
        if !isDestroyed { store.writeJson(transfersFile, .array(state.records.map(encodeRecord))) }
    }

    private func saveSoon() {
        if saveTimer == nil { saveTimer = tools.after(saveAfter) { [weak self] in self?.saveNow() } }
    }
}

private extension TransferItem {
    func failed(_ loss: TransferLoss) -> TransferItem {
        var item = ended(.failed)
        item.loss = loss
        return item
    }

    func ended(_ state: TransferState) -> TransferItem {
        var item = self
        item.state = state
        item.until = nil
        return item
    }
}

private func encodeRecord(_ saved: TransferRecord) -> JSONValue {
    let item = saved.item
    var fields: [String: JSONValue?] = [
        "item": .string(item.id),
        "from": encodePlace(item.from),
        "to": encodePlace(item.to),
        "at": .number(Double(item.at)),
        "replyTo": text(item.replyTo),
        "asFile": item.asFile ? .bool(true) : nil,
        "seq": item.seq.map { .number(Double($0)) },
        "have": .number(Double(item.have)),
        // Nothing is on its way while the app does not run.
        "state": .string((item.state == .moving ? .waiting : item.state).rawValue),
        "why": text(item.loss?.rawValue),
        "until": item.until.map { .number(Double($0)) },
    ]
    switch item.content {
    case .text(let content): fields["text"] = JSONValue.string(content)
    case .file(let name, let size, let sha256):
        fields["name"] = JSONValue.string(name)
        fields["size"] = JSONValue.number(Double(size))
        fields["sha256"] = JSONValue.string(sha256)
    case .unknown: break
    }
    return record([
        "item": record(fields),
        "known": .bool(saved.isKnown),
        "preparing": .bool(saved.isPreparing),
        "place": text(saved.place),
        "receipt": saved.receipt.map { .number(Double($0)) },
    ])
}

private func encodePlace(_ place: TransferPlace) -> JSONValue {
    switch place {
    case .me: record(["kind": .string("me")])
    case .computer: record(["kind": .string("computer")])
    case .device(let id, let name): record(["kind": .string("device"), "device": .string(id), "name": .string(name)])
    }
}

private func decodeRecord(_ value: JSONValue?) -> TransferRecord {
    let saved = value.fields
    return TransferRecord(
        item: decodeTransferItem(saved["item"]), isKnown: saved["known"].flag, isPreparing: saved["preparing"].flag, place: saved["place"].textOrNil,
        receipt: saved["receipt"].numberOrNil
    )
}
