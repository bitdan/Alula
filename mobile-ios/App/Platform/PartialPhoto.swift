import AlulaSync
import Foundation
import ImageIO
import UIKit

extension PictureDecoder {
    /// Never put bytes from an unfinished transfer in the thumbnail cache.
    func thumbnail(_ part: PartialPhoto) -> UIImage? {
        guard !Task.isCancelled, let input = FileHandle(forReadingAtPath: part.path) else { return nil }
        defer { try? input.close() }
        let source: CGImageSource? = CGImageSourceCreateIncremental(nil)
        guard let prefix = try? input.read(upToCount: part.count), prefix.count == part.count,
              prefix.starts(with: [0xff, 0xd8, 0xff]),
              let source else { return nil }
        CGImageSourceUpdateData(source, prefix as CFData, false)
        guard CGImageSourceGetCount(source) > 0 else { return nil }
        return decode(source, edge: 384)
    }
}
