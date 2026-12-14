import KoyoWire
import UIKit
import UniformTypeIdentifiers

/// Where what's attached waits to be sent: the app's caches, emptied of each once its message is
/// sent.
enum Outbox {
    private static var folder: URL {
        URL.cachesDirectory.appending(path: "outbox", directoryHint: .isDirectory)
    }

    /// `data`, an image, kept as a JPEG; nil when it doesn't read as an image.
    static func keep(_ data: Data, number: Int) -> FileToSend? {
        guard let jpeg = UIImage(data: data)?.jpegData(compressionQuality: 0.9) else { return nil }
        let file = folder.appending(path: "\(UUID().uuidString).jpg")
        do {
            try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
            try jpeg.write(to: file)
        } catch {
            return nil
        }
        return FileToSend(path: file.path, name: "photo-\(number).jpg", mime: "image/jpeg")
    }

    /// A copy of the file at `picked`, which the Files picker lent, by its own name and the type
    /// its extension says; nil when it can't be read.
    static func keep(file picked: URL) -> FileToSend? {
        let lent = picked.startAccessingSecurityScopedResource()
        defer { if lent { picked.stopAccessingSecurityScopedResource() } }
        let file = folder.appending(path: UUID().uuidString).appendingPathExtension(
            picked.pathExtension
        )
        do {
            try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
            try FileManager.default.copyItem(at: picked, to: file)
        } catch {
            return nil
        }
        let type = UTType(filenameExtension: picked.pathExtension) ?? .data
        return FileToSend(
            path: file.path,
            name: picked.lastPathComponent,
            mime: type.preferredMIMEType ?? "application/octet-stream"
        )
    }

    static func forget(_ files: [FileToSend]) {
        for file in files {
            try? FileManager.default.removeItem(atPath: file.path)
        }
    }
}
