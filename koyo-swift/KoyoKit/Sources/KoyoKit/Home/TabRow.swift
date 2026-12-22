import KoyoPhone
import KoyoWire
import SwiftUI

/// A tab of a Mac's layout on its row of a worktree's card on the home, as the Mac's sidebar lists
/// it: called as the Mac calls it, a terminal group alone by its own title, else headed as a
/// session's screen heads the tab, by the session of the page shown of it, its
/// badge stacked for several pages, and at its end what goes on in all its sessions, or a chevron;
/// it opens the tab's screen on that page, the one this phone showed of it last, else the one the
/// Mac shows. Held, it offers Close Tab, which the Mac closes, as a session's menu closes it
/// (`PaneKeeper.close`); or, for a terminal group alone, Close Terminal Group, which ends the group's
/// terminals on every device, as each one's Close does, the group going with the last of them.
/// Either asks first of the terminals it ends, as the Mac asks.
struct TabRow: View {
    let tab: Directory.Tab
    /// Told what asking a host something from its menu came to: its failure, or nil.
    let asked: (DeviceKey, PhoneFailure?) -> Void
    @State private var ending: [TerminalSummary]?
    @Environment(Navigator.self) private var navigator
    @Environment(Phone.self) private var phone

    var body: some View {
        let shown = SessionTab(opened)
        let headed = tab.session(headed: navigator.panes.headed(in: shown))
        Button {
            navigator.panes.show(navigator.panes.shown.page(of: shown), of: shown)
            navigator.open(headed.route)
        } label: {
            RowLabel(
                session: headed,
                title: tab.title(headed: headed.id),
                stacked: shown.panes.count > 1,
                activity: tab.activity
            )
        }
        .buttonStyle(.plain)
        .contextMenu {
            Button(tab.isGroup ? Words.closeTerminalGroup : Words.closeTab, systemImage: "xmark") {
                guard tab.isGroup else { return close() }
                let host = tab.mac.key.host
                let ending = tab.mac.ending {
                    phone.listedTerminal(TerminalKey(host: host, terminal: $0))
                }
                if ending.isEmpty {
                    close()
                } else {
                    self.ending = ending
                }
            }
        }
        .onAppear {
            for session in tab.sessions {
                session.preload(on: phone)
            }
        }
        .accessibilityElement(children: .combine)
        .accessibilityIdentifier(tab.accessibilityID)
        .closeConfirmation(about: $ending, asked: Words.closeTerminals) { _ in close() }
    }

    /// The tab the row leads to, opened on the page the Mac shows of it, as its worktree's layout
    /// says, else on its first: what's read of the layouts is that one worktree's.
    private var opened: MacTab {
        tab.mac.opened(on: tab.mac.shownOnTheMac(of: phone))
    }

    /// Closes the tab on its Mac; or, a terminal group alone, ends each of its terminals on every
    /// device.
    private func close() {
        guard tab.isGroup else {
            Task {
                asked(tab.mac.mac, await navigator.panes.close(tab.pane, of: tab.mac, whole: true))
            }
            return
        }
        let shown = SessionTab(opened)
        let terminals = shown.panes.compactMap { shown.session($0) }.compactMap {
            Session.open($0, on: phone)
        }
        Task {
            var failed: PhoneFailure?
            for terminal in terminals {
                let failure = await phone.perform(terminal.closeRequest)
                failed = failed ?? failure
            }
            asked(tab.mac.key.host, failed)
        }
    }
}
