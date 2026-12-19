import SwiftUI

extension EnvironmentValues {
    /// Whether what's drawn here moves on its own, a chat's glow and its clock: not on a pane out
    /// of sight, nor while the app isn't in front.
    @Entry var liveAnimations = true
}
