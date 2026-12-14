// swift-tools-version: 6.2
import PackageDescription

/// What every target is built with: every warning an error, as Clippy's are in koyo-rs, and two of
/// Swift's coming rules, both checks alone: `any` before every existential type, and a file using
/// only what the modules it imports itself declare. The app's targets take the same from
/// Koyo.xcconfig.
let checked: [SwiftSetting] = [
    .treatAllWarnings(as: .error),
    .enableUpcomingFeature("ExistentialAny"),
    .enableUpcomingFeature("MemberImportVisibility"),
]

/// The iPhone app's code (`docs/remote.md` 11): the phone's Rust core in Swift, its screens and
/// its terminal, with their tests. The core is `script/phone`'s XCFramework of koyo-phone's
/// static library, for an iPhone and for the Simulator, made under koyo-rs/target/phone.
let package = Package(
    name: "KoyoKit",
    platforms: [.iOS(.v26)],
    products: [.library(name: "KoyoKit", targets: ["KoyoKit"])],
    targets: [
        .binaryTarget(
            name: "KoyoPhoneCore",
            path: "../../koyo-rs/target/phone/KoyoPhoneCore.xcframework"
        ),
        .target(
            name: "KoyoKit",
            dependencies: ["KoyoPhoneCore"],
            swiftSettings: checked,
            linkerSettings: [
                /// The terminal engine the core links, libghostty-vt, is C++ built against libc++.
                .linkedLibrary("c++")
            ]
        ),
        .testTarget(name: "KoyoKitTests", dependencies: ["KoyoKit"], swiftSettings: checked),
    ]
)
