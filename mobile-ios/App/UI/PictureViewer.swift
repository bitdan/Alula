import AlulaProtocol
import AlulaSync
import SwiftUI
import UIKit

/// One picture of a conversation, and the entry that lists it.
struct ViewedPicture: Equatable {
    let entry: String
    let picture: Picture
}

/// All of them, and where to begin.
struct ViewedPictures: Identifiable {
    let id = UUID()
    let all: [ViewedPicture]
    let start: Int
}

/// Its file, for the album and other apps.
private struct LoadedPicture {
    let id: String
    let data: [UInt8]
}

private struct SharedPicture: Identifiable {
    let id = UUID()
    let file: URL
}

/// Pictures of the conversation above everything else.
struct PictureViewer: View {
    let pictures: Pictures
    let all: [ViewedPicture]
    @State private var current: Int
    @State private var loaded: LoadedPicture?
    @State private var message: String?
    @State private var isBusy = false
    @State private var saved = Set<String>()
    @State private var albumWork: Task<Void, Never>?
    @State private var exporting: ExportFile?
    @State private var forwarding: ForwardMessage?
    @State private var shared: SharedPicture?
    @Environment(\.dismiss) private var dismiss

    init(pictures: Pictures, viewed: ViewedPictures) {
        self.pictures = pictures
        all = viewed.all
        _current = State(initialValue: viewed.start)
    }

    var body: some View {
        ZStack {
            Color.black.ignoresSafeArea()
            TabView(selection: $current) {
                ForEach(all.indices, id: \.self) { index in
                    PicturePage(pictures: pictures, viewed: all[index], isCurrent: index == current, isAdjacent: abs(index - current) == 1) {
                        loaded = LoadedPicture(id: all[index].picture.id, data: $0)
                    }
                    .tag(index)
                }
            }
            .tabViewStyle(.page(indexDisplayMode: .never))
            .ignoresSafeArea()
            VStack(spacing: 12) {
                header
                Spacer()
                if let message { Text(text(message)).font(.subheadline).padding(.horizontal, 12).padding(.vertical, 8).background(plate, in: .rect(cornerRadius: 10)) }
                AlbumSave(pictures: pictures, all: all, entry: all[current].entry, saved: $saved, busy: $isBusy, message: $message, work: $albumWork)
                if all.count > 1 { navigation }
                buttons.padding(.bottom, 12)
            }
        }
        .foregroundStyle(.white)
        .tint(.white)
        .preferredColorScheme(.dark)
        .onDisappear { albumWork?.cancel() }
        .onChange(of: current) { _, index in
            if loaded?.id != all[index].picture.id { loaded = nil }
        }
        .task(id: message) {
            guard message != nil, (try? await Task.sleep(for: .seconds(2.5))) != nil else { return }
            message = nil
        }
        .sheet(item: $exporting) { $0 }
        .sheet(item: $forwarding) { ForwardView(queue: pictures.queue, message: $0) }
        .sheet(item: $shared) { ShareSheet(file: $0.file) }
    }

    private var header: some View {
        HStack {
            let image = all[current].picture
            Text(text("picture_details", image.width, image.height, image.bytes.formatted(.byteCount(style: .file))))
                .font(.subheadline).minimumScaleFactor(0.8)
            Spacer()
            Button("close", systemImage: "xmark") { dismiss() }.labelStyle(.iconOnly).font(.body.weight(.semibold)).frame(width: 44, height: 44)
        }
        .padding(.leading, 16)
        .background { Color.black.opacity(0.4).ignoresSafeArea(edges: .top) }
    }

    private var navigation: some View {
        HStack(spacing: 4) {
            Button {
                withAnimation { current = max(0, current - 1) }
            } label: {
                Image(systemName: "chevron.backward").frame(width: 44, height: 44).contentShape(Rectangle())
            }
            .accessibilityLabel("picture_previous")
            .disabled(current == 0)
            Text(text("picture_place", current + 1, all.count)).monospacedDigit()
            Button {
                withAnimation { current = min(all.count - 1, current + 1) }
            } label: {
                Image(systemName: "chevron.forward").frame(width: 44, height: 44).contentShape(Rectangle())
            }
            .accessibilityLabel("picture_next")
            .disabled(current == all.count - 1)
        }
        .font(.subheadline)
        .background(plate, in: .capsule)
    }

