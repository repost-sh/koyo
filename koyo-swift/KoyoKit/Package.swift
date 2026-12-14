// swift-tools-version: 6.2
import PackageDescription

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
            linkerSettings: [
                /// The terminal engine the core links, libghostty-vt, is C++ built against libc++.
                .linkedLibrary("c++")
            ]
        ),
        .testTarget(name: "KoyoKitTests", dependencies: ["KoyoKit"]),
    ]
)
