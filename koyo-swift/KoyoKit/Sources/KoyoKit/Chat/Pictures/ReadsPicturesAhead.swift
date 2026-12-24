import KoyoPhone
import KoyoWire
import SwiftUI

extension View {
    /// Has the pictures of `session`, open here, read before they're scrolled or swiped to: all of
    /// them small, the newest first, then the newest at the screen's size while the chat is `shown`.
    /// Again as more come, and once the host is back.
    func readsPicturesAhead(of session: ChatSession, while shown: Bool) -> some View {
        modifier(ReadsPicturesAhead(session: session, shown: shown))
    }
}

private struct ReadsPicturesAhead: ViewModifier {
    @Environment(Phone.self) private var phone
    let session: ChatSession
    let shown: Bool

    /// How many of the newest are read at the screen's size.
    private static let large = 40

    private struct Asked: Equatable {
        let pictures: [Attachment]
        let host: DeviceState?
        let shown: Bool
    }

    func body(content: Content) -> some View {
        let asked = Asked(
            pictures: session.heldPictures,
            host: phone.device(session.key.host)?.state,
            shown: shown
        )
        content.task(id: asked) {
            let newest = Array(asked.pictures.reversed())
            session.readAhead(newest, as: .thumbnail)
            guard asked.shown else { return }
            session.readAhead(Array(newest.prefix(Self.large)), as: .screen)
        }
    }
}
