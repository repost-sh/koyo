import KoyoPhone
import KoyoWire
import SwiftUI

/// A session in its worktree's card on the home: its badge, its title, the folder it works in
/// after it, quieter, and at its end what goes on in it, or a chevron while there's nothing to
/// say; it opens the session's screen. Held, it offers Close Chat or Close Terminal, asked first
/// as a session's screen asks, and for a terminal a Mac shows alone in its tab, in a pane of its
/// own, Move to Terminal Group, as a session's menu moves it, its page in the group the one shown
/// of the group next.
struct SessionRow: View {
    let session: Session
    var stacked = false
    /// The move its menu offers of it, a terminal a Mac shows alone in its tab, in a pane of its
    /// own, back in its worktree's terminal group; nil for any other session.
    var moving: Directory.Moving?
    /// Told what asking a host something from its menu came to: its failure, or nil.
    let asked: (DeviceKey, PhoneFailure?) -> Void
    @State private var closing: Session?
    @Environment(Navigator.self) private var navigator
    @Environment(Phone.self) private var phone

    var body: some View {
        Button {
            navigator.open(session.route)
        } label: {
            RowLabel(
                session: session,
                title: session.title,
                stacked: stacked,
                activity: session.activity
            )
        }
        .buttonStyle(.plain)
        .contextMenu {
            if let moving {
                Button(moving.move.words, systemImage: moving.move.symbol) {
                    Task {
                        let failed = await navigator.panes.move(
                            moving.move,
                            of: moving.key,
                            on: moving.mac
                        )
                        asked(moving.mac, failed)
                    }
                }
            }
            Button(session.closingItsRow, systemImage: "xmark") {
                if session.askBeforeClosing != nil {
                    closing = session
                } else {
                    close(session)
                }
            }
        }
        .onAppear {
            session.preload(on: phone)
        }
        .accessibilityElement(children: .combine)
        .accessibilityIdentifier(session.accessibilityID)
        .closeConfirmation(about: $closing, asked: \.askBeforeClosing) { session in
            close(session)
        }
    }

    /// Closes `session` on every device, as its screen does.
    private func close(_ session: Session) {
        Task { asked(session.host, await phone.perform(session.closeRequest)) }
    }
}
