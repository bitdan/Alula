import AlulaSync
import SwiftUI
import UniformTypeIdentifiers

private struct PastedImage {
    let data: Data
    let name: String
    let preview: UIImage
}

/// Only presented after the user chooses Paste. The confirmed bytes are the ones shown.
struct PasteImage: View {
    let queue: LogicQueue
    let transfers: Transfers
    @Environment(\.dismiss) private var dismiss
    @State private var image: PastedImage?
    @State private var loading = true

    var body: some View {
        NavigationStack {
            Group {
                if let image {
                    Image(uiImage: image.preview)
                        .resizable().scaledToFit()
                        .accessibilityLabel(Text(image.name))
                } else if loading {
                    ProgressView()
                } else {
                    Text("transfer_no_image")
                }
            }
            .padding()
            .navigationTitle("transfer_paste_image")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("cancel") { dismiss() } }
                ToolbarItem(placement: .confirmationAction) {
                    Button("send") {
                        guard let image else { return }
                        let data = image.data
                        let name = image.name
                        self.image = nil
                        dismiss()
                        queue.post { [transfers] in transfers.sendFile(name, from: DataSource(data: data), size: Int64(data.count)) }
                    }
                    .disabled(image == nil)
                }
            }
        }
        .presentationDetents([.medium, .large])
        .task {
            image = await readImage()
            loading = false
        }
    }

    private func readImage() async -> PastedImage? {
        guard let provider = UIPasteboard.general.itemProviders.first,
              let type = provider.registeredTypeIdentifiers.compactMap({ UTType($0) })
                  .first(where: { $0.conforms(to: .image) && $0.preferredFilenameExtension != nil }),
              let suffix = type.preferredFilenameExtension else { return nil }
        let bytes: Data? = await withCheckedContinuation { continuation in
            provider.loadDataRepresentation(forTypeIdentifier: type.identifier) { data, _ in
                continuation.resume(returning: data)
            }
        }
        guard !Task.isCancelled, let bytes,
              let preview = await PictureDecoder.shared.pastePreview(bytes) else { return nil }
        let name = "image-\(Int64(Date.now.timeIntervalSince1970 * 1000)).\(suffix)"
        return PastedImage(data: bytes, name: name, preview: preview)
    }
}
