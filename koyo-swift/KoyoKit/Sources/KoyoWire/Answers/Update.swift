import Foundation

/// What the phone hands the app as it changes (`koyo_phone::Update`), as JSON; a terminal's
/// screen comes packed instead (`TerminalFrame`).
package enum Update: Decodable, Hashable, Sendable {
    case state(PhoneState)
    /// The pool's projects as one list, with the worktrees of each, as they are now: a host whose
    /// projects were followed listed them again or a project's worktrees, one added, removed or
    /// changed there by any device, or the host was removed.
    case projects([Project])
    /// A host's chats, watched since they were asked for, as they are now.
    case threads(host: DeviceKey, threads: [ThreadSummary])
    /// A host's terminals, followed since they were asked for, as they are now.
    case terminals(host: DeviceKey, terminals: [TerminalSummary])
    /// An open chat, as it is now: as it opens, and again each time anything of it changes but
    /// the text streaming into an item.
    case thread(host: DeviceKey, view: ThreadView)
    /// Text streaming into an item of an open chat, in order with the chat's other updates.
    case threadAppended(Appended)
    /// An attached terminal's connection ended, and it takes no keys until it's attached again,
    /// or it was.
    case terminalLink(host: DeviceKey, terminal: String, attached: Bool)
    /// An attached terminal was closed on its host, by any device (D13).
    case terminalClosed(host: DeviceKey, terminal: String)
    /// The layout of the worktree `worktree`, by its id, current on `host`, followed since it
    /// was asked for, as it is now: the Mac's tabs, or nil while it has none (no Mac holds its
    /// project, or that Mac's app can't be reached), when its sessions stand alone.
    case layout(host: DeviceKey, worktree: String, layout: MacLayout?)
    /// What the checkout of the worktree `worktree`, by its id, on `host` has changed and how its
    /// branch stands, followed since it was asked for, as it is now: nil while it can't be
    /// followed, as for a worktree in a container.
    case checkout(host: DeviceKey, worktree: String, checkout: Checkout?)
    /// What new branches go under on the Mac `host`, as it is now: nil while its app can't be
    /// reached, when New Worktree takes the default.
    case settings(host: DeviceKey, branchPrefix: BranchPrefix?, themes: PickedThemes?)
    /// The colour theme of the Mac `host`, as it is now: nil while its app can't be reached.
    case look(host: DeviceKey, look: MacTheme?)
    /// The spaces of the Mac `host`'s sidebar, as they are now: nil while its app can't be
    /// reached.
    case sidebar(host: DeviceKey, sidebar: MacSidebar?)

    private struct Thread: Decodable {
        let host: DeviceKey
        let thread: ThreadView
    }
    private struct Threads: Decodable {
        let host: DeviceKey
        let threads: [ThreadSummary]
    }
    private struct Terminals: Decodable {
        let host: DeviceKey
        let terminals: [TerminalSummary]
    }
    private struct Link: Decodable {
        let host: DeviceKey
        let terminal: String
        let attached: Bool
    }
    private struct Closed: Decodable {
        let host: DeviceKey
        let terminal: String
    }
    private struct Layout: Decodable {
        let host: DeviceKey
        let worktree: String
        let layout: MacLayout?
    }
    private struct CheckedOut: Decodable {
        let host: DeviceKey
        let worktree: String
        let checkout: Checkout?
    }
    private struct Settings: Decodable {
        let host: DeviceKey
        let branchPrefix: BranchPrefix?
        let themes: PickedThemes?

        private enum CodingKeys: String, CodingKey {
            case host, themes
            case branchPrefix = "branch_prefix"
        }
    }
    private struct Look: Decodable {
        let host: DeviceKey
        let look: MacTheme?
    }
    private struct Spaces: Decodable {
        let host: DeviceKey
        let sidebar: MacSidebar?
    }

    package init(from decoder: any Decoder) throws {
        let tagged = try Tagged(from: decoder)
        switch tagged.name {
        case "state": self = .state(try tagged.value())
        case "projects": self = .projects(try tagged.value())
        case "threads":
            let fields = try tagged.value(Threads.self)
            self = .threads(host: fields.host, threads: fields.threads)
        case "terminals":
            let fields = try tagged.value(Terminals.self)
            self = .terminals(host: fields.host, terminals: fields.terminals)
        case "thread":
            let fields = try tagged.value(Thread.self)
            self = .thread(host: fields.host, view: fields.thread)
        case "thread_appended": self = .threadAppended(try tagged.value())
        case "terminal_link":
            let fields = try tagged.value(Link.self)
            self = .terminalLink(
                host: fields.host,
                terminal: fields.terminal,
                attached: fields.attached
            )
        case "terminal_closed":
            let fields = try tagged.value(Closed.self)
            self = .terminalClosed(host: fields.host, terminal: fields.terminal)
        case "layout":
            let fields = try tagged.value(Layout.self)
            self = .layout(host: fields.host, worktree: fields.worktree, layout: fields.layout)
        case "checkout":
            let fields = try tagged.value(CheckedOut.self)
            self = .checkout(
                host: fields.host,
                worktree: fields.worktree,
                checkout: fields.checkout
            )
        case "settings":
            let fields = try tagged.value(Settings.self)
            self = .settings(
                host: fields.host,
                branchPrefix: fields.branchPrefix,
                themes: fields.themes
            )
        case "look":
            let fields = try tagged.value(Look.self)
            self = .look(host: fields.host, look: fields.look)
        case "sidebar":
            let fields = try tagged.value(Spaces.self)
            self = .sidebar(host: fields.host, sidebar: fields.sidebar)
        default: throw tagged.unknown("update")
        }
    }
}
