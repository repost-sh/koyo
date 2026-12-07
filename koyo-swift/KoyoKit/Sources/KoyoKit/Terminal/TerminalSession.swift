import Foundation

/// A terminal attached on a host, for as long as its screen shows it: attached in control with
/// the grid its view first lays out, resized as the view changes, typed into in the order the
/// person typed, and let go when the screen goes. Its frames go straight to its view, which
/// draws the newest, never through SwiftUI. While its connection is down it takes no keys, as
/// the Mac's terminal takes none while it can't reach its host, and its screen says so; closed
/// on its host, by any device, its screen leaves.
@MainActor
public final class TerminalSession {
    public let key: TerminalKey
    /// The newest screen.
    public private(set) var frame: TerminalFrame?
    /// Draws each new screen.
    var shown: (TerminalFrame) -> Void = { _ in }
    /// What went wrong the last time something was done to it.
    var failed: (PhoneFailure?) -> Void = { _ in }
    /// Whether its connection is up, so it takes keys.
    private(set) var linked = true
    /// Told each time its connection goes down or comes back.
    var linkChanged: (Bool) -> Void = { _ in }
    /// Told once it's closed on its host.
    var ended: () -> Void = {}

    private let phone: Phone
    private var grid: Grid?
    /// The act asked last, which the next waits for: acts reach the core in order.
    private var last: Task<Void, Never>?

    public init(phone: Phone, host: DeviceKey, terminal: String) {
        self.phone = phone
        key = TerminalKey(host: host, terminal: terminal)
    }

    func show(_ frame: TerminalFrame) {
        self.frame = frame
        shown(frame)
    }

    /// Its connection went down, or came back: what failed while it was down failed for that,
    /// which its screen says already.
    func link(_ up: Bool) {
        guard up != linked else { return }
        linked = up
        linkChanged(up)
        if up { failed(nil) }
    }

    /// It was closed on its host: nothing more is asked of it here.
    func end() {
        grid = nil
        ended()
    }

    /// Does `act`, something typed, a key or a paste, while it takes keys; nothing while its
    /// connection is down.
    func input(_ act: TerminalAct) {
        guard linked else { return }
        self.act(act)
    }

    /// The view laid out `grid`: the first attaches the terminal in it, and its screens come
    /// here from then on, since SwiftUI may make a screen's session more than once and keep
    /// only the first, which is the one its view lays out; later ones resize it.
    func layOut(_ grid: Grid) {
        guard grid != self.grid else { return }
        let first = self.grid == nil
        self.grid = grid
        if first { phone.register(self) }
        act(first ? .attach(grid) : .resize(grid))
    }

    /// Does `act` to the terminal once every act before it is done.
    func act(_ act: TerminalAct) {
        let previous = last
        let request = PhoneRequest.terminal(host: key.host, terminal: key.terminal, act: act)
        last = Task {
            await previous?.value
            switch await phone.ask(request) {
            case .success:
                failed(nil)
            case .failure(let failure):
                if case .notAttached = failure.error {
                    link(false)
                } else if linked {
                    failed(failure)
                }
            case nil:
                break
            }
        }
    }

    /// Ends the terminal's process and forgets it on every device, once every act before it is
    /// done; true once the host has. The screen asked first where the Mac asks.
    func close() async -> Bool {
        let previous = last
        grid = nil
        await previous?.value
        switch await phone.ask(.terminal(host: key.host, terminal: key.terminal, act: .close(force: true))) {
        case .success:
            return true
        case .failure(let failure):
            failed(failure)
            return false
        case nil:
            return false
        }
    }

    /// Lets the terminal go; it runs on the host.
    func detach() {
        guard grid != nil else { return }
        grid = nil
        act(.detach)
    }
}
