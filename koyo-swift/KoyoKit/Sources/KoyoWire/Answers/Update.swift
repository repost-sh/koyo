import Foundation

/// What the phone hands the app as it changes (`koyo_phone::Update`), as JSON; a terminal's
/// screen comes packed instead (`TerminalFrame`).
package enum Update: Decodable, Hashable, Sendable {
    case state(PhoneState)
    /// The home as it is now (`Home`), once every part of every host it's made of answered on the
    /// connection up to it now, or the host is out of reach; then again each time it changes.
    case home(Home)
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
    /// The layout of the worktree `worktree`, by its id, current on `host`, which the core says
    /// unasked of each worktree of the home, before the home that lists it, and again each time it
    /// changes: the tabs of the Mac's app where its project lives, as it listed them last, none
    /// where it lists none; or nil, when its sessions stand alone: no Mac holds its project, or
    /// that Mac's app never answered.
    case layout(host: DeviceKey, worktree: String, layout: MacLayout?)
    /// What the checkout of the worktree `worktree`, by its id, on `host` has changed and how its
    /// branch stands, followed since it was asked for, as it is now: nil while it can't be
    /// followed, as for a worktree in a container.
    case checkout(host: DeviceKey, worktree: String, checkout: Checkout?)
    /// What new branches go under on the Mac `host`, as it is now: nil while its app can't be
    /// reached, when New Worktree takes the default.
    case settings(host: DeviceKey, branchPrefix: BranchPrefix?, themes: PickedThemes?)
    /// The colour theme of the Mac `host`, as it is now: what its app said last stays while it
    /// can't be reached.
    case look(host: DeviceKey, look: MacTheme)
    /// The accounts of the Mac `host`, Claude's first, with their usage as last read, as they are
    /// now: what its app said last stays while it can't be reached.
    case accounts(host: DeviceKey, accounts: [Account])

    private struct Thread: Decodable {
        let host: DeviceKey
        let thread: ThreadView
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
    private struct Accounts: Decodable {
        let host: DeviceKey
        let accounts: [Account]
    }
    private struct Look: Decodable {
        let host: DeviceKey
        let look: MacTheme
    }

    package init(from decoder: any Decoder) throws {
        let tagged = try Tagged(from: decoder)
        switch tagged.name {
        case "state": self = .state(try tagged.value())
        case "home": self = .home(try tagged.value())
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
        case "accounts":
            let fields = try tagged.value(Accounts.self)
            self = .accounts(host: fields.host, accounts: fields.accounts)
        default: throw tagged.unknown("update")
        }
    }
}
