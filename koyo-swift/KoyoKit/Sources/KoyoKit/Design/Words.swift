import Foundation
import KoyoPhone
import KoyoWire

/// What the phone's screens say (`docs/remote.md` 10.3, 10.1, 10.5), and what an error or a
/// state says on them. The chat's buttons say what the Mac's do.
enum Words {
    static let tailscale =
        "Koyo reaches your computers through Tailscale. Install it and sign in with the same account."
    static let getTailscale = "Get Tailscale"
    static let haveTailscale = "I have it"
    static let scan = "Scan the code in Koyo → Settings → Remote access → Add Device."
    /// What takes the code as Add Device writes it, instead of the camera, and what its field
    /// says while empty: the address, then the eight digits.
    static let typeCode = "Type the code"
    static let writtenCode = "100.101.102.103 · 4821 9937"
    static let codeRefused = "That code didn't work."
    /// What the join screen says when the host at the code's address didn't prove it knew the
    /// code.
    static let hostDidntKnowCode = "That host didn't know the code."
    /// What the join screen says when what was typed doesn't read as a code.
    static let notACode =
        "That isn't a code. Type the address and the eight digits Add Device shows."
    static let devices = "Your devices"
    static let offline = "Offline"
    static let reconnecting = "Reconnecting"
    /// What the pill says aloud while this phone calls `hosts` again: their names, if the pool
    /// lists them.
    static func reconnecting(to hosts: [Device]) -> String {
        guard !hosts.isEmpty else { return reconnecting }
        return "Reconnecting to \(hosts.map(\.name).formatted(.list(type: .and)))"
    }
    static let connected = "Connected"
    static let thisPhone = "This iPhone"
    static let remove = "Remove"
    /// What opens the join screen from inside a pool, as **Join** does on the Mac (10.1), and what
    /// joins with the code typed on it.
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
    /// The chrome around the sessions: the home's bar, a screen's menu, its header's worktrees.
    static let more = "More"
    static let settings = "Settings"
    static let filter = "Filter"
    static let worktreesHere = "Lists the worktrees with sessions open, to switch to"
    static let noSessions = "No sessions"
    static let noProjects = "No projects"
    static let collapse = "Collapse"
    static let expand = "Expand"
    static let newSession = "New Session"
    static let addHost = "Add Host"
    static let hosts = "Hosts"
    static let allHosts = "All Hosts"
    static let done = "Done"

    /// The dots of the spaces the home's list swipes between.
    static let spaces = "Spaces"
    /// Which page of how many the home's list shows.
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
    static let tabClosed = "Tab Closed"
    static let undo = "Undo"
    /// A tab of a Mac's layout moved a place along its worktree's tabs, and closing a session
    /// on every device, as against closing the pane or the tab that shows it.
    static let moveTab = "Move Tab"
    static let moveLeft = "Move Left"
    static let moveRight = "Move Right"
    static let closeSession = "Close Session"
    static let openChat = "Open Chat"
    /// What a pane the phone doesn't draw says under its title.
    static let shownOnTheMac = "Shown on the Mac"
    /// What a session's row on the home offers, held: a terminal closed on every device, and a
    /// terminal a Mac shows in a pane of its own put back in its worktree's terminal group, as
    /// the Mac says them; and a terminal group's row, its terminals closed, which the group goes
    /// with.
    static let closeTerminal = "Close Terminal"
    static let moveToTerminalGroup = "Move to Terminal Group"
    static let closeTerminalGroup = "Close Terminal Group"
    /// A terminal of a group taken out into a tab of its own, as the Mac's menu says it.
    static let moveToNewTab = "Move to New Tab"

    /// Which pane of how many a glyph of the pane strip is.
    static func pane(_ pane: Int, of count: Int) -> String {
        "Pane \(pane) of \(count)"
    }

    /// What a pane of a Mac's layout shows, as a split's menu and a pane's card name it.
    static func paneKind(_ kind: PaneKind) -> String {
        switch kind {
        case .terminal: "Terminal"
        case .chat: "Chat"
        case .browser: "Browser"
        case .editor: "Editor"
        case .viewer: "Viewer"
        case .desktop: "Desktop"
        case .device: "Device"
        case .launcher: "Launcher"
        }
    }

