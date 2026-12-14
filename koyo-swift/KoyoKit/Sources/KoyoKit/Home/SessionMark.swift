import SwiftUI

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
