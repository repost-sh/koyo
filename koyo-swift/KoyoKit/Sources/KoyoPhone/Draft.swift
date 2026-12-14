import KoyoWire

/// What's written in a chat's composer and not sent yet: its text, and the photos picked for it.
package struct Draft: Codable, Hashable, Sendable {
    package var text = ""
    package var photos: [FileToSend] = []

    package init(text: String = "", photos: [FileToSend] = []) {
        self.text = text
        self.photos = photos
    }

    var isEmpty: Bool { text.isEmpty && photos.isEmpty }
}
