// swift-tools-version: 6.2
import PackageDescription

// The modules that need neither the interface nor the system, so that Linux can build and test them.
// The names start with Alula because Objective-C already has a class called Protocol.
let package = Package(
    name: "Logic",
    platforms: [.iOS(.v17), .macOS(.v14)],
    products: [
        .library(name: "AlulaProtocol", targets: ["AlulaProtocol"]),
    ],
    dependencies: [
        // Apple's CryptoKit for other systems, with the same interface. Not part of the app.
        .package(url: "https://github.com/apple/swift-crypto.git", exact: "5.4.0"),
    ],
    targets: [
        .target(
            name: "AlulaProtocol",
            dependencies: [
                .product(name: "Crypto", package: "swift-crypto", condition: .when(platforms: [.linux])),
            ]
        ),
        .testTarget(name: "AlulaProtocolTests", dependencies: ["AlulaProtocol"]),
    ]
)
