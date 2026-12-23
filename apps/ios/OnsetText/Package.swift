// swift-tools-version: 6.0
import PackageDescription

let package = Package(
    name: "OnsetText",
    platforms: [.iOS("26.0"), .macOS("26.0")],
    products: [.library(name: "OnsetText", targets: ["OnsetText"])],
    targets: [
        .binaryTarget(name: "OnsetTextFFI", path: "Artifacts/OnsetTextFFI.xcframework"),
        .target(name: "OnsetText", dependencies: ["OnsetTextFFI"], path: "Sources/OnsetText"),
    ],
    swiftLanguageModes: [.v5]
)
