import AlulaMarkdown
import AlulaProtocol
import AlulaSync
import SwiftUI
import UniformTypeIdentifiers

enum MediaKind: String, CaseIterable, Hashable, Sendable {
    case all = "browse_all"
    case pictures = "browse_photos"
    case videos = "browse_videos"
    case files = "browse_files"
    case links = "browse_links"
}

struct MediaFilters: View {
    @Binding var selected: MediaKind

    var body: some View {
        ScrollView(.horizontal, showsIndicators: false) {
            HStack(spacing: 8) {
                ForEach(MediaKind.allCases, id: \.self) { kind in
                    Button(text(kind.rawValue)) { selected = kind }
                        .buttonStyle(.bordered)
                        .tint(selected == kind ? Color.appAccent : Color.appMuted)
                        .accessibilityAddTraits(selected == kind ? .isSelected : [])
                }
            }.padding(.horizontal, 12)
        }
    }
}

extension TransferRecord {
    func matchesMedia(_ kind: MediaKind, query: String) -> Bool {
        switch item.content {
        case .file(let name, _, _):
            let file = URL(filePath: safeFileName(name))
            let category: MediaKind = item.asFile ? .files : file.isChatImage ? .pictures : file.isChatVideo ? .videos : .files
            return (kind == .all || kind == category) && (query.isEmpty || safeFileName(name).localizedCaseInsensitiveContains(query))
        case .text(let words):
            if kind == .all { return !query.isEmpty && words.localizedCaseInsensitiveContains(query) }
            return kind == .links && (query.isEmpty || words.localizedCaseInsensitiveContains(query)) &&
                plainLinkSpans(words).contains { $0.link != nil }
        case .unknown:
            return false
        }
    }
}

extension URL {
    var isChatVideo: Bool { UTType(filenameExtension: pathExtension)?.conforms(to: .movie) == true }
}

struct MessageHit: Identifiable, Sendable {
    let id: String
    let excerpt: String
}

extension Entry {
    func hit(_ query: String) -> MessageHit? {
        for field in [text, tool?.title, tool?.result, tool?.detail].compactMap({ $0 }) {
            guard let range = field.range(of: query, options: .caseInsensitive) else { continue }
            let start = field.index(range.lowerBound, offsetBy: -32, limitedBy: field.startIndex) ?? field.startIndex
            let end = field.index(range.lowerBound, offsetBy: 120, limitedBy: field.endIndex) ?? field.endIndex
            let excerpt = field[start..<end].replacingOccurrences(of: "\n", with: " ").replacingOccurrences(of: "\r", with: " ")
            return MessageHit(id: id, excerpt: (start == field.startIndex ? "" : "…") + excerpt + (end == field.endIndex ? "" : "…"))
        }
        return nil
    }
}

struct BrowseRequest<Value: Equatable & Sendable>: Equatable, Sendable {
    let items: [Value]
    let query: String
    var kind: MediaKind = .all
}

actor MessageBrowser {
    func search(_ request: BrowseRequest<Entry>) -> [MessageHit] {
        guard !request.query.isEmpty else { return [] }
        var hits: [MessageHit] = []
        for item in request.items.reversed() {
            if Task.isCancelled { return [] }
            if let hit = item.hit(request.query) { hits.append(hit) }
        }
        return hits
    }

    func filter(_ request: BrowseRequest<TransferRecord>) -> [TransferRecord] {
        var results: [TransferRecord] = []
        for item in request.items.reversed() {
            if Task.isCancelled { return [] }
            if item.matchesMedia(request.kind, query: request.query) { results.append(item) }
        }
        return results
    }
}
