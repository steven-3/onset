// swift-tools-version: 6.2
import PackageDescription

// The app’s model, built for the Mac so its tests run in seconds:
// `swift test --package-path apps/ios/AppTests`. The Xcode project does not use this package.
let package = Package(
    name: "OnsetApp",
    platforms: [.macOS("26.0")],
    dependencies: [.package(path: "../OnsetText")],
    targets: [
        .target(
            name: "Onset",
            dependencies: [.product(name: "OnsetText", package: "OnsetText")],
            swiftSettings: [
                .defaultIsolation(MainActor.self),
                .enableUpcomingFeature("NonisolatedNonsendingByDefault"),
                .enableUpcomingFeature("InferIsolatedConformances"),
            ]
        ),
        .testTarget(name: "OnsetTests", dependencies: ["Onset"], path: "Tests",
                    swiftSettings: [.defaultIsolation(MainActor.self)]),
    ]
)
