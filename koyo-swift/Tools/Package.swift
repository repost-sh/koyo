// swift-tools-version: 6.0
import PackageDescription

/// The tools that check the phone's Swift and are built from source, pinned to the commit of each
/// package their Package.resolved names: swift-format, which `script/swift-format` builds into
/// .tools and runs.
let package = Package(
    name: "Tools",
    dependencies: [
        .package(url: "https://github.com/swiftlang/swift-format.git", exact: "604.0.0")
    ]
)
