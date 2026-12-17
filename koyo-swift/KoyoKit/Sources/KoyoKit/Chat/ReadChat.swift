import KoyoPhone
import SwiftUI

extension View {
    /// What `session` has new is seen, on every device, while its page is `onShow` with the app in
    /// front, as the Mac has it with its window in front.
    func readsChat(_ session: ChatSession, while onShow: Bool) -> some View {
        modifier(ReadChat(session: session, onShow: onShow))
    }
}

/// Reads the hosts' lists apart from the page it's on, so a change of theirs draws no page again.
private struct ReadChat: ViewModifier {
    let session: ChatSession
    let onShow: Bool
    @Environment(\.scenePhase) private var scenePhase

    func body(content: Content) -> some View {
        content.onChange(
            of: onShow && scenePhase == .active && session.isUnread,
            initial: true
        ) { _, seesNews in
            if seesNews { Task { await session.read() } }
        }
    }
}
