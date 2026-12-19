import KoyoPhone
import KoyoWire
import SwiftUI

/// A session in its worktree's card on the home: its badge, its title, the folder it works in
/// after it, quieter, and at its end what goes on in it, or a chevron while there's nothing to
/// say; it opens the session's screen.
struct SessionRow: View {
    @Environment(\.palette) private var palette
    let session: Session
    var stacked = false
    @Environment(Navigator.self) private var navigator
    @Environment(Phone.self) private var phone

    var body: some View {
        Button {
            navigator.open(session.route)
        } label: {
            HStack(spacing: Metrics.Home.badgeGap) {
                SessionBadge(
                    kind: session.badge,
                    size: Metrics.Home.badge,
                    stack: stacked ? .above : nil
                )
                FittedTitle(title: session.title, place: session.place)
                    .font(Metrics.Home.title)
                Spacer(minLength: 8)
                if session.activity == Activity() {
                    Image(systemName: "chevron.right")
                        .font(Metrics.Home.chevron)
                        .foregroundStyle(palette.chevron)
                } else {
                    ActivitySign(activity: session.activity)
                }
            }
            .padding(.leading, Metrics.Home.inset)
            .padding(.trailing, 20)
            .frame(height: Metrics.Home.row)
            .contentShape(.rect)
        }
        .buttonStyle(.plain)
        .onAppear {
            if case .chat(_, let thread) = session, let key = session.chatKey {
                phone.prioritizePreload(key, updatedAt: thread.updatedAt)
            }
        }
        .accessibilityElement(children: .combine)
        .accessibilityIdentifier(session.accessibilityID)
    }
}
