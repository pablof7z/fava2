// swift-tools-version: 6.0
import PackageDescription

// `build` is the package `fava-cli swift` writes; see README.md.
let package = Package(
    name: "FavaUniffiBench",
    platforms: [.macOS(.v14)],
    dependencies: [.package(path: "build")],
    targets: [
        .executableTarget(
            name: "crossing-bench",
            dependencies: [.product(name: "Fava", package: "build")],
            path: "Sources/crossing-bench"
        ),
    ]
)
