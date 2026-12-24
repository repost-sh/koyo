import KoyoPhone
import KoyoWire
import SwiftUI

/// A picture a step of work gave back once the step is opened: all of it, as high as the Mac shows it
/// (`chat/pictures.rs`), which a touch opens in the viewer and holding down offers what's done with.
struct OpenedPicture: View {
    @Environment(\.palette) private var palette
    @Environment(Phone.self) private var phone
    @Environment(PictureGallery.self) private var gallery: PictureGallery?
    let picture: Attachment
    let session: ChatSession
    /// How wide it is for its height, once it's drawn.
    @State private var shape: CGFloat?

    var body: some View {
        let host = phone.device(session.key.host)?.state
        TileFace(
            picture: picture,
            album: session,
            size: .large,
            host: host,
            look: TileView.Look(palette, corners: Metrics.Chat.pictureCorners),
            gallery: nil,
            touched: { gallery?.show(picture) },
            includes: session.include.map { include in { include(picture) } }
        )
        .aspectRatio(shape ?? 1, contentMode: .fit)
        .frame(maxHeight: Metrics.Chat.openedPicture)
        .task(id: host) {
            guard shape == nil,
                let drawn = await PictureDrawing.draw(picture, .large, of: session)?.size,
                drawn.height > 0
            else { return }
            shape = drawn.width / drawn.height
        }
    }
}
