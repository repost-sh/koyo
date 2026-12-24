import KoyoPhone
import KoyoWire
import SwiftUI

/// An album's pictures whole, one at a time over the chat, as Photos shows them: a swipe goes to
/// the one before or after, in the album's order, as does the strip under it, and a pinch or two
/// touches zoom; it's called and dated at the top, and shared, or taken out of an album that lets
/// go of it, from the foot; a touch on it leaves it alone, and another brings all that back. A
/// picture comes out of its tile, and a pull down or the back button takes it back: the picture
/// alone goes with the finger, what's behind it fading to the chat and the buttons gone, and it
/// stays if it's let go early. The pictures beside the one that shows are got ready before they're
/// reached.
struct PictureViewer: View {
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @Environment(Phone.self) private var phone
    let album: any PictureAlbum
    let first: Attachment
    let gallery: PictureGallery
    @State private var motion = PictureMotion()
    /// The picture that shows, by the host's name for it.
    @State private var showing: String?
    /// Whether it's zoomed, when a pull down moves it rather than close it.
    @State private var zoomed = false
    @State private var closing = false
    /// Whether the picture stands alone, all that's over it gone, as a touch on it has it until
    /// another.
    @State private var bare = false
    /// Whether the strip is dragged, going through the pictures.
    @State private var passing = false
    /// The screen's size, and whether the picture touched stands in its tile, to come out of it.
    @State private var size = CGSize.zero
    @State private var placed = false

    private static let moves = Animation.snappy(duration: 0.32)
    /// How many pictures are drawn whole, the one that shows and those nearest it, and how many at
    /// each side of it are read from the host.
    private static let drawn = 3
    private static let beside = 12

    private var current: String { showing ?? first.id }

    var body: some View {
        ZStack(alignment: .top) {
            GeometryReader { screen in
                ZStack {
                    PictureBackdrop(motion: motion)
                    PicturePager(
                        pictures: album.pictures,
                        album: album,
                        current: current,
                        host: phone.device(album.key.host)?.state,
                        passing: passing,
                        went: { showing = $0 },
                        zoomed: { zoomed = $0 },
                        touched: { withAnimation(.easeOut(duration: 0.2)) { bare.toggle() } }
                    )
                    .modifier(Posed(motion: motion))
                    .modifier(ShownWhile(motion: motion, part: \.visible))
                }
                .gesture(PullDownGesture(allows: !zoomed && !closing, pulled: pull))
                .onAppear {
                    size = screen.size
                    comeIn()
                }
                .onChange(of: screen.size) { _, now in size = now }
            }
            .ignoresSafeArea()
            if !bare {
                PictureBars(
                    album: album,
                    current: current,
                    close: { close() },
                    go: { showing = $0 },
                    passing: $passing,
                    remove: album.remove.map { remove in { take(out: remove) } }
                )
                .modifier(ShownWhile(motion: motion, part: \.buttons))
                .transition(.opacity)
            }
        }
        .environment(\.colorScheme, .dark)
        .accessibilityAction(.escape) { close() }
        .statusBarHidden(bare)
        .persistentSystemOverlays(bare ? .hidden : .automatic)
        .onChange(of: placed) { _, _ in stand() }
        .onChange(of: current) { _, now in
            if !closing, gallery.away != nil { gallery.away = now }
        }
        .task(id: album.heldPictures) { await album.listPictures() }
        .task(id: current) { await getReady() }
        .onDisappear { PictureDrawing.forgetWhole() }
    }

    /// Where the picture that shows stands in its tile; nil with no tile in sight to go to, or for a
    /// person who'd have less move.
    private func tile() -> PicturePose? {
        guard !reduceMotion, !zoomed, let place = gallery.place(of: current, on: size),
            let fits = PictureDrawing.best(current)?.size.fitting(size)
        else { return nil }
        motion.fits = fits
        return PicturePose(in: place, size: size, fits: fits)
    }

    /// The picture touched stands in its tile, which it then comes out of, or fades in where there's
    /// none.
    private func comeIn() {
        if let tile = tile() {
            motion.pose = tile
            motion.visible = true
        }
        gallery.away = first.id
        placed = true
    }

    private func pull(_ state: UIGestureRecognizer.State, by: CGSize, speed: CGFloat) {
        switch state {
        case .began, .changed:
            motion.pose = PicturePose(pulled: by, height: size.height)
            motion.dark = 1 - PicturePose.share(of: by, height: size.height)
            if motion.buttons {
                withAnimation(.easeOut(duration: 0.15)) { motion.buttons = false }
            }
        case .ended where by.height > Metrics.Chat.pictureLetGo || speed > 800:
            close()
        default:
            stand()
        }
    }

    /// The picture comes to stand whole over the dark, with the buttons.
    private func stand() {
        withAnimation(Self.moves) {
            motion.pose = .whole
            motion.visible = true
            motion.dark = 1
            motion.buttons = true
        }
    }

    /// The picture goes back into its tile, or fades where there's none in sight, and what's behind
    /// it and the buttons fade; then the chat is as it was. One that's `gone` from the album fades,
    /// and is taken out of it then.
    private func close(gone: (() -> Void)? = nil) {
        guard !closing else { return }
        closing = true
        let tile = gone == nil ? tile() : nil
        withAnimation(Self.moves, completionCriteria: .logicallyComplete) {
            if let tile { motion.pose = tile } else { motion.visible = false }
            motion.dark = 0
            motion.buttons = false
        } completion: {
            gallery.close()
            gone?()
        }
    }

    /// Takes the picture that shows out of the album, as `remove` does: the one after it shows, or
    /// the one before the last; with no other, the viewer closes.
    private func take(out remove: @escaping (Attachment) -> Void) {
        let pictures = album.pictures
        guard let at = pictures.firstIndex(where: { $0.id == current }) else { return }
        guard pictures.count > 1 else {
            close { remove(pictures[at]) }
            return
        }
        showing = pictures[at + 1 < pictures.count ? at + 1 : at - 1].id
        remove(pictures[at])
    }

    /// Draws the pictures beside the one that shows, once it's stayed, and has more of them read.
    private func getReady() async {
        guard (try? await Task.sleep(for: .milliseconds(80))) != nil else { return }
        let pictures = album.pictures
        guard let at = pictures.firstIndex(where: { $0.id == current }) else { return }
        let nearest = (max(0, at - Self.beside)...min(pictures.count - 1, at + Self.beside))
            .sorted { (abs($0 - at), -$0) < (abs($1 - at), -$1) }
            .map { pictures[$0] }
        album.readAhead(nearest, as: .screen)
        for picture in nearest.prefix(Self.drawn) {
            guard !Task.isCancelled else { return }
            _ = await PictureDrawing.draw(picture, .whole, of: album)
        }
    }
}
