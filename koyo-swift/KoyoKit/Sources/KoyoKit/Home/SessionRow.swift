import SwiftUI

/// A session in its worktree's card on the home: its badge, its title, the folder it works in
/// after it, quieter, its mark, and a chevron; it opens the session's screen.
struct SessionRow: View {
    let session: Session
    @Environment(Navigator.self) private var navigator

    var body: some View {
        Button {
            navigator.open(session.route)
        } label: {
            HStack(spacing: Metrics.Home.badgeGap) {
                SessionBadge(kind: session.badge, size: Metrics.Home.badge)
                FittedTitle(title: session.title, place: session.place)
                    .font(Metrics.Home.title)
                Spacer(minLength: 8)
                SessionMark(mark: session.mark)
                Image(systemName: "chevron.right")
                    .font(Metrics.Home.chevron)
                    .foregroundStyle(Palette.chevron)
            }
            .padding(.leading, Metrics.Home.inset)
            .padding(.trailing, 20)
            .frame(height: Metrics.Home.row)
            .contentShape(.rect)
        }
        .buttonStyle(.plain)
        .accessibilityElement(children: .combine)
        .accessibilityIdentifier(session.accessibilityID)
    }
}

/// The mark beside a session's title: a spinner while it works, a dot when a chat has something
/// new or a terminal waits for the person, a warning when a chat's turn failed; nothing when
/// there's nothing to say. It says aloud what it shows.
struct SessionMark: View {
    let mark: Session.Mark

    var body: some View {
        Group {
            switch mark {
            case .settled:
                EmptyView()
            case .working:
                ProgressView().controlSize(.mini)
            case .asking:
                Circle().fill(.orange).frame(width: 9, height: 9)
            case .unread:
                Circle().fill(Palette.unread).frame(width: 9, height: 9)
            case .failed:
                Image(systemName: "exclamationmark.circle.fill").foregroundStyle(Palette.failed)
            }
        }
        .accessibilityElement()
        .accessibilityLabel(Words.mark(mark) ?? "")
        .accessibilityHidden(Words.mark(mark) == nil)
    }
}

extension Session {
    /// How the UI tests find it: `chat-<id>` or `terminal-<handle>`.
    var accessibilityID: String {
        switch self {
        case .chat(_, let thread): "chat-\(thread.id)"
        case .terminal(_, let terminal): "terminal-\(terminal.record.handle)"
        }
    }
}
