import Foundation

/// A file to send with a message: where the app put it, and the name and type it goes by.
public struct FileToSend: Codable, Hashable, Sendable {
    public var path: String
    public var name: String
    public var mime: String

    public init(path: String, name: String, mime: String) {
        self.path = path
        self.name = name
        self.mime = mime
    }
}
