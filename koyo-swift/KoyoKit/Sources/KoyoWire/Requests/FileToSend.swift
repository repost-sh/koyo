import Foundation

/// A file to send with a message: where the app put it, and the name and type it goes by; or, for one
/// the chat's host has already, as a picture of the chat included in it, its name there, by which it's sent.
package struct FileToSend: Codable, Hashable, Sendable {
    package var path: String
    package var name: String
    package var mime: String
    package var onHost: String?

    private enum CodingKeys: String, CodingKey {
        case path, name, mime
        case onHost = "on_host"
    }

    package init(path: String, name: String, mime: String, onHost: String? = nil) {
        self.path = path
        self.name = name
        self.mime = mime
        self.onHost = onHost
    }
}
