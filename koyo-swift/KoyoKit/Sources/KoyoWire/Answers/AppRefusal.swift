import Foundation

/// A Mac's app refusing what it was asked, as it says it to any client: its code, as
/// `chat_at_work` or `not_found`, its sentence, whether the same may work later, and, for a close
/// that would stop chats at work, their titles, which the phone asks its person about before it
/// closes with `discard`.
package struct AppRefusal: Decodable, Hashable, Sendable {
    package let code: String
    package let message: String
    package let retryable: Bool
    package let chats: [String]

    private enum CodingKeys: String, CodingKey {
        case code, message, retryable, details
    }

    private struct Details: Decodable {
        let chats: [String]?
    }

    package init(from decoder: any Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        code = try container.decode(String.self, forKey: .code)
        message = try container.decode(String.self, forKey: .message)
        retryable = try container.decode(Bool.self, forKey: .retryable)
        chats = try container.decodeIfPresent(Details.self, forKey: .details)?.chats ?? []
    }
}
