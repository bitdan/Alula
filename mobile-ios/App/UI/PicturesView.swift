import AlulaConnection
import AlulaProtocol
import AlulaSync
import SwiftUI

// The pictures in the bubble of a question.

/// The longer side of what a tile shows, the same as on the computer.
private let thumbEdge = 480

/// Decoded ones by id. A message that has just arrived shows the same picture without a gap.
@MainActor private let thumbs: NSCache<NSString, UIImage> = {
    let cache = NSCache<NSString, UIImage>()
    cache.totalCostLimit = 32 * 1024 * 1024
    return cache
}()

@MainActor func thumbInMemory(_ id: String) -> UIImage? {
    thumbs.object(forKey: id as NSString)
}

/// Those of one conversation.
struct Pictures {
    let queue: LogicQueue
    let computer: Computer
    let sessionKey: String
    /// The computer can be asked right now.
    let canLoad: Bool
    /// It is asked without a tap.
    let isAutomatic: Bool
    let open: @MainActor (_ entry: String, _ index: Int) -> Void

    /// A message that has not arrived yet stands for its entry.
    func get(_ entry: String, _ picture: Picture, _ size: PictureSize, progress: (@LogicActor @Sendable (Int) -> Void)? = nil) async -> PictureResult {
        await queue.ask { [computer, sessionKey] in computer.getPicture(sessionKey, entry: entry, picture, size, progress: progress, onResult: $0) }
    }

    /// Only from this device.
    func kept(_ picture: Picture, _ size: PictureSize) async -> [UInt8]? {
        await queue.ask { [computer] in $0(computer.keptPicture(picture, size)) }
    }
}

private struct PicturesKey: EnvironmentKey {
    static let defaultValue: Pictures? = nil
}

private struct LoadsPicturesKey: EnvironmentKey {
    static let defaultValue = true
}

extension EnvironmentValues {
    var pictures: Pictures? {
        get { self[PicturesKey.self] }
        set { self[PicturesKey.self] = newValue }
    }

    /// Whether the pictures of conversations come by themselves now, by the settings and the network.
    var loadsPictures: Bool {
        get { self[LoadsPicturesKey.self] }
        set { self[LoadsPicturesKey.self] = newValue }
    }
}

/// Why there is no picture. With `canRetry` another try may help.
struct NoPicture: Equatable {
    var reason: String
    var canRetry = false

    private init(reason: String, canRetry: Bool) {
        self.reason = reason
        self.canRetry = canRetry
    }

    /// Not asked for yet.
    static let waits = NoPicture(reason: "picture_tap", canRetry: true)

    init(_ why: PictureLoss) {
        self.init(reason: why == .gone ? "picture_gone" : "picture_broken", canRetry: false)
    }

    /// Nil when there is one.
    init?(_ result: PictureResult) {
        switch result {
        case .got: return nil
        case .missing(let why): self.init(why)
        case .offline: self.init(reason: "picture_offline", canRetry: true)
        case .failed: self.init(reason: "picture_failed", canRetry: true)
        }
    }
}

private let gap: CGFloat = 3

/// One large, or rows fitted to the pictures. The space is there before the pictures are.
struct PictureTiles: View {
    let entry: String
    let images: [EntryImage]
    /// Small ones in base64 to show at once, for pictures of this device.
    var previews: [String] = []

    var body: some View {
        if images.count == 1 {
            tile(0).aspectRatio(4 / 3, contentMode: .fit).frame(maxWidth: 230)
        } else {
            VStack(spacing: gap) {
                ForEach(albumRows(images)) { row in
                    if row.second != nil {
                        GeometryReader { bounds in
                            HStack(spacing: gap) {
                                tile(row.id).frame(width: max(0, bounds.size.width - gap) * row.first / row.aspect)
                                tile(row.id + 1)
                            }
                        }
                        .aspectRatio(row.aspect, contentMode: .fit)
                    } else {
                        tile(row.id).aspectRatio(row.aspect, contentMode: .fit)
                    }
                }
            }
            .frame(maxWidth: 263)
        }
    }

    private func tile(_ index: Int) -> some View {
        PictureTile(entry: entry, image: images[index], index: index, preview: previews.indices.contains(index) ? previews[index] : nil)
    }
}

struct PictureTile: View {
    private struct Load: Equatable {
        let picture: Picture?
        let canLoad: Bool
        let isAutomatic: Bool
        let attempt: Int
    }

    let entry: String
    let image: EntryImage
    let index: Int
    let preview: String?
    @Environment(\.pictures) private var pictures
    @State private var shown: UIImage?
    @State private var missing: NoPicture?
    @State private var attempt = 0

    var body: some View {
        Button(action: tap) {
            Color.appBorder
                .overlay { content }
                .clipShape(.rect(cornerRadius: 13))
                .contentShape(.rect)
        }
        .buttonStyle(.plain)
        .accessibilityLabel(text("image", index + 1))
        .accessibilityValue(trouble.map { text($0.reason) } ?? "")
        .task(id: Load(picture: picture, canLoad: pictures?.canLoad == true, isAutomatic: pictures?.isAutomatic == true, attempt: attempt)) { await load() }
    }

    @ViewBuilder private var content: some View {
        // From memory at once, so that nothing is missing when a message has arrived.
        if let shown = shown ?? picture.flatMap({ thumbInMemory($0.id) }) ?? small {
            Image(uiImage: shown).resizable().scaledToFill()
        } else if let trouble {
            Text(text(trouble.reason)).font(.caption).foregroundStyle(Color.appMuted).multilineTextAlignment(.center).padding(8)
        }
    }

    private var small: UIImage? { missing == nil ? preview.flatMap { Data(base64Encoded: $0) }.flatMap(UIImage.init(data:)) : nil }

    private var picture: Picture? { if case .here(let picture) = image { picture } else { nil } }

    private var trouble: NoPicture? { if case .missing(let why) = image { NoPicture(why) } else { missing } }

    private func tap() {
        if trouble?.canRetry == true && pictures?.canLoad == true { attempt += 1 } else if picture != nil { pictures?.open(entry, index) }
    }

    /// From this device or the computer. Tried again once there is a connection.
    private func load() async {
        guard let pictures, let picture else { return }
        if let known = thumbInMemory(picture.id) { return shown = known }
        // Not over a network that costs something, unless the user asks for it.
        let isWanted = pictures.isAutomatic || attempt > 0
        let kept = await isWanted ? nil : pictures.kept(picture, .thumb)
        if Task.isCancelled { return }
        if !isWanted && kept == nil { return missing = .waits }
        let result = if let kept { PictureResult.got(kept) } else { await pictures.get(entry, picture, .thumb) }
        if Task.isCancelled { return }
        if case .got(let data) = result {
            guard let decoded = await PictureDecoder.shared.decode(data, edge: thumbEdge) else { return missing = NoPicture(.broken) }
            thumbs.setObject(decoded, forKey: picture.id as NSString, cost: Int(decoded.size.width * decoded.size.height) * 4)
            shown = decoded
            missing = nil
        } else {
            // The conversation is still being opened, and this runs again after that.
            missing = result == .failed && !pictures.canLoad ? nil : NoPicture(result)
        }
    }
}