    private var buttons: some View {
        HStack(spacing: 24) {
            Button("copy_picture", systemImage: "square.on.square") {
                guard let file else { return }
                isBusy = true
                Task {
                    message = await copyPicture(file.data)
                    isBusy = false
                }
            }
            Button("forward", systemImage: "arrowshape.turn.up.right") {
                forwarding = ForwardMessage(pictures: pictures, images: [all[current]])
            }
            Button("picture_save", systemImage: "square.and.arrow.down") { save() }
            Button("save_as", systemImage: "folder") { share(export: true) }
            Button("picture_share", systemImage: "square.and.arrow.up") { share(export: false) }
        }
        .labelStyle(.iconOnly)
        .font(.subheadline.weight(.semibold))
        .disabled(file == nil || isBusy)
        .opacity(file == nil || isBusy ? 0.5 : 1)
        .padding(.horizontal, 20)
        .frame(minHeight: 48)
        .background(plate, in: .capsule)
    }

    private var file: LoadedPicture? { loaded?.id == all[current].picture.id ? loaded : nil }

    private func save() {
        guard let file, !isBusy else { return }
        isBusy = true
        Task {
            switch await savePicture(file.id, file.data) {
            case .saved:
                saved.insert(file.id)
                message = "picture_saved"
            case .refused: message = "picture_save_refused"
            case .failed: message = "picture_not_saved"
            }
            isBusy = false
            if let message { UIAccessibility.post(notification: .announcement, argument: text(message)) }
        }
    }

    private func share(export: Bool) {
        guard let file, !isBusy else { return }
        isBusy = true
        Task {
            if let written = await writeShared(file.id, file.data) {
                if export { exporting = ExportFile(file: written) } else { shared = SharedPicture(file: written) }
            } else {
                message = "picture_not_shared"
            }
            isBusy = false
        }
    }
}

private let plate = Color(white: 0.16).opacity(0.85)

/// The small one until the large one is there, and instead of it without a connection.
private struct PicturePage: View {
    private struct Load: Equatable {
        let isCurrent: Bool
        let isAdjacent: Bool
        let canLoad: Bool
        let attempt: Int
    }

    let pictures: Pictures
    let viewed: ViewedPicture
    let isCurrent: Bool
    let isAdjacent: Bool
    let onLoaded: ([UInt8]) -> Void
    @State private var small: UIImage?
    @State private var large: UIImage?
    @State private var data: [UInt8]?
    @State private var missing: NoPicture?
    @State private var request: UUID?
    @State private var percent: Int?
    @State private var attempt = 0

    var body: some View {
        let shown = large ?? small ?? thumbInMemory(viewed.picture.id)
        ZStack {
            if let shown { ZoomingPicture(image: shown).accessibilityElement().accessibilityLabel("picture").accessibilityAddTraits(.isImage) }
            if let missing {
                VStack(spacing: 8) {
                    Text(text(shown != nil && missing.canRetry ? "picture_only_small" : missing.reason)).multilineTextAlignment(.center)
                    if missing.canRetry && pictures.canLoad { Button("picture_retry") { attempt += 1 }.fontWeight(.semibold) }
                }
                .modifier(Plate())
            } else if large == nil {
                Text(percent.map { text("picture_downloading", $0) } ?? text("loading_short")).modifier(Plate())
            }
        }
        .ignoresSafeArea()
        .task(id: Load(isCurrent: isCurrent, isAdjacent: isAdjacent, canLoad: pictures.canLoad, attempt: attempt)) { await load() }
    }

    private func load() async {
        request = nil
        percent = nil
        if !isCurrent {
            // One large picture at a time is enough to have in memory.
            large = nil
            data = nil
            missing = nil
            if !isAdjacent {
                small = nil
            } else if shownSmall == nil, let bytes = await pictures.kept(viewed.picture, .thumb), !Task.isCancelled {
                let preview = await PictureDecoder.shared.decode(bytes, edge: 480)
                if !Task.isCancelled { small = preview }
            }
            return
        }
        if let data { return onLoaded(data) }
        missing = nil
        if shownSmall == nil, case .got(let bytes) = await pictures.get(viewed.entry, viewed.picture, .thumb) {
            guard !Task.isCancelled else { return }
            let preview = await PictureDecoder.shared.decode(bytes, edge: 480)
            guard !Task.isCancelled else { return }
            small = preview
        }
        guard !Task.isCancelled else { return }
        let token = UUID()
        request = token
        let result = await pictures.get(viewed.entry, viewed.picture, .full) { value in
            DispatchQueue.main.async {
                if request == token { percent = value }
            }
        }
        guard !Task.isCancelled, request == token else { return }
        request = nil
        guard case .got(let bytes) = result else { return missing = NoPicture(result) }
        let decoded = await PictureDecoder.shared.decode(bytes)
        if Task.isCancelled { return }
        guard let decoded else { return missing = NoPicture(.broken) }
        large = decoded
        data = bytes
        onLoaded(bytes)
    }

