import KoyoKit
import KoyoPhone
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
            RootView(phone: phone)
        }
    }
}
