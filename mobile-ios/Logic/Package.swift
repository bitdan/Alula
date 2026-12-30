// swift-tools-version: 6.2
import PackageDescription

// The modules that need neither the interface nor the system, so that Linux can build and test them.
// The names start with Alula because Objective-C already has a class called Protocol.
let package = Package(
    name: "Logic",
    platforms: [.iOS(.v17), .macOS(.v14)],
    products: [
        .library(name: "AlulaLogic", targets: ["AlulaProtocol", "AlulaConnection", "AlulaSync", "AlulaNotify", "AlulaMarkdown"]),
    ],
    dependencies: [
        .package(url: "https://github.com/facebook/zstd.git", exact: "1.5.7"),
        // Apple's CryptoKit for other systems, with the same interface. Not part of the app.
        .package(url: "https://github.com/apple/swift-crypto.git", exact: "5.4.0"),
    ],
    targets: [
        .target(
            name: "AlulaProtocol",
            dependencies: [
                .product(name: "libzstd", package: "zstd"),
                .product(name: "Crypto", package: "swift-crypto", condition: .when(platforms: [.linux])),
            ]
        ),
        .target(name: "AlulaConnection", dependencies: ["AlulaProtocol"]),
        .target(name: "AlulaSync", dependencies: ["AlulaConnection", "AlulaProtocol"]),
        .target(name: "AlulaNotify", dependencies: ["AlulaConnection", "AlulaProtocol", "AlulaSync"]),
        .target(name: "AlulaMarkdown"),
        // The computer's side of the handshake, for the tests of the other modules too.
        .target(name: "AlulaTestSupport", dependencies: ["AlulaProtocol"], path: "Tests/AlulaTestSupport"),
        .testTarget(name: "AlulaProtocolTests", dependencies: ["AlulaProtocol", "AlulaTestSupport"]),
        .testTarget(name: "AlulaSyncTests", dependencies: ["AlulaNotify", "AlulaSync", "AlulaTestSupport"]),
        .testTarget(name: "AlulaMarkdownTests", dependencies: ["AlulaMarkdown", "AlulaProtocol", "AlulaTestSupport"]),
    ]
)
