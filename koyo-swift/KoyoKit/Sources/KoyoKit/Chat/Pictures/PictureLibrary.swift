import KoyoPhone
import KoyoWire
import SwiftUI

/// Every picture of a chat all together, however far back, as Photos lays out an album: three to a
/// row, newest last and in sight as it opens, each opening whole to be swiped among the rest. The
/// chat's menu opens it; the Mac has the same (`chat/view/library.rs`).
struct PictureLibrary: View {
    @Environment(\.palette) private var palette
    @Environment(\.dismiss) private var dismiss
    @Environment(Phone.self) private var phone
    let session: ChatSession
    /// Whether the host was asked for the chat's pictures, so none is known to be none.
    @State private var asked = false

    var body: some View {
        let pictures = session.pictures
        NavigationStack {
            LibraryGrid(
                pictures: pictures,
                album: session,
                host: phone.device(session.key.host)?.state,
                look: TileView.Look(palette),
                included: { dismiss() }
            )
            .ignoresSafeArea()
            .overlay {
                if pictures.isEmpty {
                    if asked {
                        ContentUnavailableView(Words.noPictures, systemImage: "photo.on.rectangle")
                    } else {
                        ProgressView()
                    }
                }
            }
            .background(palette.canvas)
            .navigationTitle(Words.media)
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button(Words.close, systemImage: "xmark") { dismiss() }
                        .accessibilityIdentifier("close-library")
                }
            }
        }
        .opensPictures(of: session)
        .task(id: session.heldPictures) {
            await session.listPictures()
            asked = true
            session.readAhead(session.pictures.reversed(), as: .thumbnail)
        }
    }
}
