import KoyoWire
import UIKit
import UniformTypeIdentifiers

/// Where what's attached waits to be sent: the app's caches, emptied of each once its message is
/// sent.
enum Outbox {
    private static var folder: URL {
        URL.cachesDirectory.appending(path: "outbox", directoryHint: .isDirectory)
    }

    /// What the next photo attached after `files` is called: by its place among them, or the first
    /// number after it none of them has.
    static func photoName(after files: [FileToSend]) -> String {
        var number = files.count + 1
        while files.contains(where: { $0.name == "photo-\(number).jpg" }) { number += 1 }
        return "photo-\(number).jpg"
    }

    /// `photo` kept as a JPEG called `name`, the form every agent reads; nil when it can't be
    /// written.
    @concurrent
    static func keep(_ photo: UIImage, named name: String) async -> FileToSend? {
        guard let jpeg = photo.jpegData(compressionQuality: 0.9) else { return nil }
        let file = folder.appending(path: "\(UUID().uuidString).jpg")
        do {
            try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
            try jpeg.write(to: file)
        } catch {
            return nil
        }
        return FileToSend(path: file.path, name: name, mime: "image/jpeg")
    }

    /// A copy of `picture`, which the chat's host has, as it's read at `read`: what's shown of it
    /// until the message that includes it is sent; nil when it can't be written.
    @concurrent
    static func keep(_ picture: Attachment, read: URL) async -> FileToSend? {
        let file = folder.appending(path: UUID().uuidString)
        do {
            try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
            try FileManager.default.copyItem(at: read, to: file)
        } catch {
            return nil
        }
        return FileToSend(
            path: file.path,
            name: picture.name,
            mime: picture.mime,
            onHost: picture.file
        )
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
