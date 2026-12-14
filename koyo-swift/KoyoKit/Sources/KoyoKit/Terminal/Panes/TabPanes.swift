import KoyoPhone
import KoyoWire
import SwiftUI

/// A tab of a Mac's layout on the page of a terminal it shows, `live`: its panes one at a time
/// (`PaneNavigator`), the terminal live in its own (`pane`), the others as `PaneCard` draws
/// them. The pane shown is the phone's own (`PaneKeeper`), which no Mac is told: the terminal's
/// own as the page opens, then whichever is swiped to, touched on the strip, split or brought
/// back. Once the one shown is another terminal its host lists, that terminal is the space's tab,
/// live (`show`).
struct TabPanes<Live: View>: View {
    let tab: MacTab
    let live: TerminalKey
    let show: (Session) -> Void
    @ViewBuilder let pane: () -> Live
    @Environment(Navigator.self) private var navigator
    @Environment(Phone.self) private var phone

    var body: some View {
        let current = navigator.panes.shown.shown(in: tab)
        PaneNavigator(layout: tab.layout, current: navigator.panes.shownPane(of: tab)) {
            shownPane in
            if tab.info(shownPane)?.terminal == live.terminal {
                pane()
            } else if let info = tab.info(shownPane) {
                PaneCard(info: info, host: live.host)
            }
        }
        .onAppear { navigator.panes.show(tab.opened, of: tab.key) }
        .onChange(of: session(at: current)?.id) {
            if let other = session(at: current) { show(other) }
        }
    }

    /// The terminal `pane` holds, as its host lists it, when it's another than the live one; nil
    /// for anything else.
    private func session(at pane: UInt64) -> Session? {
        guard let handle = tab.info(pane)?.terminal, handle != live.terminal,
            let listed = phone.terminalLists[live.host]?.first(where: { $0.record.handle == handle }
            )
        else { return nil }
        return .terminal(host: live.host, listed)
    }
}

extension PaneKeeper {
    /// The pane shown of `tab`, which a swipe and the strip change.
    func shownPane(of tab: MacTab) -> Binding<UInt64> {
        Binding(get: { self.shown.shown(in: tab) }, set: { self.show($0, of: tab.key) })
    }
}
