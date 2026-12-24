import KoyoPhone
import KoyoWire
import SwiftUI
import UniformTypeIdentifiers

/// A picture's file as the person shares it: a copy of its own, under the picture's name.
struct SharedPicture: Identifiable {
    let id = UUID()
    let file: URL

    /// `picture` of `album` as its host keeps it, read if it wasn't; nil when it can't be.
    @MainActor
    static func of(_ picture: Attachment, in album: any PictureAlbum) async -> SharedPicture? {
        guard let read = await album.read(picture, as: .whole) else { return nil }
        return await copy(of: read, named: picture.fileName)
    }

    @concurrent
    private static func copy(of read: URL, named name: String) async -> SharedPicture? {
        let folder = URL.temporaryDirectory.appending(
            path: "shared-\(UUID().uuidString)",
            directoryHint: .isDirectory
        )
        let file = folder.appending(path: name)
        do {
            try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
            try FileManager.default.copyItem(at: read, to: file)
        } catch {
            return nil
        }
        return SharedPicture(file: file)
    }

    func forget() {
        try? FileManager.default.removeItem(at: file.deletingLastPathComponent())
    }
}

extension Attachment {
    /// Its name as a file's of its type, which a pasted picture's has no ending for.
    fileprivate var fileName: String {
        let safe = name.replacingOccurrences(of: "/", with: "-")
        guard let type = UTType(mimeType: mime), let ending = type.preferredFilenameExtension,
            UTType(filenameExtension: (safe as NSString).pathExtension) != type
        else { return safe }
        return "\(safe).\(ending)"
    }
}

/// The system's sheet that shares `picture`.
struct ShareSheet: UIViewControllerRepresentable {
    let picture: SharedPicture

    func makeUIViewController(context: Context) -> UIActivityViewController {
        UIActivityViewController(activityItems: [picture.file], applicationActivities: nil)
    }

    func updateUIViewController(_ sheet: UIActivityViewController, context: Context) {}
}
