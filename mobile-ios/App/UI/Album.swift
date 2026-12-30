import AlulaProtocol
import AlulaSync
import SwiftUI

struct AlbumRow: Identifiable {
    let id: Int
    let first: CGFloat
    let second: CGFloat?
    var aspect: CGFloat { second.map { first + $0 } ?? min(2, max(1.15, first)) }
}

private func aspect(_ image: EntryImage) -> CGFloat {
    let size: (Int, Int)
    switch image {
    case .here(let picture): size = (picture.width, picture.height)
    case .coming(let w, let h): size = (w ?? 0, h ?? 0)
    case .missing: return 1
    }
    guard size.0 > 0, size.1 > 0 else { return 1 }
    return min(1.75, max(0.7, CGFloat(size.0) / CGFloat(size.1)))
}

func albumRows(_ images: [EntryImage]) -> [AlbumRow] {
    var rows: [AlbumRow] = []
    var at = 0
    while at < images.count {
        let first = aspect(images[at])
        let second = at + 1 < images.count ? aspect(images[at + 1]) : nil
        let solo = (images.count - at) % 2 == 1 && (second == nil || first >= 1.25)
        rows.append(AlbumRow(id: at, first: first, second: solo ? nil : second))
        at += solo ? 1 : 2
    }
    return rows
}

/// The viewer spans the conversation. Save only originals from the selected message.
private func albumOriginals(_ all: [ViewedPicture], entry: String) -> [ViewedPicture] {
    var seen = Set<String>()
    return all.filter { $0.entry == entry && seen.insert($0.picture.id).inserted }
}

struct AlbumSave: View {
    let pictures: Pictures
    let all: [ViewedPicture]
    let entry: String
    @Binding var saved: Set<String>
    @Binding var busy: Bool
    @Binding var message: String?
    @State private var attempted = Set<String>()
    @State private var saving: String?
    @Binding var work: Task<Void, Never>?

    var body: some View {
        let originals = albumOriginals(all, entry: entry)
        let pending = originals.filter { !saved.contains($0.picture.id) }
        Group {
            if let saving {
                Text(saving).padding(.horizontal, 14).frame(minHeight: 44)
            } else if originals.count > 1 {
                if pending.isEmpty {
                    Text(text("album_done", originals.count, originals.count)).padding(.horizontal, 14).frame(minHeight: 44)
                } else {
                    Button {
                        start(pending)
                    } label: {
                        Text(attempted.contains(entry)
                            ? text("album_retry", originals.count - pending.count, pending.count)
                            : text("album_save", pending.count))
                            .padding(.horizontal, 14).frame(minHeight: 44)
                    }
                    .disabled(busy)
                }
            }
        }
        .font(.subheadline)
        .background(Color(white: 0.16).opacity(0.85), in: .capsule)
    }

    private func start(_ pending: [ViewedPicture]) {
        guard !busy else { return }
        busy = true
        attempted.insert(entry)
        work = Task { @MainActor in
            defer {
                busy = false
                saving = nil
                work = nil
            }
            for (index, item) in pending.enumerated() {
                if Task.isCancelled { return }
                saving = text("album_saving", index + 1, pending.count)
                guard case .got(let bytes) = await pictures.get(item.entry, item.picture, .full) else { continue }
                if Task.isCancelled { return }
                switch await savePicture(item.picture.id, bytes) {
                case .saved: saved.insert(item.picture.id)
                case .failed: continue
                case .refused:
                    message = "picture_save_refused"
                    return
                }
            }
        }
    }
}
