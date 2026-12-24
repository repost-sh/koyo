import Foundation
import KoyoPhone
import KoyoWire

/// Pictures the viewer goes through together: every one of a chat, or those attached to its message
/// not sent yet.
@MainActor
protocol PictureAlbum {
    /// The chat they're of.
    var key: ChatKey { get }
    var pictures: [Attachment] { get }
    /// Those the phone holds: once they change, the rest are listed again.
    var heldPictures: [Attachment] { get }
    func listPictures() async
    /// Where `picture` is on the phone as `copy`; nil while it can't be read.
    func read(_ picture: Attachment, as copy: PictureCopy) async -> URL?
    /// Reads `pictures` ahead of being asked for as `copy`, in their order.
    func readAhead(_ pictures: [Attachment], as copy: PictureCopy)
    /// Puts a picture in the message being written, for the person to say something of it; nil for
    /// an album whose pictures are there.
    var include: ((Attachment) -> Void)? { get }
    /// Takes a picture out of it; nil for an album that keeps all it has.
    var remove: ((Attachment) -> Void)? { get }
}

extension ChatSession: PictureAlbum {
    var remove: ((Attachment) -> Void)? { nil }

    var include: ((Attachment) -> Void)? {
        { picture in
            Task { await self.attach(picture) }
        }
    }

    /// Attaches `picture`, one of its own, to the message being written, unless it is already.
    private func attach(_ picture: Attachment) async {
        guard let read = await read(picture, as: .screen),
            let kept = await Outbox.keep(picture, read: read)
        else { return }
        if draft.photos.contains(where: { $0.onHost == picture.file }) {
            Outbox.forget([kept])
        } else {
            draft.photos.append(kept)
        }
    }
}

/// The pictures attached to the message a chat's composer holds, which are files of the phone's
/// own.
struct DraftPictures: PictureAlbum {
    let session: ChatSession

    var key: ChatKey { session.key }

    var pictures: [Attachment] {
        session.draft.photos.filter(\.isPicture).map(Attachment.init)
    }

    var heldPictures: [Attachment] { pictures }

    func listPictures() async {}

    func read(_ picture: Attachment, as copy: PictureCopy) async -> URL? {
        URL(filePath: picture.file)
    }

    func readAhead(_ pictures: [Attachment], as copy: PictureCopy) {}

    var include: ((Attachment) -> Void)? { nil }

    var remove: ((Attachment) -> Void)? {
        { session.detach($0.file) }
    }
}

extension ChatSession {
    /// Takes the file at `path` off the message being written.
    func detach(_ path: String) {
        let gone = draft.photos.filter { $0.path == path }
        draft.photos.removeAll { $0.path == path }
        Outbox.forget(gone)
    }
}
