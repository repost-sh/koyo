import KoyoPhone
import SwiftUI

/// A chat's card in the overview: its page, as `ChatPage` draws it, laid out at the page's size
/// under the page's `insets`, for the card to shrink, its newest rows at the bottom and its
/// composer hidden (`composer: 0`). Follows the chat while drawn and `follows`, and keeps what it
/// shows while it doesn't.
struct ChatCard: View {
    let insets: EdgeInsets
    let follows: Bool
    @State private var own: ChatTab

    init(session: ChatSession, insets: EdgeInsets, follows: Bool) {
        _own = State(initialValue: ChatTab(session: session))
        self.insets = insets
        self.follows = follows
    }

    var body: some View {
        ChatPage(tab: own, insets: insets, composer: 0, follows: follows)
    }
}
