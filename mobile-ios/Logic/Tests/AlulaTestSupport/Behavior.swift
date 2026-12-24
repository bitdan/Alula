import AlulaProtocol
import Foundation

/// A file of crates/alula-remote/protocol/behavior, which the Android app is tested against too.
public func readBehavior(_ file: String) throws -> JSONValue {
    // From mobile-ios/Logic/Tests/AlulaTestSupport/Behavior.swift up to the repository.
    let repository = (1...5).reduce(URL(filePath: #filePath)) { path, _ in path.deletingLastPathComponent() }
    let url = repository.appending(path: "crates/alula-remote/protocol/behavior/\(file).json")
    return try parseJson([UInt8](Data(contentsOf: url)))
}
