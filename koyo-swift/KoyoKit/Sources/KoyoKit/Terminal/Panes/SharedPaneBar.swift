import KoyoPhone
import KoyoWire
import SwiftUI

/// Persistent floating pane strip (`PaneStrip` + `+`) hosted directly in `PanePagerController` and
/// positioned vertically via `UIView.transform` in `scrollViewDidScroll` so horizontal swipes move
/// it on the GPU with zero SwiftUI layout or Liquid Glass rebuilds.
struct SharedPaneBar: View {
    let tab: SessionTab
    /// The session of the pane shown, or shown last beside the info, which the strip reads as.
    let beside: SessionID?
    @Binding var current: TabPage
    let scroll: PaneScroll
    let terminals: PaneTerminals
    let chrome: CGFloat
    let split: ((SessionKind) -> Void)?

    var body: some View {
        PaneStrip(
            tab: tab,
            current: $current,
            scroll: scroll,
            split: split
        )
        .reading(as: beside, of: terminals)
        .floatingChrome(chrome)
    }

    /// Distance from the bottom edge of `TabPanes` to the bottom of the floating pane bar for the
    /// pane `info`, or for the tab's info when it's nil: above `Composer` on chats, above `KeyBar`
    /// on terminals when the keyboard is up, and at `Metrics.Page.plusBottom` above the bottom
    /// inset otherwise.
    static func bottomOffset(
        for info: PaneInfo?,
        insetBottom: CGFloat,
        keyboardUp: Bool,
        composerHeight: CGFloat?
    ) -> CGFloat {
        if info?.terminal != nil {
            return keyboardUp
                ? insetBottom + Metrics.Keys.barHeight + 6
                : insetBottom + Metrics.Page.plusBottom
        }
        if info?.chat != nil {
            return insetBottom + ComposerRoom.height(for: composerHeight ?? 0) + 6
        }
        return insetBottom + Metrics.Page.plusBottom
    }
}

extension View {
    /// Fades a persistent floating overlay with `chrome` and disables touches while zoomed out.
    func floatingChrome(_ chrome: CGFloat) -> some View {
        opacity(chrome)
            .animation(.easeOut(duration: 0.2), value: chrome)
            .allowsHitTesting(chrome == 1)
    }
}
