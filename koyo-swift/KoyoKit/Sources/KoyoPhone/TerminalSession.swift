import Foundation
import KoyoWire
import Observation

/// A terminal attached on a host, for as long as its screen shows it: attached in control with
/// the grid its view first lays out, resized as the view changes, typed into in the order the
/// person typed, and let go when the screen goes. Its frames go straight to its view, which
/// draws the newest, never through SwiftUI; what its screens say of it besides, they read from
/// its state. While its connection is down it takes no keys, as the Mac's terminal takes none
/// while it can't reach its host, and its screen says so; closed on its host, by any device, its
/// screen leaves.
@MainActor
@Observable
package final class TerminalSession {
    package let key: TerminalKey
    /// The newest screen.
    @ObservationIgnored package private(set) var frame: TerminalFrame?
    /// Draws each new screen.
    @ObservationIgnored package var shown: (TerminalFrame) -> Void = { _ in }
    /// The screen's own background, which its screen is drawn in around the grid; nil until it
    /// has a screen.
    package private(set) var background: RGB?
    /// What went wrong the last time something was done to it, or from its screen.
    package var failure: PhoneFailure?
    /// Whether its connection is up, so it takes keys.
    package private(set) var linked = true
    /// Whether it was closed on its host.
    package private(set) var ended = false

    @ObservationIgnored private let phone: Phone
    @ObservationIgnored private var grid: Grid?
    /// What the act asked last came to, taken in, which the next's waits for: what each came to
    /// is taken in the order they were asked.
    @ObservationIgnored private var last: Task<Void, Never>?

    /// The terminal `terminal` on `host`, showing `frame`, the last screen it showed on this
    /// phone, until its own come: what its view draws first is what its card drew.
    package init(
        phone: Phone,
        host: DeviceKey,
        terminal: String,
        showing frame: TerminalFrame? = nil
    ) {
        self.phone = phone
        key = TerminalKey(host: host, terminal: terminal)
        self.frame = frame
        background = frame?.background
    }

    func show(_ frame: TerminalFrame) {
        self.frame = frame
        shown(frame)
        background = frame.background
    }

    /// Its connection went down, or came back: what failed while it was down failed for that,
    /// which its screen says already.
    func link(_ up: Bool) {
        guard up != linked else { return }
        linked = up
        if up { failure = nil }
    }

    /// It was closed on its host, by this phone or another device: nothing more is asked of it
    /// here.
    func end() {
        guard !ended else { return }
        ended = true
        grid = nil
    }

    /// Does `act`, something typed, a key or a paste, while it takes keys; nothing while its
    /// connection is down.
    package func input(_ act: TerminalAct) {
        guard linked else { return }
        self.act(act)
    }

    /// Selects text on the terminal's local screen from `anchor` to `head`, snapped to `unit`.
    package func select(
        anchor: (col: Int, row: Int),
        head: (col: Int, row: Int),
        unit: SelectUnit
    ) {
        phone.act(
            .select(
                anchorCol: anchor.col,
                anchorRow: anchor.row,
                headCol: head.col,
                headRow: head.row,
                unit: unit
            ),
            on: key
        )
    }

    /// Clears any active text selection on the terminal's local screen.
    package func clearSelection() {
        phone.act(.clearSelection, on: key)
    }

    /// Returns the currently selected text from the terminal engine, if any.
    package func copy() async -> String? {
        guard case .success(.text(let copied))? = await phone.act(.copy, on: key).value else {
            return nil
        }
        return copied
    }

    /// Registers this session to receive live frames while watched before it attaches in control.
    package func registerForFrames() {
        phone.register(self)
    }

    /// The view laid out `grid`: the first attaches the terminal in it, and its screens come
    /// here from then on, since SwiftUI may make a screen's session more than once and keep
    /// only the first, which is the one its view lays out; later ones resize it.
    package func layOut(_ grid: Grid) {
        guard grid != self.grid else { return }
        let first = self.grid == nil
        self.grid = grid
        if first { phone.register(self) }
        act(first ? .attach(grid) : .resize(grid))
    }

    /// Does `act` to the terminal once every act before it, its own and its cards', is done.
    func act(_ act: TerminalAct) {
        let asked = phone.act(act, on: key)
        let previous = last
        last = Task {
            await previous?.value
            switch await asked.value {
            case .success:
                failure = nil
            case .failure(let failed):
                if case .notAttached = failed.error {
                    link(false)
                } else if linked {
                    failure = failed
                }
            case nil:
                break
            }
        }
    }

    /// Ends the terminal's process and forgets it on every device, once every act before it is
    /// done; once the host has, it ended, and else it failed. The screen asked first where the
    /// Mac asks.
    package func close() async {
        grid = nil
        switch await phone.act(.close, on: key).value {
        case .success: end()
        case .failure(let failed): failure = failed
        case nil: break
        }
    }

    /// Lets the terminal go; it runs on the host.
    package func detach() {
        guard grid != nil else { return }
        grid = nil
        act(.detach)
    }
}
