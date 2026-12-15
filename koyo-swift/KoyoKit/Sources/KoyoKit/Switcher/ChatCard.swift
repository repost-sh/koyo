import KoyoPhone
import SwiftUI

/// A chat's card: its page, as the page itself draws it (`ChatPage`), laid out at the page's size
/// under the page's `insets`, for the card to shrink, its newest rows at the bottom; one view
/// whether it's the tab's card or not, so a card looks the same ringed or not, and zooming into it
/// only scales it, nothing swapped or reflowed. While it's the tab, it's the tab's live page,
/// `tab`; else a page of its own, which follows the chat while it's drawn and `follows`, and keeps
/// what it shows while it doesn't. Its composer shows `composer` of itself.
struct ChatCard: View {
    let tab: ChatTab?
    let insets: EdgeInsets
    let composer: CGFloat
    let follows: Bool
    @State private var own: ChatTab

    init(
        session: ChatSession,
        tab: ChatTab?,
        insets: EdgeInsets,
        composer: CGFloat,
        follows: Bool
    ) {
        _own = State(initialValue: ChatTab(session: session))
        self.tab = tab
        self.insets = insets
        self.composer = composer
        self.follows = follows
    }

    var body: some View {
        ChatPage(tab: tab ?? own, insets: insets, composer: composer, follows: follows)
    }
}
