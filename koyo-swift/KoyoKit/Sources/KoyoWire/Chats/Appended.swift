import Foundation

/// Text that grew at the end of an item of an open chat (`Update::ThreadAppended`): an answer or
/// a thought as its agent streams it, which changes nothing else of the chat. It grows the item as
/// the chat the core handed on before it holds it.
package struct Appended: Decodable, Hashable, Sendable {
    package let host: DeviceKey
    package let thread: String
    /// The item it grew, by its id.
    package let item: String
    package var text: String

    package init(host: DeviceKey, thread: String, item: String, text: String) {
        self.host = host
        self.thread = thread
        self.item = item
        self.text = text
    }

    /// Whether `other` grew the same item of the same chat, which this one's text goes before.
    package func grows(sameAs other: Appended) -> Bool {
        item == other.item && thread == other.thread && host == other.host
    }
}
