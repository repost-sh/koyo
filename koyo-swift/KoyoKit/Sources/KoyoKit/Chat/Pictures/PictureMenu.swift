import KoyoPhone
import KoyoWire
import UIKit

/// What holding a picture of an album down offers, as the Mac's does (`chat/view/picture_menu.rs`):
/// including it in the message, copying it and sharing it. Nothing is done until one is chosen.
@MainActor
struct PictureMenu {
    let picture: Attachment
    let album: any PictureAlbum
    /// Puts the picture in the message being written.
    let include: () -> Void

    /// The menu, whose sheet of what shares the picture opens over `view`.
    func made(over view: UIView) -> UIMenu {
        let include = UIAction(
            title: Words.includeInMessage,
            image: UIImage(systemName: "plus.bubble")
        ) { _ in self.include() }
        let copy = UIAction(
            title: Words.copy,
            image: UIImage(systemName: "doc.on.doc")
        ) { _ in Task { await self.copy() } }
        let share = UIAction(
            title: Words.share,
            image: UIImage(systemName: "square.and.arrow.up")
        ) { [weak view] _ in Task { await self.share(over: view) } }
        return UIMenu(children: [include, copy, share])
    }

    private func copy() async {
        guard let read = await album.read(picture, as: .whole),
            let image = UIImage(contentsOfFile: read.path)
        else { return }
        UIPasteboard.general.image = image
    }

    private func share(over view: UIView?) async {
        guard let shared = await SharedPicture.of(picture, in: album),
            var top = view?.window?.rootViewController
        else { return }
        while let over = top.presentedViewController { top = over }
        let sheet = UIActivityViewController(
            activityItems: [shared.file],
            applicationActivities: nil
        )
        sheet.completionWithItemsHandler = { _, _, _, _ in shared.forget() }
        sheet.sheetPresentationController?.detents = [.medium(), .large()]
        top.present(sheet, animated: true)
    }
}
