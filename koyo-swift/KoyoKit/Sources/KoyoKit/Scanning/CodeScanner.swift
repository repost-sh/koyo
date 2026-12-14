import SwiftUI

/// What a scanner does with each code it reads, on the main thread.
public typealias CodeFound = @MainActor @Sendable (String) -> Void

/// What reads a host's code for the join screen: the camera on a phone; in a test, or a debug
/// build told one at launch, a stand-in that yields a code it was given. Scanning is the
/// phone's only way in (`docs/remote.md` 10.3), so there is no other.
@MainActor
public protocol CodeScanner {
    /// The view that scans, calling `found` with each code it reads, as often as it reads one.
    func view(found: @escaping CodeFound) -> AnyView
}

extension EnvironmentValues {
    /// What reads a host's code for the join screen: the camera, unless the app says another.
    @Entry var codeScanner: any CodeScanner = CameraScanner()
}
