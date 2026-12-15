import KoyoKit
import KoyoPhone
import SwiftUI
import UIKit

/// The iPhone app (`docs/remote.md` 11): one window on KoyoKit's phone, which keeps its state
/// in the app's Application Support, goes by the name iOS gives the device, and runs the build its
/// Info.plist says: its release, and the commit `script/phone` built it from.
@main
struct KoyoApp: App {
    @State private var phone = Phone(
        folder: URL.applicationSupportDirectory.appending(
            path: "Koyo",
            directoryHint: .isDirectory
        ),
        name: UIDevice.current.name,
        release: Bundle.main.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String
            ?? "",
        commit: Bundle.main.object(forInfoDictionaryKey: "KoyoCommit") as? String ?? "",
        clock: ContinuousClock()
    )

    var body: some Scene {
        WindowGroup {
            RootView(phone: phone)
        }
    }
}
