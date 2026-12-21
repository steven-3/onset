// swift-tools-version: 6.0
import PackageDescription

let package = Package(
    name: "InflectCore",
    platforms: [
        .macOS(.v14),
    ],
    products: [
        .library(
            name: "InflectCore",
            targets: ["InflectCore"]
        ),
    ],
    targets: [
        .binaryTarget(
            name: "InflectCoreFFI",
            path: "Artifacts/InflectCoreFFI.xcframework"
        ),
        .target(
            name: "InflectCore",
            dependencies: ["InflectCoreFFI"],
            path: "Sources/InflectCore",
            linkerSettings: [
                .linkedFramework("AppKit"),
                .linkedFramework("ApplicationServices"),
                .linkedFramework("AudioToolbox"),
                .linkedFramework("AVFoundation"),
                .linkedFramework("Carbon"),
                .linkedFramework("CoreAudio"),
                .linkedFramework("CoreFoundation"),
                .linkedFramework("CoreGraphics"),
                .linkedFramework("Security"),
            ]
        ),
        .executableTarget(
            name: "InflectCoreSmoke",
            dependencies: ["InflectCore"],
            path: "Sources/InflectCoreSmoke"
        ),
    ]
)
