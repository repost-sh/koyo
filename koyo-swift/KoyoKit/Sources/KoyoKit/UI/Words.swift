import Foundation

/// What the phone's screens say (`docs/remote.md` 10.3, 10.1, 10.5), and what an error or a
/// state says on them. The chat's buttons say what the Mac's do.
enum Words {
    static let tailscale = "Koyo reaches your computers through Tailscale. Install it and sign in with the same account."
    static let getTailscale = "Get Tailscale"
    static let haveTailscale = "I have it"
    static let scan = "Scan the code in Koyo → Settings → Remote access → Add Device."
    static let codeRefused = "That code didn't work."
    static let devices = "Your devices"
    static let offline = "Offline"
    static let reconnecting = "Reconnecting…"
    static let connected = "Connected"
    static let thisPhone = "This iPhone"
    static let remove = "Remove"
    /// What opens the scanner from inside a pool, as **Join…** does on the Mac (10.1).
    static let join = "Join…"
    static let setUpAgain = "Set up again"
    /// What the question before removing this phone says when no host is connected to tell.
    static let untold = "Your computers can't be told, so they'll list this iPhone until you remove it there."
    /// What a chat with no title is called, and the actions that make a chat and a terminal,
    /// as the Mac's menu says them.
    static let untitledChat = "New chat"
    static let makeChat = "New Chat"
    static let makeTerminal = "New Terminal"
    static let close = "Close"

    /// The Mac's question before closing a chat that's working (`shell/closing.rs`).
    static func closeWorkingChat(_ title: String) -> (question: String, detail: String) {
        ("Close \(title)?", "It's working. Closing stops it.")
    }

    /// The Mac's question before closing a terminal whose program is busy
    /// (`terminals/stop.rs`): its name, and what the program is doing.
    static func closeBusyTerminal(_ name: String, doing: String) -> (question: String, detail: String) {
        ("Close \(name)?", "\(name): \(doing). Closing ends what's running.")
    }

    static func cantReach(_ what: String) -> String {
        "Can't reach \(what). Check that Tailscale is connected."
    }

    /// What's said under a host another key answers for: the network is fine, and its new code
    /// joins it.
    static func wasSetUpAgain(_ host: String) -> String {
        "\(host) was set up again. Scan its code to add it."
    }

    /// What's said of `host` when it isn't reached as the member this phone knows: that it was
    /// set up again, when a call found another key at its address, else that it can't be
    /// reached.
    static func unreached(_ host: Device) -> String {
        host.state == .setUpAgain ? wasSetUpAgain(host.name) : cantReach(host.name)
    }

    /// What the question before removing `device` says under it: when it's this phone and no
    /// host of `devices` is connected to tell, that the hosts keep listing it; else nothing.
    static func removing(_ device: Device, among devices: [Device]) -> String? {
        guard device.state == .thisDevice, !devices.contains(where: { $0.state == .connected }) else {
            return nil
        }
        return untold
    }

    static func needs(_ release: String) -> String {
        "Needs Koyo \(release) or later"
    }

    static func removeDevice(_ name: String) -> String {
        "Remove \(name) from your devices?"
    }

    /// What a host says beside its name: how it stands, and nothing when it's connected.
    static func beside(_ host: Device) -> String? {
        switch host.state {
        case .connected, .thisDevice: nil
        default: state(of: host)
        }
    }

    /// What a worktree's row says after its branch, as the Mac's sidebar does (`docs/hosts.md`
    /// 6.1): its host's name, and how the host stands while it isn't connected, "koyo-studio ·
    /// Offline"; "Offline" alone for a host the pool doesn't list.
    static func onRow(_ host: Device?) -> String {
        guard let host else { return offline }
        return [host.name, beside(host)].compactMap { $0 }.joined(separator: " · ")
    }

    /// How a device stands in Your devices; nothing for another phone, which this one never
    /// calls.
    static func state(of device: Device) -> String? {
        switch device.state {
        case .thisDevice: thisPhone
        case .connected: connected
        case .reconnecting: reconnecting
        case .offline: offline
        case .behind(.thatDevice(let needs)), .behind(.thisDevice(let needs)): self.needs(needs)
        case .setUpAgain: setUpAgain
        case .notAHost: nil
        }
    }

    /// What a host's part of a screen says when asking it something failed: that it can't be
    /// reached or was set up again, or that one side needs a newer Koyo, else what the core said.
    static func failed(_ failure: PhoneFailure, host: Device) -> String {
        switch failure.error {
        case .unreachable, .noAnswer, .noHost, .refused(.serviceDown):
            return unreached(host)
        case .wrongKey:
            return wasSetUpAgain(host.name)
        case .service(let service, _):
            switch host.services[service] {
            case .offline: return unreached(host)
            case .behind(let needs): return self.needs(needs)
            case .online, nil: return failure.says
            }
        case .wire(.thatDevice(let needs)), .wire(.thisDevice(let needs)):
            return self.needs(needs)
        default:
            return failure.says
        }
    }

    /// What every device says once of each device that joined (10.1), derived as the Mac does:
    /// the devices `now` lists that `before` didn't, under the same count of this phone's own
    /// joins. None when there was no `before`, none under another count, which lists the pool
    /// this phone's own join brought, and never this phone.
    static func joined(before: PoolListing?, now: PoolListing) -> [String] {
        guard let before, before.joins == now.joins else { return [] }
        let listed = Set(before.devices.map(\.key))
        return now.devices
            .filter { $0.state != .thisDevice && !listed.contains($0.key) }
            .map { "\($0.name) joined your devices." }
    }
}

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
        case .wire(.thatDevice(let needs)), .wire(.thisDevice(let needs)): self = .needs(release: needs)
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
