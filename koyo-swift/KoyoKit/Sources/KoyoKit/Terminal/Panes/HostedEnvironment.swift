import KoyoPhone
import Observation
import SwiftUI

/// Per-pane visibility box mutated only for panes whose visibility actually flips at swipe start
/// or settle, keeping offscreen panes paused at rest without invalidating sibling panes.
@MainActor
@Observable
final class PaneVisibility {
    var visible: Bool

    init(_ visible: Bool) {
        self.visible = visible
    }
}

/// KoyoKit SwiftUI environment values bridged across `PanePagerController`'s child
/// `UIHostingController` boundary so callers never forward them manually.
struct HostedEnvironment {
    let phone: Phone?
    let navigator: Navigator?
    let terminalZoom: CGFloat
    let liveAnimations: Bool
}

/// Applies `HostedEnvironment` inside a child `UIHostingController` without type erasure.
struct HostedContent<Body: View>: View {
    let environment: HostedEnvironment
    let bodyView: Body

    var body: some View {
        bodyView
            .environment(environment.phone)
            .environment(environment.navigator)
            .environment(\.terminalZoom, environment.terminalZoom)
            .environment(\.liveAnimations, environment.liveAnimations)
    }
}

/// Concrete child-controller root for one pane: observes only its own `PaneVisibility` box.
struct PaneSlot<Pane: Hashable & Sendable, Content: View>: View {
    let pane: Pane
    let visibility: PaneVisibility
    let environment: HostedEnvironment
    let content: (Pane, Bool) -> Content

    var body: some View {
        HostedContent(environment: environment, bodyView: content(pane, visibility.visible))
    }
}
