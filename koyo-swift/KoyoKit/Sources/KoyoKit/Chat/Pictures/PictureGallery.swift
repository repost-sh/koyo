import KoyoPhone
import KoyoWire
import SwiftUI

/// Which picture of an album is open over a page, and where its tiles are: the page holds it, its
/// tiles open theirs in it, and the viewer takes each picture out of its tile and back into it.
@MainActor
@Observable
final class PictureGallery {
    private(set) var open: Attachment?
    /// The picture out of its tile, in the viewer, by the host's name for it: its tile is empty.
    @ObservationIgnored var away: String? {
        didSet {
            guard away != oldValue else { return }
            for picture in [oldValue, away].compactMap(\.self) {
                tile(of: picture)?.isOut = picture == away
            }
        }
    }
    /// Which of the page's tiles are near what's in sight.
    @ObservationIgnored let sight = TileSight()
    @ObservationIgnored private let album: any PictureAlbum
    @ObservationIgnored private var tiles: [String: Weak<TileView>] = [:]

    init(album: any PictureAlbum) { self.album = album }

    /// Opens `picture`, which the viewer brings in itself. It's drawn whole from now, so it's ready
    /// by the time it's there.
    func show(_ picture: Attachment) {
        let album = album
        Task { _ = await PictureDrawing.draw(picture, .whole, of: album) }
        set(picture)
    }

    /// Closes the picture open, which the viewer has taken away itself.
    func close() { set(nil) }

    private func set(_ picture: Attachment?) {
        withTransaction(\.disablesAnimations, true) {
            away = nil
            open = picture
        }
    }

    /// `tile` shows its picture in the page from now on.
    func add(_ tile: TileView) {
        guard let picture = tile.picture?.id else { return }
        tiles[picture] = Weak(tile)
        tile.isOut = picture == away
    }

    /// The tile of `picture`, unless it shows another by now.
    private func tile(of picture: String) -> TileView? {
        guard let tile = tiles[picture]?.value, tile.picture?.id == picture else { return nil }
        return tile
    }

    /// Where the tile of `picture` is, while it's in sight on a screen of `size`.
    func place(of picture: String, on size: CGSize) -> CGRect? {
        guard let tile = tile(of: picture), tile.window != nil else { return nil }
        let place = tile.convert(tile.bounds, to: nil)
        let sight = CGRect(origin: .zero, size: size).insetBy(dx: 0, dy: Metrics.Header.height)
        return sight.intersects(place) ? place : nil
    }
}

extension View {
    /// Opens the picture touched in here over it, whole, to be swiped among the others of `album`.
    func opensPictures(of album: any PictureAlbum) -> some View {
        modifier(OpensPictures(album: album))
    }
}

private struct OpensPictures: ViewModifier {
    let album: any PictureAlbum
    @State private var gallery: PictureGallery

    init(album: any PictureAlbum) {
        self.album = album
        _gallery = State(initialValue: PictureGallery(album: album))
    }

    func body(content: Content) -> some View {
        content
            .environment(gallery)
            .fullScreenCover(
                item: Binding(get: { gallery.open }, set: { if $0 == nil { gallery.close() } })
            ) { picture in
                PictureViewer(album: album, first: picture, gallery: gallery)
                    .presentationBackground(.clear)
            }
    }
}
