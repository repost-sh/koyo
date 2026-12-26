import KoyoPhone
import SwiftUI

extension View {
    /// What `session` has new is seen, on every device, while its page is `onShow` with the app in
    /// front, as the Mac has it with its window in front; and as the person comes back to it, its
    /// timeline marks what was said meanwhile.
    func readsChat(_ session: ChatSession, while onShow: Bool) -> some View {
        modifier(ReadChat(session: session, onShow: onShow))
    }
}

/// Reads the hosts' lists apart from the page it's on, so a change of theirs draws no page again.
private struct ReadChat: ViewModifier {
    let session: ChatSession
    let onShow: Bool
    @Environment(\.scenePhase) private var scenePhase

    /// How the person and the chat stand: whether they see it, and whether it has news then.
    private struct Sight: Equatable {
        let sees: Bool
        let news: Bool
    }

    func body(content: Content) -> some View {
        let sees = onShow && scenePhase != .background
        content
            .onChange(
                of: Sight(sees: sees, news: sees && session.isUnread),
                initial: true
            ) { before, now in
                if now.sees, !before.sees || before == now || now.news {
                    Task { await session.read() }
                } else if before.sees, !now.sees {
                    Task { await session.lookAway() }
                }
            }
            .onDisappear {
                Task { await session.lookAway() }
            }
    }
}
