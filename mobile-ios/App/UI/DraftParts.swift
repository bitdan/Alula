import AVFoundation
import AlulaProtocol
import AlulaSync
import PhotosUI
import SwiftUI

// What a message can have besides its text.

/// A button that adds pictures, up to `room` more.
struct AddImages: View {
    let queue: LogicQueue
    let computer: Computer
    let sessionKey: String
    let limits: ImageLimits
    let room: Int
    @Binding var isAdding: Bool
    @Binding var notice: Notice?
    @State private var isPicking = false
    @State private var isTakingPhoto = false
    @State private var picked: [PhotosPickerItem] = []

    var body: some View {
        Menu {
            if CameraView.isAvailable { Button("take_photo", systemImage: "camera") { takePhoto() } }
            Button("choose_images", systemImage: "photo.on.rectangle") { isPicking = true }
        } label: {
            Label("add_images", systemImage: "plus")
                .labelStyle(.iconOnly)
                .font(.body.weight(.semibold))
                .frame(width: 40, height: 40)
                .foregroundStyle(isEnabled ? Color.appText : .appMuted)
                .contentShape(.circle)
        }
        .disabled(!isEnabled)
        // The system's own picker hands over only what is chosen, so the album needs no permission.
        .photosPicker(isPresented: $isPicking, selection: $picked, maxSelectionCount: max(1, room), selectionBehavior: .ordered, matching: .images)
        .onChange(of: picked) {
            let items = picked
            if items.isEmpty { return }
            picked = []
            // One at a time: a photo takes a lot of memory once it is decoded.
            add(items.map { item in { try? await item.loadTransferable(type: Data.self) } })
        }
        .fullScreenCover(isPresented: $isTakingPhoto) {
            CameraView { photo in
                isTakingPhoto = false
                if let photo { add([{ photo.jpegData(compressionQuality: 0.95) }]) }
            }
            .ignoresSafeArea()
        }
    }

    private var isEnabled: Bool { room > 0 && !isAdding }

    private func takePhoto() {
        Task {
            if await AVCaptureDevice.requestAccess(for: .video) { isTakingPhoto = true } else { notice = Notice(id: "no_camera_access") }
        }
    }

    private func add(_ files: [@MainActor () async -> Data?]) {
        isAdding = true
        let maxBytes = limits.bytes
        Task {
            var prepared: [PreparedImage] = []
            for file in files {
                guard let data = await file() else { continue }
                if let one = await Task.detached(operation: { preparePicture(data, maxBytes: maxBytes) }).value { prepared.append(one) }
            }
            let ready = prepared
            let isKept: Bool = await queue.ask { [computer, sessionKey] answer in answer(computer.addImages(sessionKey, ready)) }
            if ready.count < files.count || !isKept { notice = Notice(id: "image_failed") }
            isAdding = false
        }
    }
}

/// With `onRemove`, each can be taken out again.
struct ImageStrip: View {
    let images: [LocalImage]
    var onRemove: ((LocalImage) -> Void)?

    var body: some View {
        if images.count > 1 && onRemove != nil {
            Text(text("album_draft", images.count)).font(.footnote).foregroundStyle(Color.appMuted)
                .frame(maxWidth: .infinity, alignment: .leading).padding(.horizontal, 8)
        }
        ScrollView(.horizontal) {
            HStack(spacing: 8) {
                ForEach(Array(images.enumerated()), id: \.element.id) { index, image in
                    Thumbnail(data: image.thumbnail)
                        .accessibilityLabel(text("image", index + 1))
                        .overlay(alignment: .topTrailing) {
                            if let onRemove {
                                Button { onRemove(image) } label: {
                                    Image(systemName: "xmark").font(.caption.bold()).frame(width: 28, height: 28).background(Color.appSurface.opacity(0.85), in: .circle)
                                }
                                .foregroundStyle(Color.appText)
                                .padding(2)
                                .accessibilityLabel(text("remove_image", index + 1))
                            }
                        }
                }
            }
        }
        .scrollIndicators(.hidden)
    }
}

private struct Thumbnail: View {
    let data: String
    @State private var picture: UIImage?

    var body: some View {
        Color.appBorder
            .overlay { if let picture { Image(uiImage: picture).resizable().scaledToFill() } }
            .frame(width: 72, height: 72)
            .clipShape(.rect(cornerRadius: 10))
            .accessibilityElement()
            .accessibilityAddTraits(.isImage)
            .task(id: data) { picture = Data(base64Encoded: data).flatMap(UIImage.init(data:)) }
    }
}

struct Quotes: View {
    let quotes: [String]
    let onRemove: (Int) -> Void

    var body: some View {
        VStack(spacing: 4) {
            ForEach(quotes.indices, id: \.self) { index in
                HStack(spacing: 0) {
                    Color.appAccent.frame(width: 3)
                    Text(quotes[index]).font(.footnote).foregroundStyle(Color.appMuted).lineLimit(2).padding(.horizontal, 10).padding(.vertical, 8)
                    Spacer(minLength: 0)
                    Button("remove_quote", systemImage: "xmark") { onRemove(index) }
                        .labelStyle(.iconOnly)
                        .font(.footnote.bold())
                        .foregroundStyle(Color.appMuted)
                        .frame(width: 44, height: 44)
                }
                .fixedSize(horizontal: false, vertical: true)
                .background(Color.appCard)
                .clipShape(.rect(cornerRadius: 10))
            }
        }
    }
}
