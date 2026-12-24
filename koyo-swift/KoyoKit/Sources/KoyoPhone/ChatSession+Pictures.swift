import Foundation
import KoyoWire

/// A chat's pictures: every one of them, as its viewer and its library go through them, and each
/// read from the host.
extension ChatSession {
    /// Has the host list the chat's pictures. Not knowing leaves those it holds, which the screen
    /// asking shows meanwhile.
    package func listPictures() async {
        let asked = PhoneRequest.threadPictures(host: key.host, thread: key.thread)
        if case .pictures(let listed) = await phone.answer(asked) { list(listed) }
    }

    /// Where `picture`, one of its own, is on the phone as `copy`, read from its host the
    /// first time; nil while it can't be.
    package func read(
        _ picture: Attachment,
        as copy: PictureCopy
    ) async -> URL? {
        await phone.pictures.url(of: picture, on: key.host, as: copy)
    }

    /// Reads `pictures`, of its own, ahead of being asked for as `copy`, in their order.
    package func readAhead(_ pictures: [Attachment], as copy: PictureCopy) {
        phone.pictures.readAhead(pictures, on: key.host, as: copy)
    }
}
