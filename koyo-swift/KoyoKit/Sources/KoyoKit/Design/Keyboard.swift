import UIKit

/// What puts the soft keyboard away across the app, ending first responder in UIKit directly so a
/// view leaving the screen, a popover dismissing or a tap outside never leaves the keyboard behind.
@MainActor
enum Keyboard {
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
