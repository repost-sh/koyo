import KoyoWire
import UIKit
import UniformTypeIdentifiers

/// Where what's attached waits to be sent: the app's caches, emptied of each once its message is
/// sent.
enum Outbox {
    private static var folder: URL {
        URL.cachesDirectory.appending(path: "outbox", directoryHint: .isDirectory)
    }

    /// `photo`, the message's file `number`, kept as a JPEG, the form every agent reads; nil when it
    /// can't be written.
    @concurrent
    static func keep(_ photo: UIImage, number: Int) async -> FileToSend? {
        guard let jpeg = photo.jpegData(compressionQuality: 0.9) else { return nil }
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
    @concurrent
    static func keep(file picked: URL) async -> FileToSend? {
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
