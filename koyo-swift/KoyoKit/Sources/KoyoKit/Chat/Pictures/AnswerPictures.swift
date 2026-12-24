import KoyoPhone
import KoyoWire
import SwiftUI

/// The pictures an answer shows or links to, under its words: one alone larger, several two to a row,
/// each opening whole.
struct AnswerPictures: View {
    let pictures: [Attachment]
    let session: ChatSession

    var body: some View {
        if pictures.count == 1, let only = pictures.first {
            PictureTile(
                picture: only,
                album: session,
                side: Metrics.Chat.answerPicture,
                size: .large
            )
        } else if !pictures.isEmpty {
            let side = Metrics.Chat.attachedPicture
            PictureGrid(side: side) {
                ForEach(pictures) { picture in
                    PictureTile(picture: picture, album: session, side: side)
                }
            }
        }
    }
}

extension View {
    /// Leaves out of an answer's words what only stands for `pictures`, which show under them, and
    /// has a touch on a link to one in what's left open it; any other link goes where the system
    /// takes it.
    func shows(_ pictures: [Attachment]) -> some View {
        modifier(ShowsPictures(pictures: pictures))
    }
}

private struct ShowsPictures: ViewModifier {
    let pictures: [Attachment]
    @Environment(PictureGallery.self) private var gallery: PictureGallery?
    @State private var links = PictureLinks()

    func body(content: Content) -> some View {
        links.take(pictures, gallery: gallery)
        return
            content
            .environment(\.shownPictures, links.shown)
            .environment(\.openURL, links.open)
    }
}

/// What an answer's words are given of its pictures: the same values while the pictures are, so words
/// that stream in aren't drawn again for them.
@MainActor
private final class PictureLinks {
    private weak var gallery: PictureGallery?
    private(set) var shown = ShownPictures()
    private(set) lazy var open = OpenURLAction { [weak self] url in
        guard let self, let gallery, let picture = shown.picture(at: url) else {
            return .systemAction
        }
        gallery.show(picture)
        return .handled
    }

    func take(_ pictures: [Attachment], gallery: PictureGallery?) {
        self.gallery = gallery
        let now = ShownPictures(pictures)
        if shown != now { shown = now }
    }
}
