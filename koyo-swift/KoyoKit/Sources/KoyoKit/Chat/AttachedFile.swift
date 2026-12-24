import KoyoWire

extension AttachedFile {
    /// The symbol it's shown with, the same composing and sent: a photo for an image, else a
    /// document, as the Mac's tile shows a file by its icon.
    var symbol: String { isPicture ? "photo" : "doc" }
}
