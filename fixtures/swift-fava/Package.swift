// swift-tools-version: 6.0
import PackageDescription

// `build` is the package `fava-cli swift` writes; see README.md.
let package = Package(
    name: "SwiftFava",
    platforms: [.macOS(.v14)],
    dependencies: [.package(path: "build")],
    targets: [
        .testTarget(
            name: "SwiftFavaTests",
            dependencies: [.product(name: "Fava", package: "build")],
            swiftSettings: [.swiftLanguageMode(.v6)]
        ),
    ]
)
