import KoyoWire

/// What the join screen says under what to scan when a code didn't join: one of the spec's
/// sentences, or for a code typed that it isn't one, and nothing else, so no error's own text can
/// reach it.
enum JoinMessage: Hashable {
    case cantReach(address: String)
    case codeRefused
    case hostDidntKnowCode
    case notACode

    /// What `failure` says on the join screen: that nothing answered at the code's address, that
    /// whatever answered there didn't know the code, or else that the code didn't work, as it
    /// didn't.
    init(_ failure: PhoneFailure) {
        switch failure.error {
        case .unreachable(let address, _): self = .cantReach(address: address)
        case .badProof: self = .hostDidntKnowCode
        default: self = .codeRefused
        }
    }

    /// What `failure` says of a code typed: that what was typed isn't a code, when it doesn't
    /// read as one; else what it says of a code scanned.
    init(typed failure: PhoneFailure) {
        if case .code = failure.error {
            self = .notACode
        } else {
            self.init(failure)
        }
    }

    var text: String {
        switch self {
        case .cantReach(let address): Words.cantReach(address)
        case .codeRefused: Words.codeRefused
        case .hostDidntKnowCode: Words.hostDidntKnowCode
        case .notACode: Words.notACode
        }
    }
}
