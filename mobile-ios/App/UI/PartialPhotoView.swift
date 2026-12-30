import AlulaSync
import SwiftUI

struct PartialPhotoView: View {
    let part: PartialPhoto
    let name: String
    @State private var image: UIImage?

    var body: some View {
        VStack {
            if let image {
                Image(uiImage: image).resizable().scaledToFit()
                    .frame(maxWidth: 240, maxHeight: 180)
                    .clipShape(.rect(cornerRadius: 12))
                    .accessibilityLabel(name)
            }
        }
        .task(id: part.count) {
            if let preview = await PictureDecoder.shared.thumbnail(part), !Task.isCancelled {
                image = preview
            }
        }
    }
}
