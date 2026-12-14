import KoyoWire

/// What the join screen says under what to scan when a scanned code didn't join: one of the
/// spec's sentences (`docs/remote.md` 10.3, 10.1) and nothing else, so no error's own text can
/// reach it.
enum JoinMessage: Hashable {
    case cantReach(address: String)
    case codeRefused
    case needs(release: String)

    /// What `failure` says on the join screen: that nothing answered at the code's address, that
    /// one side needs a newer Koyo, or else that the code didn't work, as it didn't.
    init(_ failure: PhoneFailure) {
        switch failure.error {
        case .unreachable(let address, _): self = .cantReach(address: address)
        case .wire(.thatDevice(let needs)), .wire(.thisDevice(let needs)):
            self = .needs(release: needs)
        default: self = .codeRefused
        }
    }

    var text: String {
        switch self {
        case .cantReach(let address): Words.cantReach(address)
        case .codeRefused: Words.codeRefused
        case .needs(let release): Words.needs(release)
        }
    }
}
