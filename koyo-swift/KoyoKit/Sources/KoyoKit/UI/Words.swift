import Foundation

/// What the phone's screens say (`docs/remote.md` 10.3, 10.1, 10.5), and what an error or a
/// state says on them. The chat's buttons say what the Mac's do.
enum Words {
    static let tailscale =
        "Koyo reaches your computers through Tailscale. Install it and sign in with the same account."
    static let getTailscale = "Get Tailscale"
    static let haveTailscale = "I have it"
    static let scan = "Scan the code in Koyo → Settings → Remote access → Add Device."
    static let codeRefused = "That code didn't work."
    static let devices = "Your devices"
    static let offline = "Offline"
    static let reconnecting = "Reconnecting"
    static let connected = "Connected"
    static let thisPhone = "This iPhone"
    static let remove = "Remove"
    /// What opens the scanner from inside a pool, as **Join** does on the Mac (10.1).
    static let join = "Join"
    static let setUpAgain = "Set up again"
    /// What the question before removing this phone says when no host is connected to tell.
    static let untold =
        "Your computers can't be told, so they'll list this iPhone until you remove it there."
    /// What a chat with no title is called, and the actions that make a chat and a terminal,
    /// as the Mac's menu says them.
    static let untitledChat = "New chat"
    static let makeChat = "New Chat"
    static let makeTerminal = "New Terminal"
    static let close = "Close"
    /// The chrome around the sessions: the home's bar, a screen's menu, the switcher.
    static let more = "More"
    static let settings = "Settings"
    static let search = "Search"
    static let filter = "Filter"
    static let allSessions = "All Sessions"
    static let worktreesHere = "Lists this host's worktrees, to switch to"
    static let noSessions = "No sessions"
    static let collapse = "Collapse"
    static let expand = "Expand"
    static let newSession = "New Session"
    static let addHost = "Add Host"
    static let hosts = "Hosts"
    static let done = "Done"

    /// Which page of how many the switcher shows.
    static func page(_ page: Int, of count: Int) -> String {
        "Page \(page) of \(count)"
    }
    /// The terminal's key bar and menus, as the Mac's menus say theirs.
    static let shortcuts = "Shortcuts"
    static let compose = "Compose"
    static let send = "Send"
    static let cancel = "Cancel"
    static let hideKeyboard = "Hide Keyboard"
    static let showKeyboard = "Show Keyboard"
    static let arrows = "Arrows"
    static let newTab = "New Tab"
    static let closeTab = "Close Tab"
    static let splitPane = "Split Pane"
    static let closePane = "Close Pane"
    static let paneClosed = "Pane Closed"
    static let undo = "Undo"

    /// Which pane of how many a glyph of the pane strip is.
    static func pane(_ pane: Int, of count: Int) -> String {
        "Pane \(pane) of \(count)"
    }
    /// New Worktree and Delete Worktree, as the Mac's menus and dialogs say them.
    static let newWorktree = "New Worktree"
    static let deleteWorktree = "Delete Worktree"
    static let newWorktreeHeading = "New worktree"
    static let worktreeName = "What's it for?"
    static let filterBranches = "Filter branches"
    static let defaultBranch = "default"
    static let on = "On"
    static let cloud = "Cloud"
    static let server = "Server"
    static let startFrom = "Start from"
    static let branch = "Branch"
    static let noBranches = "No branches to show."
    static let noBranchMatches = "No branch matches."
    static let workOnBranch = "Work on this branch"
    static let workOnBranchDetail = "Check it out as it is, instead of branching from it."
    static let create = "Create"
    static let delete = "Delete"
    static let deleteBranch = "Delete branch"
    static let checkingLoss = "Checking what deleting it loses"
    static let filesGoToo = "These files git ignores go too:"
    static let noServer = "Add a Linux server in Settings → Remote Access."
    static let branchStayed = "The worktree is gone, its branch isn't"

    /// What picks the branch an environment was saved on to start from, in Cloud.
    static func baseOn(_ branch: String) -> String {
        "Base on \(branch)"
    }

    static func inProject(_ project: String) -> String {
        "in \(project)"
    }

    static func deleteFolder(_ folder: String) -> String {
        "Delete \(folder)?"
    }

    /// Settings.
    static let terminal = "Terminal"
    static let keyboard = "Keyboard"
    static let fontSize = "Font Size"
    static let haptics = "Haptic Feedback"
    static let keys = "Keys"
    static let shownKeys = "Shown"
    static let hiddenKeys = "Hidden"
    static let showKey = "Shows it on the key bar"

    static func points(_ size: Double) -> String {
        "\(Int(size)) pt"
    }

    /// The chat's menu and composer, as the Mac's say them.
    static let closeChat = "Close Chat"
    static let stop = "Stop"
    static let attach = "Attach files or images"
    static let photos = "Photos"
    static let model = "Model"
    static let effort = "Effort"
    static let plan = "Plan"
    static let planFirst = "Plan first"
    static let permission = "What the agent may do without asking"
    static let files = "Files"

    /// What the chat's box says while empty, as the Mac's says it for a chat of `provider`.
    static func ask(_ provider: String) -> String {
        switch provider {
        case "antigravity": "Ask Antigravity"
        case "gemini": "Ask Gemini"
        default: "Ask Claude"
        }
    }

    /// How full a conversation is, as far as it can be, from 0 to 100, as the Mac works it out
    /// (`context_percent`).
    static func contextPercent(held: Int, room: Int) -> Int {
        guard room > 0 else { return 0 }
        return min(100, held * 100 / room)
    }

    /// How full the conversation is, as the Mac says it (`context_line`): "42 % · 84k of 200k".
    static func contextLine(held: Int, room: Int) -> String {
        "\(contextPercent(held: held, room: room)) % · \(tokens(held)) of \(tokens(room))"
    }

    /// From how full a conversation is the Mac's ring warns (`NEARLY_FULL`).
    static let nearlyFull = 90

    private static func tokens(_ count: Int) -> String {
        count < 1000 ? "\(count)" : "\(count / 1000)k"
    }

    /// What the home's filter keeps.
    static func shown(_ shown: Directory.Shown) -> String {
        switch shown {
        case .all: "All"
        case .terminals: "Terminals"
        case .chats: "Chats"
        case .unread: "Unread"
        }
    }

    /// What the mark beside a session's title says aloud; nothing when there's no mark.
    static func mark(_ mark: Session.Mark) -> String? {
        switch mark {
        case .settled: nil
        case .working: "Working"
        case .asking: "Needs input"
        case .unread: "Unread"
        case .failed: "Failed"
        }
    }

    /// The folder `path` names, by its own name, as a terminal's row says where it works.
    static func folder(_ path: String) -> String {
        let name = URL(filePath: path).lastPathComponent
        return name.isEmpty ? path : name
    }

    /// The Mac's question before closing a chat that's working (`shell/closing.rs`).
    static func closeWorkingChat(_ title: String) -> (question: String, detail: String) {
        ("Close \(title)?", "It's working. Closing stops it.")
    }

    /// The Mac's question before closing a terminal whose program is busy
    /// (`terminals/stop.rs`): its name, and what the program is doing.
    static func closeBusyTerminal(
        _ name: String,
        doing: String
    ) -> (question: String, detail: String) {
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
        guard device.state == .thisDevice, !devices.contains(where: { $0.state == .connected })
        else {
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
