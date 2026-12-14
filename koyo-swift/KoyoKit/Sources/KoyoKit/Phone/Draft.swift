/// What's written in a chat's composer and not sent yet: its text, and the photos picked for it.
public struct Draft: Codable, Hashable, Sendable {
    public var text = ""
    public var photos: [FileToSend] = []

    public init(text: String = "", photos: [FileToSend] = []) {
        self.text = text
        self.photos = photos
    }

    var isEmpty: Bool { text.isEmpty && photos.isEmpty }
}
