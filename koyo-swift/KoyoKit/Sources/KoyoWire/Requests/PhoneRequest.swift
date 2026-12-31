import Foundation

/// What the app asks of the phone (`koyo_phone::Request`), sent as serde reads it.
package enum PhoneRequest: Encodable, Hashable, Sendable {
    case join(code: String)
    case remove(device: DeviceKey)
    /// Reaches every host again at once: the app is back in front, or the phone's network changed.
    case reconnect
    /// Follows what the home is made of on `host`, each part asked for again now: its projects
    /// and their worktrees, its chats, its terminals, and of a Mac its spaces.
    case home(host: DeviceKey)
    /// Says the host the person picked on the home, or every host: the home is listed in its
    /// spaces while it's a Mac whose spaces are followed.
    case homeHost(host: DeviceKey?)
    case createThread(host: DeviceKey, cwd: String)
    /// Forks `thread` on `host` into a new branched conversation.
    case forkThread(host: DeviceKey, thread: String)
    case openThread(host: DeviceKey, thread: String)
    /// Preloads a chat into the core's cache and delivers its snapshot without keeping a live
    /// subscription stream open.
    case warmThread(host: DeviceKey, thread: String)
    /// Reads the full item `item` of `thread` from the core's local replica when a collapsed work
    /// row is expanded.
    case chatItem(host: DeviceKey, thread: String, item: String)
    /// What the agent `provider` on `host` offers a chat working in `cwd`: its models, the
    /// efforts each thinks at, and what a chat that names none runs on and in.
    case catalog(host: DeviceKey, cwd: String, provider: String)
    /// Sets a chat on `host` to what `params` changes.
    case updateThread(host: DeviceKey, params: ThreadChange)
    /// Stops following a chat here; it stays as it is everywhere.
    case leaveThread(host: DeviceKey, thread: String)
    /// The person has seen a chat, so what it has new isn't, on every device. When they come `back` to
    /// it, what was said since they last had is marked in its timeline.
    case readThread(host: DeviceKey, thread: String, back: Bool)
    /// Closes a chat on every device, which stops it (D13).
    case closeThread(host: DeviceKey, thread: String)
    /// Sends a message: a turn of its own, or, while one is on, waiting in the chat's queue after
    /// it, to go as its turn comes.
    case send(host: DeviceKey, thread: String, text: String, files: [FileToSend])
    /// Every picture of `thread` on `host`, however far back, in its timeline's order.
    case threadPictures(host: DeviceKey, thread: String)
    /// Reads the file a chat on `host` names as `file`, what a message attached or a picture a tool
    /// gave back, as `rendition`, into the folder at `folder`, once: answered with where it is, at
    /// once when it's there already.
    case readFile(host: DeviceKey, file: String, rendition: Rendition, folder: String)
    /// Reads the pictures a chat on `host` names as `files`, each at a tile's size, into the folder
    /// at `folder`, once: answered with where each is, those not there yet asked of the host in one
    /// go.
    case readThumbnails(host: DeviceKey, files: [String], folder: String)
    /// Stops the turn working now, which holds what the chat's queue has for a person.
    case stop(host: DeviceKey, thread: String)
    /// Does `act` to a chat's queue, the messages that wait for a turn of their own: one sent
    /// now, changed or taken off, or all of them let go or taken off.
    case queue(host: DeviceKey, thread: String, act: QueueAct)
    /// Lays every chat out at the Mac's verbosity `preset` from now on: each open one comes
    /// again as it shows then.
    case chatVerbosity(preset: VerbosityPreset)
    case respond(host: DeviceKey, respond: Respond)
    case openTerminal(host: DeviceKey, worktree: String)
    case terminal(host: DeviceKey, terminal: String, act: TerminalAct)
    /// What new worktrees of `project`, the main checkout on `host`, start from, a new branch
    /// named under `prefix`, and the folder `host` makes them in: New Worktree's first question.
    case branches(host: DeviceKey, project: String, prefix: BranchPrefix)
    /// The pool's Linux servers, which New Worktree in Cloud makes one on, each with why it
    /// can't take one now.
    case servers(host: DeviceKey)
    /// What a worktree called `name` that checks out as `start` is made as, asking no host: the
    /// branch it checks out, and its folder in `folder`, `branches`' folder for one made on the
    /// project's host, nil in Cloud. Answered nil while `name` names nothing for a new branch.
    case preview(name: String, start: WorktreeStart, folder: String?)
    /// The files git ignores in `project`, the main checkout on `host`, which a worktree made in
    /// Cloud takes along when ticked.
    case offeredFiles(host: DeviceKey, project: String)
    /// Makes a worktree called `name` that checks out as `start` of `project`, the main checkout
    /// on `host` of the project the pool's list has as `key` and `projectName`, `on` the host or
    /// in Cloud. Answered with it once it's made.
    case createWorktree(
        host: DeviceKey,
        project: String,
        key: Project.Key,
        projectName: String,
        name: String,
        start: WorktreeStart,
        on: WorktreeOn
    )
    /// What deleting the worktree `worktree`, by its id, of `project`, the main checkout on
    /// `host`, would lose and do: Delete's first question.
    case inspectWorktree(host: DeviceKey, project: String, worktree: String)
    /// Deletes the worktree `worktree` as long as that loses no more than `loss`, what
    /// `inspectWorktree` said, and its branch with it when `deleteBranch`.
    case deleteWorktree(
        host: DeviceKey,
        project: String,
        worktree: String,
        loss: Loss,
        deleteBranch: Bool
    )
    /// Follows what the checkout of the worktree `worktree`, by its id, current on `host`, has
    /// changed and how its branch stands, as updates, until `leaveCheckout`.
    case checkout(host: DeviceKey, worktree: String)
    /// Lets go of the checkout of the worktree `worktree` on `host`.
    case leaveCheckout(host: DeviceKey, worktree: String)
    /// Does `act` to the layout of the Mac `host`, a layout's `mac`: the Mac's window stays where
    /// it is, and the Mac asks no one.
    case pane(host: DeviceKey, act: PaneAct)
    /// Follows what new branches go under on the Mac `host`, as updates.
    case settings(host: DeviceKey)
    /// Follows the colour theme of the Mac `host`, as updates, which the core draws its
    /// terminals in.
    case look(host: DeviceKey)
    /// Says the appearance the phone shows, dark when `dark`: the core draws the Macs' terminals
    /// in their themes for it.
    case appearance(dark: Bool)
    /// The colour themes a Mac can be set to, from the phone's own catalogue (`Answer.themes`).
    case themes
    /// Whose work the colour themes are, and under what licence (`Answer.acknowledgements`).
    case acknowledgements
    /// Sets the Mac `host` to the theme `theme` names, by its id, for the appearance it's a
    /// theme of.
    case pickTheme(host: DeviceKey, theme: String)
    /// Follows the accounts of the Mac `host` and their usage, as updates.
    case accounts(host: DeviceKey)
    /// Makes the account `pick` names the one its provider's chats run as, on the Mac `host`: a
    /// Claude account for every device of the pool.
    case pickAccount(host: DeviceKey, pick: AccountPick)

    /// How much of a picture is read: the file as its host keeps it, or a light copy the host makes
    /// of it, at a phone's screen's size (`koyo_chat_api::kept::Rendition`).
    package enum Rendition: String, Encodable, Hashable, Sendable {
        case whole, screen
    }

    /// The answer to `requestId`, what the agent working in `threadId` asks (`RespondParams`).
    package struct Respond: Encodable, Hashable, Sendable {
        let threadId: String
        let requestId: String
        let response: AgentResponse

        package init(threadId: String, requestId: String, response: AgentResponse) {
            self.threadId = threadId
            self.requestId = requestId
            self.response = response
        }
    }

    enum CodingKeys: String, CodingKey {
        case join, remove, reconnect, home, send, stop, queue, respond, terminal
        case homeHost = "home_host"
        case createThread = "create_thread"
        case forkThread = "fork_thread"
        case openThread = "open_thread"
        case warmThread = "warm_thread"
        case chatItem = "chat_item"
        case catalog
        case updateThread = "update_thread"
        case leaveThread = "leave_thread"
        case readThread = "read_thread"
        case readFile = "read_file"
        case readThumbnails = "read_thumbnails"
        case threadPictures = "thread_pictures"
        case closeThread = "close_thread"
        case chatVerbosity = "chat_verbosity"
        case openTerminal = "open_terminal"
        case branches, servers, preview
        case offeredFiles = "offered_files"
        case createWorktree = "create_worktree"
        case inspectWorktree = "inspect_worktree"
        case deleteWorktree = "delete_worktree"
        case checkout
        case leaveCheckout = "leave_checkout"
        case pane, settings, look, appearance, themes, acknowledgements
        case pickTheme = "pick_theme"
        case accounts
        case pickAccount = "pick_account"
    }

    enum CreateWorktreeCodingKeys: String, CodingKey {
        case host, project, key, name, start, on
        case projectName = "project_name"
    }

    enum DeleteWorktreeCodingKeys: String, CodingKey {
        case host, project, worktree, loss
        case deleteBranch = "delete_branch"
    }
}
