import KoyoPhone
import KoyoWire
import SwiftUI

/// What floats over the viewer's picture: back to the chat, and what the picture is called and when
/// it was made, at the top; the others of its album, what shares this one, and what takes it out of
/// an album that lets go of it, at the foot.
struct PictureBars: View {
    let album: any PictureAlbum
    /// The picture that shows, by the host's name for it.
    let current: String
    let close: () -> Void
    /// Goes to the picture of that name.
    let go: (String) -> Void
    /// Whether the strip is dragged, going through the pictures.
    @Binding var passing: Bool
    /// Takes the picture that shows out of the album; nil where that's not to be done.
    let remove: (() -> Void)?
    /// The picture the system's sheet shares, and whether one is on its way there.
    @State private var shared: SharedPicture?
    @State private var sharing = false

    var body: some View {
        let pictures = album.pictures
        let at = pictures.firstIndex { $0.id == current }
        VStack(spacing: 0) {
            ZStack {
                if let at {
                    title(pictures[at], place: Words.picture(at + 1, of: pictures.count))
                }
                button("chevron.left", says: Words.close, id: "close-picture", act: close)
                    .frame(maxWidth: .infinity, alignment: .leading)
            }
            .padding(.horizontal, 16)
            Spacer(minLength: 0)
            VStack(spacing: 14) {
                if pictures.count > 1 {
                    PictureStrip(
                        pictures: pictures,
                        album: album,
                        current: current,
                        go: go,
                        passing: $passing
                    )
                    .frame(height: PictureStrip.height)
                }
                HStack {
                    button("square.and.arrow.up", says: Words.share, id: "share-picture") {
                        if let at { share(pictures[at]) }
                    }
                    .opacity(sharing ? 0.4 : 1)
                    .disabled(sharing)
                    Spacer()
                    if let remove {
                        button("trash", says: Words.remove, id: "remove-picture", act: remove)
                    }
                }
                .padding(.horizontal, 24)
            }
            .padding(.bottom, 8)
        }
        .foregroundStyle(.white)
        .sheet(
            item: $shared,
            onDismiss: { sharing = false },
            content: { picture in
                ShareSheet(picture: picture)
                    .presentationDetents([.medium, .large])
                    .ignoresSafeArea()
                    .onDisappear { picture.forget() }
            }
        )
    }

    /// What `picture` is called, and under it its file's name, or when it was made where the chat
    /// calls it no more than that; its `place` among the chat's said aloud.
    private func title(_ picture: Attachment, place: String) -> some View {
        VStack(spacing: 0) {
            Text(picture.called)
                .font(.subheadline.weight(.semibold))
            if let under = picture.title.map({ _ in picture.name })
                ?? picture.kept.map(Words.pictureTime)
            {
                Text(under)
                    .font(.caption)
                    .foregroundStyle(.white.opacity(0.8))
            }
        }
        .lineLimit(1)
        .truncationMode(.middle)
        .padding(.horizontal, 20)
        .frame(minHeight: Metrics.Header.pill)
        .glassCapsule()
        .accessibilityElement(children: .combine)
        .accessibilityValue(place)
        .accessibilityIdentifier("picture-place")
        .padding(.horizontal, Metrics.Header.pill + 12)
    }

    private func button(
        _ symbol: String,
        says: String,
        id: String,
        act: @escaping () -> Void
    ) -> some View {
        Button(action: act) {
            Image(systemName: symbol)
                .font(.body.weight(.semibold))
                .glassCircle(side: Metrics.Header.pill)
        }
        .buttonStyle(.plain)
        .accessibilityLabel(says)
        .accessibilityIdentifier(id)
    }

    /// Has the system share `picture`, as its host keeps it, once it's read.
    private func share(_ picture: Attachment) {
        sharing = true
        Task {
            shared = await SharedPicture.of(picture, in: album)
            if shared == nil { sharing = false }
        }
    }
}
