import Foundation

/// What stopped a request, as the core says it: its case, to switch on, and the sentence it says,
/// to show where no screen has words of its own for the case.
package struct PhoneFailure: Error, Hashable, Sendable {
    package let error: PhoneError
    package let says: String

    package init(_ error: PhoneError, says: String) {
        self.error = error
        self.says = says
    }

    /// A request or an answer that this build couldn't write or read, which a core of another
    /// build than the app's would make.
    package static func unread(_ error: any Error) -> PhoneFailure {
        let said = String(describing: error)
        return PhoneFailure(.failed(said), says: said)
    }
}

/// A request's outcome as the C boundary writes it: `{"Ok": answer}`, or `{"Err": error,
/// "says": sentence}`.
package struct Outcome: Decodable {
    package let result: Result<Answer, PhoneFailure>

    private enum CodingKeys: String, CodingKey {
        case ok = "Ok"
        case err = "Err"
        case says
    }

    package init(from decoder: any Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        if container.contains(.ok) {
            result = .success(try container.decode(Answer.self, forKey: .ok))
        } else {
            result = .failure(
                PhoneFailure(
                    try container.decode(PhoneError.self, forKey: .err),
                    says: try container.decode(String.self, forKey: .says)
                )
            )
        }
    }
}
