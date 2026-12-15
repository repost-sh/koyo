import SwiftUI

extension EnvironmentValues {
    /// Whether what's drawn here moves on its own, a chat's glow and its clock: not on a card
    /// that isn't live, nor while the app isn't in front.
    @Entry var liveAnimations = true
}
