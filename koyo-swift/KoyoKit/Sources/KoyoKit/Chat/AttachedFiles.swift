import KoyoPhone
import KoyoWire
import SwiftUI

/// What's attached to the message being written, side by side over its words: each picture small,
/// which a touch opens whole, to be swiped among the others, and each file by its name. A long
/// touch on one puts an × on every one, as the Home Screen's icons have, which takes it off the
/// message, until a touch on one of them or typing goes on.
struct AttachedFiles: View {
    let session: ChatSession
    let focused: FocusState<Bool>.Binding
    @State private var removing = false

    var body: some View {
        let album = DraftPictures(session: session)
        ScrollView(.horizontal) {
            HStack(spacing: Metrics.Composer.attachedGap) {
                ForEach(session.draft.photos, id: \.path) { file in
                    AttachedTile(file: file, album: album, removing: $removing)
                }
            }
            .padding(.horizontal, Metrics.Composer.attachedEdge)
            .padding(.top, Metrics.Composer.attachedEdge)
        }
        .scrollIndicators(.hidden)
        .opensPictures(of: album)
        .sensoryFeedback(.impact, trigger: removing) { _, now in now }
        .onChange(of: focused.wrappedValue) { removing = false }
        .onChange(of: session.draft.text) { removing = false }
    }
}

private struct AttachedTile: View {
    @Environment(\.palette) private var palette
    @Environment(PictureGallery.self) private var gallery: PictureGallery?
    let file: FileToSend
    let album: DraftPictures
    @Binding var removing: Bool

    private static let shape = RoundedRectangle(
        cornerRadius: Metrics.Composer.attachedCorners,
        style: .continuous
    )

    var body: some View {
        shown
            .frame(height: Metrics.Composer.attached)
            .clipShape(Self.shape)
            .contentShape(Self.shape)
            .onTapGesture(perform: touched)
            .onLongPressGesture { removing = true }
            .accessibilityElement(children: .ignore)
            .accessibilityLabel(file.name)
            .accessibilityAddTraits(.isButton)
            .accessibilityAction(named: Words.remove, remove)
            .accessibilityIdentifier("attached-file")
            .overlay(alignment: .topLeading) {
                if removing { cross.transition(.scale.combined(with: .opacity)) }
            }
            .animation(.snappy(duration: 0.2), value: removing)
            .modifier(Wiggles(on: removing))
    }

    @ViewBuilder private var shown: some View {
        if file.isPicture {
            let picture = Attachment(file)
            PictureTile(
                picture: picture,
                album: album,
                side: Metrics.Composer.attached,
                corners: Metrics.Composer.attachedCorners,
                opens: false
            )
        } else {
            Label(file.name, systemImage: file.symbol)
                .font(.caption)
                .fixedSize()
                .padding(.horizontal, 12)
                .frame(maxHeight: .infinity)
                .background(palette.text.opacity(0.1))
        }
    }

    private var cross: some View {
        Button(action: remove) {
            Image(systemName: "xmark")
                .font(.system(size: 10, weight: .bold))
                .foregroundStyle(palette.canvas)
                .frame(width: Metrics.Composer.cross, height: Metrics.Composer.cross)
                .background(palette.text, in: .circle)
                .padding(10)
                .contentShape(.circle)
        }
        .buttonStyle(.plain)
        .offset(x: -18, y: -18)
        .accessibilityLabel("\(Words.remove) \(file.name)")
        .accessibilityIdentifier("remove-attached")
    }

    private func touched() {
        if removing {
            removing = false
        } else if file.isPicture {
            gallery?.show(Attachment(file))
        }
    }

    private func remove() { album.session.detach(file.path) }
}

/// Leans what it's on to one side and the other while it's `on`, as the Home Screen's icons do while
/// they can be removed; not for a person who'd have less move.
private struct Wiggles: ViewModifier {
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    let on: Bool
    @State private var lean = 0.0

    func body(content: Content) -> some View {
        content
            .rotationEffect(.degrees(lean))
            .onChange(of: on && !reduceMotion, initial: true) { _, wiggles in
                guard wiggles else {
                    withAnimation(.snappy(duration: 0.15)) { lean = 0 }
                    return
                }
                lean = -1.5
                withAnimation(.easeInOut(duration: 0.13).repeatForever(autoreverses: true)) {
                    lean = 1.5
                }
            }
    }
}
