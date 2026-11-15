// swift-tools-version: 6.0
import PackageDescription

let package = Package(
    name: "NativeRelayContract",
    platforms: [.macOS(.v15)],
    products: [.executable(name: "relay-scenarios", targets: ["RelayScenarios"])],
    targets: [
        .target(name: "NativeRelay"),
        .executableTarget(name: "RelayScenarios", dependencies: ["NativeRelay"]),
    ]
)
