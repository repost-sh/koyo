import KoyoPhone
import KoyoWire
import SwiftUI

/// Persistent floating pane strip (`PaneStrip` + `+`) hosted directly in `PanePagerController` and
/// positioned vertically via `UIView.transform` in `scrollViewDidScroll` so horizontal swipes move
/// it on the GPU with zero SwiftUI layout or Liquid Glass rebuilds.
struct SharedPaneBar: View {
    let tab: MacTab
    let host: DeviceKey
    @Binding var current: UInt64
    let scroll: PaneScroll
    let terminals: PaneTerminals
    let chrome: CGFloat
    let split: (SessionKind) -> Void

    @Environment(\.colorScheme) private var systemScheme

    var body: some View {
        PaneStrip(
            panes: tab.panes,
            host: host,
            current: $current,
            scroll: scroll,
            split: split
        )
        .environment(\.colorScheme, colorScheme(for: tab.info(current)))
        .floatingChrome(chrome)
    }

    private func colorScheme(for info: PaneInfo?) -> ColorScheme {
        guard let handle = info?.terminal else { return systemScheme }
        let key = TerminalKey(host: host, terminal: handle)
        let background = terminals.session(for: key).background ?? .terminalGround
        return background.isDark ? .dark : .light
    }

    /// Distance from the bottom edge of `TabPanes` to the bottom of the floating pane bar for
    /// `info`: above `Composer` on chats, above `KeyBar` on terminals when the keyboard is up,
    /// and at `Metrics.Page.plusBottom` above the bottom inset otherwise.
    static func bottomOffset(
        for info: PaneInfo,
        insetBottom: CGFloat,
        keyboardUp: Bool,
        composerHeight: CGFloat?
    ) -> CGFloat {
        if info.terminal != nil {
            return keyboardUp
                ? insetBottom + Metrics.Keys.barHeight + 6
                : insetBottom + Metrics.Page.plusBottom
        }
        if info.chat != nil {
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
