import AVFoundation
import Foundation
import ImageIO
import Photos
import UIKit

// Pictures of conversations on their way to the screen, the album and other apps.

/// What claims to have more is not even begun.
private let maxPixels = 64_000_000

/// In memory. More than any screen shows, and within what every device can draw.
private let shownPixels = 16_000_000.0
private let shownEdge = 8192.0

/// One at a time: a photo takes a lot of memory while it is decoded.
actor PictureDecoder {
    static let shared = PictureDecoder()

    private let thumbnails: NSCache<NSString, UIImage> = {
        let cache = NSCache<NSString, UIImage>()
        cache.totalCostLimit = 12 * 1024 * 1024
        return cache
    }()

    private var thumbnailGeneration = 0

    func clearTransferThumbnails() {
        thumbnailGeneration &+= 1
        thumbnails.removeAllObjects()
    }

    func saveSentPreview(_ copy: URL, name: String, to preview: URL) async {
        let original = URL(filePath: name)
        let image: UIImage?
        if original.isChatVideo {
            let link = copy.appendingPathExtension(original.pathExtension)
            guard (try? FileManager.default.linkItem(at: copy, to: link)) != nil else { return }
            defer { try? FileManager.default.removeItem(at: link) }
            let generator = AVAssetImageGenerator(asset: AVURLAsset(url: link))
            generator.maximumSize = CGSize(width: 384, height: 384)
            generator.appliesPreferredTrackTransform = true
            guard let frame = try? await generator.image(at: .zero) else { return }
            image = UIImage(cgImage: frame.image)
        } else {
            image = thumbnail(copy, edge: 384)
        }
        guard let data = image?.jpegData(compressionQuality: 0.7),
              data.count <= 64 * 1024 else { return }
        try? data.write(to: preview, options: .atomic)
    }

    func receivedThumbnail(_ file: URL, id: String) -> UIImage? {
        let key = "\(id)/\(file.path)" as NSString
        if let cached = thumbnails.object(forKey: key) { return cached }
        guard !Task.isCancelled, let image = thumbnail(file), let pixels = image.cgImage else { return nil }
        thumbnails.setObject(image, forKey: key, cost: pixels.bytesPerRow * pixels.height)
        return image
    }

    func videoThumbnail(_ file: URL, id: String) async -> UIImage? {
        guard file.isFileURL, !Task.isCancelled else { return nil }
        let key = "video/\(id)/\(file.path)" as NSString
        if let cached = thumbnails.object(forKey: key) { return cached }
        let generation = thumbnailGeneration
        let generator = AVAssetImageGenerator(asset: AVURLAsset(url: file))
        generator.maximumSize = CGSize(width: 480, height: 480)
        generator.appliesPreferredTrackTransform = true
        guard let frame = try? await generator.image(at: .zero), generation == thumbnailGeneration, !Task.isCancelled else { return nil }
        let image = UIImage(cgImage: frame.image)
        thumbnails.setObject(image, forKey: key, cost: frame.image.bytesPerRow * frame.image.height)
        return image
    }

    func pastePreview(_ data: Data) -> UIImage? {
        guard let source = CGImageSourceCreateWithData(data as CFData, nil) else { return nil }
        return decode(source, edge: 480)
    }

    /// With the longer side up to `edge`, or as large as can be shown. Nil for what is no picture or too large.
    func decode(_ data: [UInt8], edge: Int? = nil) -> UIImage? {
        guard let source = CGImageSourceCreateWithData(Data(data) as CFData, nil) else { return nil }
        return decode(source, edge: edge)
    }

    /// Use a file-backed source so a large received file need not fit into memory.
    func thumbnail(_ file: URL, edge: Int? = 480) -> UIImage? {
        guard let source = CGImageSourceCreateWithURL(file as CFURL, nil) else { return nil }
        return decode(source, edge: edge)
    }

    private func decode(_ source: CGImageSource, edge: Int?) -> UIImage? {
        guard let properties = CGImageSourceCopyPropertiesAtIndex(source, 0, nil) as? [CFString: Any],
              let width = properties[kCGImagePropertyPixelWidth] as? Int, let height = properties[kCGImagePropertyPixelHeight] as? Int,
              width > 0, height > 0, width <= maxPixels / height
        else { return nil }
        let longer = Double(max(width, height))
        let most = edge.map { Double($0) } ?? min(shownEdge, longer * (shownPixels / Double(width * height)).squareRoot())
        let options: [CFString: Any] = [
            kCGImageSourceCreateThumbnailFromImageAlways: true,
            // Turned the way the camera was held.
            kCGImageSourceCreateThumbnailWithTransform: true,
            kCGImageSourceShouldCacheImmediately: true,
            kCGImageSourceThumbnailMaxPixelSize: Int(max(1, min(longer, most))),
        ]
        return CGImageSourceCreateThumbnailAtIndex(source, 0, options as CFDictionary).map { UIImage(cgImage: $0) }
    }
}

/// By its first bytes. The computer sends nothing else.
nonisolated func ending(of data: [UInt8]) -> String {
    func has(_ at: Int, _ text: String) -> Bool { data.dropFirst(at).starts(with: Array(text.utf8)) }
    if has(1, "PNG") { return "png" }
    if has(0, "GIF8") { return "gif" }
    if has(0, "RIFF") && has(8, "WEBP") { return "webp" }
    if has(0, "BM") { return "bmp" }
    return "jpg"
}

nonisolated func saveReceivedPicture(_ file: URL) async -> String {
    guard await PHPhotoLibrary.requestAuthorization(for: .addOnly) == .authorized else { return "picture_save_refused" }
    do {
        try await PHPhotoLibrary.shared().performChanges {
            PHAssetCreationRequest.forAsset().addResource(with: .photo, fileURL: file, options: nil)
        }
        return "picture_saved"
    } catch {
        return "picture_not_saved"
    }
}

enum SaveResult { case saved, refused, failed }

/// Into the album. The system asks the user the first time.
nonisolated func savePicture(_ id: String, _ data: [UInt8]) async -> SaveResult {
    guard await PHPhotoLibrary.requestAuthorization(for: .addOnly) == .authorized else { return .refused }
    let file = Data(data)
    let name = "Alula-\(id.prefix(12)).\(ending(of: data))"
    do {
        try await PHPhotoLibrary.shared().performChanges {
            let options = PHAssetResourceCreationOptions()
            options.originalFilename = name
            PHAssetCreationRequest.forAsset().addResource(with: .photo, data: file, options: options)
        }
        return .saved
    } catch {
        return .failed
    }
}

private nonisolated func sharedFolder() -> URL {
    FileManager.default.temporaryDirectory.appending(path: "shared-pictures")
}

/// Where another app can read it. Nil when it could not be written.
nonisolated func writeShared(_ id: String, _ data: [UInt8]) async -> URL? {
    deleteShared()
    let file = sharedFolder().appending(path: "Alula-\(id.prefix(12)).\(ending(of: data))")
    do {
        try FileManager.default.createDirectory(at: sharedFolder(), withIntermediateDirectories: true)
        try Data(data).write(to: file, options: [.atomic, .completeFileProtection])
        return file
    } catch {
        return nil
    }
}

/// The other app has read it long before the next one is shared, or this app starts again.
nonisolated func deleteShared() {
    try? FileManager.default.removeItem(at: sharedFolder())
}
