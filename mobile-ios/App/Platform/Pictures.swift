import AlulaSync
import ImageIO
import UIKit

private struct Quality {
    let edge: Int
    let compression: CGFloat
}

/// Tried one after another until the picture is small enough. The first is sharp enough to read a screenshot.
private let qualities = [
    Quality(edge: 2048, compression: 0.8), Quality(edge: 2048, compression: 0.6), Quality(edge: 1536, compression: 0.6),
    Quality(edge: 1024, compression: 0.5),
]
private let thumbnail = Quality(edge: 192, compression: 0.6)

/// Up to `maxBytes` as a JPEG. Nil when it cannot be read or does not get small enough.
nonisolated func preparePicture(_ file: Data, maxBytes: Int64) -> PreparedImage? {
    guard let picture = decode(file) else { return nil }
    for quality in qualities {
        guard let data = encode(picture, quality) else { return nil }
        if data.count <= maxBytes {
            let size = size(of: picture, quality)
            return encode(picture, thumbnail).map {
                PreparedImage(data: [UInt8](data), thumbnail: [UInt8]($0), width: Int(size.width), height: Int(size.height))
            }
        }
    }
    return nil
}

/// Already turned the way the camera was held, and never larger in memory than what is sent.
private nonisolated func decode(_ file: Data) -> CGImage? {
    let options: [CFString: Any] = [
        kCGImageSourceCreateThumbnailFromImageAlways: true,
        kCGImageSourceCreateThumbnailWithTransform: true,
        kCGImageSourceShouldCacheImmediately: true,
        kCGImageSourceThumbnailMaxPixelSize: qualities[0].edge,
    ]
    guard let source = CGImageSourceCreateWithData(file as CFData, nil) else { return nil }
    return CGImageSourceCreateThumbnailAtIndex(source, 0, options as CFDictionary)
}

private nonisolated func size(of picture: CGImage, _ quality: Quality) -> CGSize {
    let scale = min(1, CGFloat(quality.edge) / CGFloat(max(picture.width, picture.height)))
    return CGSize(width: max(1, (CGFloat(picture.width) * scale).rounded()), height: max(1, (CGFloat(picture.height) * scale).rounded()))
}

/// Draws the pixels anew, so nothing else of the file is left: no place, time or camera.
private nonisolated func encode(_ picture: CGImage, _ quality: Quality) -> Data? {
    let size = size(of: picture, quality)
    let format = UIGraphicsImageRendererFormat()
    format.scale = 1
    // A JPEG has no transparency, and the agents know nothing of wide colors.
    format.opaque = true
    format.preferredRange = .standard
    return UIGraphicsImageRenderer(size: size, format: format).jpegData(withCompressionQuality: quality.compression) { context in
        UIColor.white.setFill()
        context.fill(CGRect(origin: .zero, size: size))
        UIImage(cgImage: picture).draw(in: CGRect(origin: .zero, size: size))
    }
}
