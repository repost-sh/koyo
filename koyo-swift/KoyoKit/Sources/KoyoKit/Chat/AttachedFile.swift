import KoyoWire

/// A file attached to a message, while it's composed and once it's sent: its name and its type.
protocol AttachedFile {
    var name: String { get }
    var mime: String { get }
}

extension AttachedFile {
    /// The symbol it's shown with, the same composing and sent: a photo for an image, else a
    /// document, as the Mac's tile shows a file by its icon.
    var symbol: String { mime.hasPrefix("image/") ? "photo" : "doc" }
}

extension FileToSend: AttachedFile {}

extension Attachment: AttachedFile {}
