import KoyoPhone
import KoyoWire
import SwiftUI

/// A picture of an album, small, filling a square, which a touch opens; one held down offers
/// what's done with it (`PictureMenu`).
struct PictureTile: View {
    @Environment(\.palette) private var palette
    @Environment(Phone.self) private var phone
    @Environment(PictureGallery.self) private var gallery: PictureGallery?
    let picture: Attachment
    let album: any PictureAlbum
    let side: CGFloat
    var corners = Metrics.Chat.pictureCorners
    var size = PictureDrawing.Size.tile
    /// Whether a touch on it is its own, and opens it.
    var opens = true

    var body: some View {
        TileFace(
            picture: picture,
            album: album,
            size: size,
            host: phone.device(album.key.host)?.state,
            look: TileView.Look(palette, corners: corners),
            gallery: gallery,
            touched: opens ? { gallery?.show(picture) } : nil,
            includes: album.include.map { include in { include(picture) } }
        )
        .frame(width: side, height: side)
    }
}

/// Tiles `side` wide in rows, as many to a row as fit.
struct PictureGrid<Tiles: View>: View {
    let side: CGFloat
    @ViewBuilder let tiles: Tiles

    var body: some View {
        LazyVGrid(
            columns: [GridItem(.adaptive(minimum: side, maximum: side), spacing: 6)],
            alignment: .leading,
            spacing: 6
        ) {
            tiles
        }
    }
}

/// The pictures work gave back, small, in rows under its line as the Mac shows them
/// (`chat/pictures.rs`): past the most that show, the last tile says how many more there are, and
/// opens on the first of them.
struct WorkPictures: View {
    @Environment(\.palette) private var palette
    @Environment(PictureGallery.self) private var gallery: PictureGallery?
    let pictures: [Attachment]
    let session: ChatSession
    private static let most = 8

    var body: some View {
        if !pictures.isEmpty {
            let side = Metrics.Chat.workPicture
            let shown = pictures.count > Self.most ? Self.most - 1 : pictures.count
            PictureGrid(side: side) {
                ForEach(pictures.prefix(shown)) { picture in
                    PictureTile(picture: picture, album: session, side: side, size: .small)
                }
                if let next = pictures.dropFirst(shown).first {
                    Button("+\(pictures.count - shown)") { gallery?.show(next) }
                        .buttonStyle(.plain)
                        .font(.subheadline)
                        .foregroundStyle(palette.muted)
                        .frame(width: side, height: side)
                        .background(
                            palette.text.opacity(0.08),
                            in: .rect(cornerRadius: Metrics.Chat.pictureCorners)
                        )
                }
            }
        }
    }
}
