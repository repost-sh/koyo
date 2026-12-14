import KoyoKit
import SwiftUI
import UIKit

/// The iPhone app (`docs/remote.md` 11): one window on KoyoKit's phone, which keeps its state
/// in the app's Application Support and goes by the name iOS gives the device.
@main
struct KoyoApp: App {
    @State private var phone = Phone(
        folder: URL.applicationSupportDirectory.appending(
            path: "Koyo",
            directoryHint: .isDirectory
        ),
        name: UIDevice.current.name,
        release: Bundle.main.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String
            ?? ""
    )

    var body: some Scene {
        WindowGroup {
            RootView(phone: phone, scanner: Self.scanner)
        }
    }

    /// The camera. A debug build launched with `-scanned-code <code>` reads that code instead,
    /// once, as the UI tests launch it on the Simulator, which has no camera; a release build has
    /// no such way in.
    private static let scanner: any CodeScanner = {
        #if DEBUG
        if let code = UserDefaults.standard.string(forKey: "scanned-code") {
            return GivenCodeScanner(code: code)
        }
        #endif
        return CameraScanner()
    }()
}

#if DEBUG
/// Reads the code it was given the first time its view appears, as a camera reads a code held up
/// to it once: a join screen that comes back, as when this phone is removed, reads nothing.
@MainActor
private final class GivenCodeScanner: CodeScanner {
    private var code: String?

    init(code: String) {
        self.code = code
    }

    func view(found: @escaping @MainActor @Sendable (String) -> Void) -> AnyView {
        AnyView(
            Color.black.task { [self] in
                if let code {
                    self.code = nil
                    found(code)
                }
            }
        )
    }
}
#endif
