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

/// The iPhone app's code (`docs/remote.md` 11), in three layers, each a target: KoyoWire, what the
/// phone's Rust core says and is asked, which depends on nothing of Koyo's; KoyoPhone, the core in
/// Swift and the phone's model of it, which imports no UI framework; and KoyoKit, the screens,
/// with the terminal they draw. The app takes KoyoKit and the KoyoPhone it hands its screens. The
/// core is `script/phone`'s XCFramework of koyo-phone's static library, for an iPhone and for the
/// Simulator, made under koyo-rs/target/phone. The tests of all three are one target's.
let package = Package(
    name: "KoyoKit",
    platforms: [.iOS(.v26)],
    products: [.library(name: "KoyoKit", targets: ["KoyoKit", "KoyoPhone"])],
    targets: [
        .binaryTarget(
            name: "KoyoPhoneCore",
            path: "../../koyo-rs/target/phone/KoyoPhoneCore.xcframework"
        ),
        .target(name: "KoyoWire", swiftSettings: checked),
        .target(
            name: "KoyoPhone",
            dependencies: ["KoyoWire", "KoyoPhoneCore"],
            swiftSettings: checked,
            linkerSettings: [
                /// The terminal engine the core links, libghostty-vt, is C++ built against libc++.
                .linkedLibrary("c++")
            ]
        ),
        .target(
            name: "KoyoKit",
            dependencies: ["KoyoWire", "KoyoPhone", "KoyoPhoneCore"],
            resources: [.process("Terminal/tick.caf")],
            swiftSettings: checked
        ),
        .testTarget(
            name: "KoyoKitTests",
            dependencies: ["KoyoWire", "KoyoPhone", "KoyoKit"],
            swiftSettings: checked
        ),
    ]
)
