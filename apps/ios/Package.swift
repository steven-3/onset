// swift-tools-version: 6.2
import PackageDescription

// The same files the app and the keyboard compile, built for the Mac so their tests run in
// seconds: `swift test --package-path apps/ios`. The Xcode project does not use this package.
let package = Package(
    name: "Onset",
    platforms: [.macOS("26.0"), .iOS("26.0")],
    dependencies: [.package(path: "OnsetText")],
    targets: [
        .target(
            name: "Onset",
            dependencies: [.product(name: "OnsetText", package: "OnsetText")],
            path: "Shared",
            swiftSettings: [
                .defaultIsolation(MainActor.self),
                .enableUpcomingFeature("NonisolatedNonsendingByDefault"),
                .enableUpcomingFeature("InferIsolatedConformances"),
                // The typing tests play thousands of taps and swipes. Without this they take minutes.
                .unsafeFlags(["-O"], .when(configuration: .debug)),
            ]
        ),
        .testTarget(name: "OnsetTests", dependencies: ["Onset"], path: "Tests",
                    exclude: ["Keys/human-swipes.bin", "Keys/everyday-swipes.bin", "Keys/swipe-model-check.json"],
                    swiftSettings: [.defaultIsolation(MainActor.self)]),
    ]
)
