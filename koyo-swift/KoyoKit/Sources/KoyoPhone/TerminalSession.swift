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
    /// How engaged the user is with this terminal:
    /// - `inactive`: not the active pane of its tab (detached back to observe mode).
    /// - `background`: active pane, but zoomed out to the overview or app backgrounded (live stream
    ///   kept warm, resizes paused, pending lead cleared).
    /// - `focused`: active pane up close in the foreground (attaches, resizes, and claims lead).
    package enum Engagement: Equatable {
        case inactive
        case background
        case focused
    }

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

    /// Trailing debounce for rapid resize bursts (such as keyboard animations) after attaching.
    package static let resizeDebounce = Duration.milliseconds(60)

    @ObservationIgnored private let phone: Phone
    @ObservationIgnored package private(set) var engagement: Engagement = .focused
    @ObservationIgnored package private(set) var grid: Grid?
    @ObservationIgnored package private(set) var measured: Grid?
    @ObservationIgnored package private(set) var pendingGrid: Grid?
    @ObservationIgnored package private(set) var pendingLead = false
    @ObservationIgnored private var resizeTask: Task<Void, Never>?
    /// What the act asked last came to, taken in, which the next's waits for: what each came to
    /// is taken in the order they were asked.
    @ObservationIgnored private var last: Task<Void, Never>?

    /// Live terminal name from `phone.terminalLists`, read lazily (e.g. for accessibility) so views
    /// do not observe host-wide terminal list updates.
    package var liveName: String? {
        phone.terminalLists[key.host]?.first { $0.record.handle == key.terminal }?.record.name
    }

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
        if background != frame.background { background = frame.background }
    }

    /// Its connection went down, or came back: what failed while it was down failed for that,
    /// which its screen says already.
    func link(_ up: Bool) {
        guard up != linked else { return }
        linked = up
        if up {
            failure = nil
            if pendingLead, engagement == .focused, grid != nil {
                pendingLead = false
                act(.lead)
            }
        }
    }

    /// It was closed on its host, by this phone or another device: nothing more is asked of it
    /// here.
    func end() {
        guard !ended else { return }
        ended = true
        cancelPendingResize()
        pendingLead = false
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

    /// Updates how engaged the user is with this terminal: leaving `active` (`.inactive`) detaches
    /// back to observe mode; losing focus while staying mounted (`.background`) pauses resizes and
    /// clears any offline lead request; gaining focus (`.focused`) attaches or immediately resizes
    /// to the latest measured grid and claims the terminal's size and theme lead.
    package func setEngagement(_ next: Engagement) {
        guard next != engagement else { return }
        engagement = next
        switch next {
        case .inactive:
            detach()
        case .background:
            pendingLead = false
            cancelPendingResize()
        case .focused:
            guard let measured else { return }
            if grid == nil {
                attach(measured)
                return
            }
            cancelPendingResize()
            if measured != grid {
                grid = measured
                act(.resize(measured))
            }
            requestLead()
        }
    }

    /// Claims the terminal's size and theme lead while this session is focused and attached in
    /// control; while offline, queues the claim until the stream reconnects.
    package func lead() {
        guard engagement == .focused, grid != nil else { return }
        requestLead()
    }

    /// The view laid out `grid`: remembered regardless of engagement, attached immediately on the
    /// first focused layout, and coalesced across rapid layout bursts (such as keyboard animations)
    /// while focused so the daemon receives one final `SIGWINCH`.
    @discardableResult
    package func layOut(_ grid: Grid) -> Task<Void, Never>? {
        measured = grid
        guard engagement == .focused else { return nil }
        if self.grid == nil {
            attach(grid)
            return nil
        }
        if grid == self.grid {
            cancelPendingResize()
            return nil
        }
        guard grid != pendingGrid else { return resizeTask }
        resizeTask?.cancel()
        pendingGrid = grid
        let wait = phone.wait(for: Self.resizeDebounce)
        let task = Task { [weak self] in
            try? await wait()
            guard !Task.isCancelled, let self, self.grid != nil, self.engagement == .focused else {
                return
            }
            self.pendingGrid = nil
            self.resizeTask = nil
            guard grid != self.grid else { return }
            self.grid = grid
            self.act(.resize(grid))
        }
        resizeTask = task
        return task
    }

    private func attach(_ grid: Grid) {
        cancelPendingResize()
        pendingLead = false
        self.grid = grid
        phone.register(self)
        act(.attach(grid))
    }

    private func requestLead() {
        if linked {
            pendingLead = false
            act(.lead)
        } else {
            pendingLead = true
        }
    }

    private func cancelPendingResize() {
        resizeTask?.cancel()
        resizeTask = nil
        pendingGrid = nil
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
        cancelPendingResize()
        pendingLead = false
        grid = nil
        switch await phone.act(.close, on: key).value {
        case .success: end()
        case .failure(let failed): failure = failed
        case nil: break
        }
    }

    /// Lets the terminal go; it runs on the host.
    package func detach() {
        cancelPendingResize()
        pendingLead = false
        guard grid != nil else { return }
        grid = nil
        act(.detach)
    }
}
