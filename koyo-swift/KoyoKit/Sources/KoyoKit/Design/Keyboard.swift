import Combine
import SwiftUI
import UIKit

/// What puts the soft keyboard away across the app, ending first responder in UIKit directly so a
/// view leaving the screen, a popover dismissing or a tap outside never leaves the keyboard behind.
@MainActor
enum Keyboard {
    /// How tall the keyboard stands, each time it has come up.
    static let shown = NotificationCenter.default
        .publisher(for: UIResponder.keyboardDidShowNotification)
        .compactMap { ($0.userInfo?[UIResponder.keyboardFrameEndUserInfoKey] as? CGRect)?.height }

    /// Ends editing in every window of the app and resigns the active responder at once.
    static func dismiss() {
        for scene in UIApplication.shared.connectedScenes {
            guard let windowScene = scene as? UIWindowScene else { continue }
            for window in windowScene.windows {
                window.endEditing(true)
            }
        }
        UIApplication.shared.sendAction(
            #selector(UIResponder.resignFirstResponder),
            to: nil,
            from: nil,
            for: nil
        )
    }
}

/// How tall the keyboard stood the last time it showed with the iPhone held as it is, upright or
/// sideways, kept on this phone.
@propertyWrapper
struct KeyboardHeight: DynamicProperty {
    @AppStorage(Preferences.keyboardHeight) private var upright: Double
    @AppStorage(Preferences.keyboardHeightSideways) private var sideways: Double
    @Environment(\.verticalSizeClass) private var height

    var wrappedValue: CGFloat {
        get { height == .compact ? sideways : upright }
        nonmutating set {
            guard newValue != wrappedValue else { return }
            if height == .compact { sideways = newValue } else { upright = newValue }
        }
    }
}
