import Foundation

/// A file to send with a message: where the app put it, and the name and type it goes by.
package struct FileToSend: Codable, Hashable, Sendable {
    package var path: String
    package var name: String
    package var mime: String

    package init(path: String, name: String, mime: String) {
        self.path = path
        self.name = name
        self.mime = mime
    }
}
