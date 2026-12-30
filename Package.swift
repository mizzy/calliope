// swift-tools-version: 6.0
import PackageDescription

let package = Package(
    name: "Calliope",
    platforms: [.macOS(.v14)],
    targets: [
        .target(name: "CalliopeCore"),
        .executableTarget(name: "CalliopeIME", dependencies: ["CalliopeCore"]),
        .testTarget(name: "CalliopeCoreTests", dependencies: ["CalliopeCore"]),
        .testTarget(name: "CalliopeIMETests", dependencies: ["CalliopeIME"]),
    ],
    swiftLanguageModes: [.v5]
)