    private var shownSmall: UIImage? { small ?? thumbInMemory(viewed.picture.id) }
}

private struct Plate: ViewModifier {
    func body(content: Content) -> some View {
        content.font(.subheadline).padding(12).background(plate, in: .rect(cornerRadius: 10)).padding(24)
    }
}

/// A preview from file.read uses the same zoom gestures as a conversation picture.
struct FilePicture: View {
    let preview: String
    @State private var image: UIImage?
    @State private var broken = false

    var body: some View {
        Group {
            if let image {
                ZoomingPicture(image: image).accessibilityElement().accessibilityLabel("picture").accessibilityAddTraits(.isImage)
            } else if broken {
                Text("picture_broken").foregroundStyle(Color.appMuted)
            } else {
                ProgressView()
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .task {
            guard let data = Data(base64Encoded: preview), data.count <= 256 * 1024,
                  let decoded = await PictureDecoder.shared.decode(Array(data)) else {
                broken = true
                return
            }
            image = decoded
        }
    }
}

/// Two fingers or a double tap enlarge it. At its edge a finger turns the page.
private struct ZoomingPicture: UIViewRepresentable {
    let image: UIImage

    func makeUIView(context: Context) -> ZoomingView {
        ZoomingView(frame: .zero)
    }

    func updateUIView(_ view: ZoomingView, context: Context) {
        view.show(image)
    }
}

private final class ZoomingView: UIScrollView, UIScrollViewDelegate {
    private let picture = UIImageView()
    private var fitted = CGSize.zero

    override init(frame: CGRect) {
        super.init(frame: frame)
        delegate = self
        maximumZoomScale = 8
        showsVerticalScrollIndicator = false
        showsHorizontalScrollIndicator = false
        contentInsetAdjustmentBehavior = .never
        addSubview(picture)
        let doubleTap = UITapGestureRecognizer(target: self, action: #selector(toggleZoom))
        doubleTap.numberOfTapsRequired = 2
        addGestureRecognizer(doubleTap)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) {
        fatalError("Not made from a file")
    }

    func show(_ image: UIImage) {
        if picture.image === image { return }
        picture.image = image
        // While it is enlarged, the large one simply takes the place of the small one.
        if zoomScale == 1 { fitted = .zero }
        setNeedsLayout()
    }

    override func layoutSubviews() {
        super.layoutSubviews()
        if fitted != bounds.size, let size = picture.image?.size, size.width > 0, size.height > 0 {
            fitted = bounds.size
            zoomScale = 1
            let scale = min(bounds.width / size.width, bounds.height / size.height)
            picture.frame = CGRect(x: 0, y: 0, width: size.width * scale, height: size.height * scale)
            contentSize = picture.frame.size
        }
        // In the middle, as long as it is smaller than the screen.
        let x = max(0, (bounds.width - picture.frame.width) / 2)
        let y = max(0, (bounds.height - picture.frame.height) / 2)
        if picture.frame.origin != CGPoint(x: x, y: y) { picture.frame.origin = CGPoint(x: x, y: y) }
    }

    func viewForZooming(in scrollView: UIScrollView) -> UIView? {
        picture
    }

    @objc private func toggleZoom(_ tap: UITapGestureRecognizer) {
        if zoomScale > 1 { return setZoomScale(1, animated: true) }
        let at = tap.location(in: picture)
        let size = CGSize(width: bounds.width / 2.5, height: bounds.height / 2.5)
        zoom(to: CGRect(x: at.x - size.width / 2, y: at.y - size.height / 2, width: size.width, height: size.height), animated: true)
    }
}

private struct ShareSheet: UIViewControllerRepresentable {
    let file: URL

    func makeUIViewController(context: Context) -> UIActivityViewController {
        UIActivityViewController(activityItems: [file], applicationActivities: nil)
    }

    func updateUIViewController(_ controller: UIActivityViewController, context: Context) {}
}