    /// The question before closing what holds chats at work, `chats` by their titles, as the Mac
    /// asks before closing a working chat (`shell/closing.rs`).
    static func closeChatsAtWork(_ chats: [String]) -> Confirmation {
        guard chats.count > 1 else { return closeWorkingChat(chatTitle(chats.first ?? "")) }
        return Confirmation(
            question: "Close \(chats.count) chats?",
            detail:
                "\(chats.map(chatTitle).joined(separator: ", ")) are working. Closing stops them."
        )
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
    static let copy = "Copy"
    static let paste = "Paste"
    static let photos = "Photos"
    static let model = "Model"
    static let effort = "Effort"
    static let permission = "What the agent may do without asking"
    static let files = "Files"

    /// What the chat's box says while empty, as the Mac's says it for a chat of `provider`.
    static func ask(_ provider: Provider?) -> String {
        switch provider {
        case .antigravity: "Ask Antigravity"
        case .gemini: "Ask Gemini"
        case .grok: "Ask SpaceXSI"
        case .opencode: "Ask OpenCode"
        case .claude, .other, nil: "Ask Claude"
        }
    }

    /// What a chat is called: its title, or while it has none, what the Mac's menu calls a new one.
    static func chatTitle(_ title: String) -> String {
        title.isEmpty ? untitledChat : title
    }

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

    /// What the sign of `activity` says aloud: what it has for the person, then what works; nil when
    /// there's no sign.
    static func activity(_ activity: Activity) -> String? {
        let waits: String? =
            switch activity.attention {
            case .needsYou: "Needs input"
            case .failed: "Failed"
            case .unread: "Unread"
            case nil: nil
            }
        let subagents = activity.work.beside.subagents
        let works: String? =
            switch activity.work.pace {
            case .agent: subagents > 1 ? "Working, \(subagents) subagents" : "Working"
            case .background: "Working in the background"
            case nil: nil
            }
        let said = [waits, works].compactMap(\.self)
        return said.isEmpty ? nil : said.joined(separator: ", ")
    }

    /// The folder `path` names, by its own name, as a terminal's row says where it works.
    static func folder(_ path: String) -> String {
        let name = URL(filePath: path).lastPathComponent
        return name.isEmpty ? path : name
    }

    /// The Mac's question before closing a chat that's working (`shell/closing.rs`).
    static func closeWorkingChat(_ title: String) -> Confirmation {
        Confirmation(question: "Close \(title)?", detail: "It's working. Closing stops it.")
    }

    /// The Mac's question before closing a terminal whose program is busy
    /// (`terminals/stop.rs`): what it's called, as the core says, and what the program is doing.
    static func closeBusyTerminal(_ terminal: TerminalSummary) -> Confirmation {
        Confirmation(
            question: "Close \(terminal.title)?",
            detail: "\(terminal.title): \(doing(terminal.record)). Closing ends what's running."
        )
    }

    /// The Mac's question before ending `terminals`, whose programs closing what holds them ends
    /// (`terminals/stop.rs`): one by its name, several by how many, each with what its program is
    /// doing; nil for none, which closes without asking.
    static func closeTerminals(_ terminals: [TerminalSummary]) -> Confirmation? {
        guard let first = terminals.first else { return nil }
        guard terminals.count > 1 else { return closeBusyTerminal(first) }
        let listed = terminals.map { "\($0.title): \(doing($0.record))" }
        return Confirmation(
            question: "Close \(terminals.count) terminals?",
            detail: "\(listed.joined(separator: " · ")). Closing ends what's running."
        )
    }

    /// What `terminal`'s program is doing, as the Mac's question says it: the daemon's word for
    /// its status (`Status::words`), then why it stands so.
    static func doing(_ terminal: TerminalRecord) -> String {
        let words =
            switch terminal.status {
            case .running: "running"
            case .prompt: "at the prompt"
            case .quiet: "quiet"
            case .needsInput: "needs input"
            case .exited: "exited"
            case .unknown, .other: "starting"
            }
        return terminal.statusReason.isEmpty ? words : "\(words), \(terminal.statusReason)"
    }

    static func cantReach(_ what: String) -> String {
        "Can't reach \(what). Check that Tailscale is connected."
    }

    /// What's said under a host another key answers for: the network is fine, and its new code
    /// joins it.
    static func wasSetUpAgain(_ host: String) -> String {
        "\(host) was set up again. Scan its code to add it."
    }

    /// What's said while the hosts a screen is of are out of reach: that the network's to blame,
    /// or, off Tailscale, that, and then which can't be reached for it.
    static func unreached(_ unreached: Unreached) -> (why: String, follows: String) {
        let one = unreached.hosts.count == 1 ? unreached.hosts.first?.name : nil
        let hosts = "Can't reach \(one ?? "your computers")"
        let why =
            unreached.withoutTailscale
            ? "Not connected to Tailscale" : "Network connection problem"
        return (why, hosts)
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

    /// What's said of a host's service that lacks a call the phone makes: the build the host
    /// runs, behind this phone's, and what brings it up to it.
    static func behind(_ build: Build) -> String {
        "Runs Koyo \(build.release), which can't do this. Update it."
    }

    /// The question before removing `device` from the pool `devices` lists.
    static func remove(_ device: Device, among devices: [Device]) -> Confirmation {
        Confirmation(
            question: "Remove \(device.name) from your devices?",
            detail: removing(device, among: devices)
        )
    }

    /// A host as its badge says it aloud: its name, then how it stands while it isn't
    /// connected.
    static func named(_ host: Device) -> String {
        beside(host).map { "\(host.name), \($0)" } ?? host.name
    }

    /// How a host out of reach stands beside its name: offline, or set up again; nothing while
    /// it's connected or being called again, which the pill says (`ConnectionPill`).
    static func outOfReach(_ host: Device) -> String? {
        switch host.state {
        case .offline, .setUpAgain: state(of: host)
        case .connected, .thisDevice, .notAHost, .reconnecting: nil
        }
    }

    /// What a host says beside its name: how it stands, and nothing when it's connected.
    static func beside(_ host: Device) -> String? {
        switch host.state {
        case .connected, .thisDevice: nil
        default: state(of: host)
        }
    }

    /// How a device stands in Your devices; nothing for another phone, which this one never
    /// calls.
    static func state(of device: Device) -> String? {
        switch device.state {
        case .thisDevice: thisPhone
        case .connected: connected
        case .reconnecting: reconnecting
        case .offline: offline
        case .setUpAgain: setUpAgain
        case .notAHost: nil
        }
    }

    /// What the line over a session says of `host` once it was set up again, for the person to join
    /// it anew; nil otherwise. One out of reach or called again is said by the pill
    /// (`ConnectionPill`).
    static func hostLine(_ host: Device) -> String? {
        host.state == .setUpAgain ? wasSetUpAgain(host.name) : nil
    }

    /// What a host's part of a screen says when asking it something failed: that it can't be
    /// reached or was set up again, that its service isn't running there though the host
    /// answered, or that its service needs an update, else what the core said, as it says it too
    /// of a host the pool doesn't list.
    static func failed(_ failure: PhoneFailure, host: Device?) -> String {
        guard let host else { return failure.says }
        switch failure.error {
        case .unreachable, .noAnswer, .noHost:
            return unreached(host)
        case .wrongKey:
            return wasSetUpAgain(host.name)
        case .service(let service, _):
            switch host.services[service] {
            case .offline: return unreached(host)
            case .down: return notRunning(service, on: host)
            case .behind(let build): return behind(build)
            case .online, nil: return failure.says
            }
        default:
            return failure.says
        }
    }

    /// What's said of `host`'s `service` when the host answered and the service isn't running
    /// there: the network is fine.
    static func notRunning(_ service: Service, on host: Device) -> String {
        switch service {
        case .terminals: "Koyo's terminal service isn't running on \(host.name)."
        case .chats: "Koyo's chat service isn't running on \(host.name)."
        case .workspace: "Koyo's workspace service isn't running on \(host.name)."
        case .app: "Koyo isn't running on \(host.name)."
        }
    }

    /// What every device says once of `device`, which joined (10.1).
    static func joined(_ device: Device) -> String {
        "\(device.name) joined your devices."
    }

    /// What a key of the key bar's middle capsule is called aloud, and in Settings.
    static func key(_ key: AccessoryKey) -> String {
        switch key {
        case .esc: "Escape"
        case .ctrl: "Control"
        case .alt: "Option"
        case .shift: "Shift"
        case .right: arrow(.right)
        case .tab: "Tab"
        case .tilde: "Tilde"
        case .pipe: "Vertical Bar"
        case .slash: "Slash"
        case .dash: "Hyphen"
        case .backspace: "Delete"
        case .paste: "Paste"
        }
    }

    /// What an arrow of the key bar's D-pad is called aloud.
    static func arrow(_ arrow: Arrow) -> String {
        switch arrow {
        case .up: "Up Arrow"
        case .down: "Down Arrow"
        case .left: "Left Arrow"
        case .right: "Right Arrow"
        }
    }

    /// The Command key's shortcuts, as the shell reads them, and the keys a person would press.
    static let interrupt = "Interrupt"
    static let endOfInput = "End of Input"
    static let suspend = "Suspend"
    static let clearScreen = "Clear Screen"
    static let searchHistory = "Search History"

    /// Control held with `key`, as a shortcut's keys say it.
    static func control(_ key: String) -> String {
        "Control-\(key)"
    }

    /// The answers to what an agent asks, as the Mac's buttons say them.
    static let allow = "Allow"
    static let deny = "Deny"
    static let implement = "Implement"
    static let dismiss = "Dismiss"

    /// The camera: what it says aloud on the join screen, and in a chat, what takes a photo.
    static let camera = "Camera"

    /// What the Mac calls how hard a model thinks (`effort_label`).
    static func effort(_ effort: Effort) -> String {
        switch effort {
        case .low: "Low"
        case .medium: "Medium"
        case .high: "High"
        case .xhigh: "Extra high"
        case .max: "Max"
        }
    }

    /// What the Mac calls what an agent may do without asking (`mode_label`).
    static func mode(_ mode: PermissionMode) -> String {
        switch mode {
        case .ask: "Ask"
        case .acceptEdits: "Accept edits"
        case .auto: "Auto"
        case .fullAccess: "Full access"
        }
    }
}
