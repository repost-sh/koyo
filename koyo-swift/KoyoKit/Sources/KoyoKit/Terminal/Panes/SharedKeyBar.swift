import KoyoPhone
import KoyoWire
import SwiftUI

/// Persistent terminal `KeyBar` hosted directly in `PanePagerController` and positioned via
/// `UIView.transform` in `scrollViewDidScroll`: stays fixed across adjacent terminal panes on
/// 120 Hz swipes without rebuilding Liquid Glass chrome or resetting middle-key scroll position,
/// and slides cleanly with the terminal edge when swiping to or from a chat or other pane.
struct SharedKeyBar: View {
    let session: TerminalSession?
    let terminals: PaneTerminals
    let keys: String
    @Environment(Phone.self) private var phone
    @Environment(\.colorScheme) private var appearance

    var body: some View {
        let shownKeys = KeyBarKeys(stored: keys).shown
        let ground = session.flatMap {
            $0.background ?? phone.terminalColors(of: $0.key.host)?.background
        }
        let colorScheme: ColorScheme = ground.map { $0.isDark ? .dark : .light } ?? appearance
        KeyBar(
            input: terminals.input,
            keys: shownKeys,
            keyboardUp: true,
            compose: { [terminals] in terminals.composing = true }
        ) { [input = terminals.input] in
            ShortcutsMenu(input: input)
        }
        .environment(\.colorScheme, colorScheme)
    }

    /// Distance from the bottom edge of `TabPanes` to the bottom of the floating key bar for
    /// the pane `info`, nil for the tab's info: `insetBottom` for terminal panes while the keyboard
    /// is up, or `nil` otherwise.
    static func bottomOffset(
        for info: PaneInfo?,
        insetBottom: CGFloat,
        keyboardUp: Bool
    ) -> CGFloat? {
        guard info?.terminal != nil, keyboardUp else { return nil }
        return insetBottom
    }
}
