import Foundation
import KoyoWire
import Observation
import os

/// A chat on a host, one for every screen that shows it (`Phone.chat`): open on the host while
/// any of them follows it, as the core lays it out then and again each time it says it changed,
/// and let go once the last stops. What a screen reads of it changes only when it does: which rows
/// it has as one comes, goes or moves, its record, whether it works and how full it is; what a
/// row shows changes in the row alone (`ChatRow`), so text streaming into an answer draws that
/// row and nothing else.
@MainActor
@Observable
package final class ChatSession {
    package let key: ChatKey
    /// Its rows, newest last, as the core last laid them out; none until it opens.
    package private(set) var rows: [ChatRow] = []
    /// Every picture of the chat, in its timeline's order: those its host listed, however far back,
    /// and after them those that came since (`ChatSession+Pictures`).
    package private(set) var pictures: [Attachment] = []
    /// The pictures of what it holds.
    package private(set) var heldPictures: [Attachment] = []
    /// Every one of the chat's as its host last listed them.
    @ObservationIgnored private var listedPictures: [Attachment] = []
    /// How many of a chat's pictures, the newest, are read ahead before it's opened.
    private static let picturesAhead = 24
    /// Its record, as the core last said; nil until it opens.
    package private(set) var thread: ChatThread?
    /// Whether a run of it is working now, which a person can stop.
    package private(set) var isWorking = false
    /// Whether anything works for it, its turn or what its agent runs beside it.
    package private(set) var atWork = false
    /// What its composer says of the messages its queue holds for a person; nil while it holds
    /// none.
    package private(set) var heldQueue: String?
    /// The message of its queue being changed where it shows; nil while none is.
    package private(set) var queuedEdit: QueuedEdit?
    /// What's written in its composer and not sent yet, whichever screen shows it: kept for it as
    /// it changes (`Phone.keep`), so it's there again when the chat next opens, after a restart
    /// too.
    package var draft: Draft {
        didSet { phone.keep(draft, for: key) }
    }
    /// What its info page shows of it; nil until it opens.
    package private(set) var info: ChatInfo?
    /// What its agent offers it to be set to; nil until the host says.
    package private(set) var catalog: ChatCatalog?
    /// What went wrong the last time something was asked of the chat.
    package var failure: PhoneFailure?

    @ObservationIgnored let phone: Phone
    /// How many screens follow it now.
    @ObservationIgnored private var followers = 0
    /// Whether this session is awaiting a preloaded snapshot from `ChatCache` while unfollowed.
    @ObservationIgnored private var expectsPreload = false
    /// Whether the core is currently subscribed to this thread.
    @ObservationIgnored private var subscribed = false
    /// Serializes open/leave requests to the core so rapid leave-then-open transitions never run
    /// out of order on the core's concurrent request queue.
    @ObservationIgnored private var subscriptionTask: Task<Void, Never>?
    /// Whether its host was told the person came back to it, since they last looked away.
    @ObservationIgnored private var isBack = false
    /// The rows that show each item text streams into, by the item's id.
    @ObservationIgnored private var streaming: [String: [ChatRow]] = [:]

    init(phone: Phone, key: ChatKey) {
        self.phone = phone
        self.key = key
        draft = phone.draft(for: key)
    }

    /// Whether any screen is currently following this chat live.
    package var isFollowed: Bool { followers > 0 }

    /// Marks this session ready to accept an upcoming preloaded snapshot while unfollowed.
    func expectPreload() {
        expectsPreload = true
    }

    /// Cancels a pending preload expectation after a failed warm request.
    func cancelPreload() {
        expectsPreload = false
    }

    /// Restores a disk-cached snapshot when a cold session is first created so the screen opens
    /// with content on frame 0 while the live stream catches up in the background. Returns whether
    /// the snapshot was applied.
    @discardableResult
    func restoreCached(_ view: ThreadView) -> Bool {
        guard thread == nil, rows.isEmpty else { return false }
        apply(view)
        return true
    }

    /// Shows `view`, the chat as the core laid it out now, whether from a live subscription or a
    /// requested preload: a row it had keeps its place and changes only if what it shows did, and
    /// the list of rows changes only if a row came, went or moved.
    func show(_ view: ThreadView) {
        guard followers > 0 || expectsPreload else { return }
        expectsPreload = false
        apply(view)
        if followers == 0 {
            readAhead(heldPictures.suffix(Self.picturesAhead).reversed(), as: .thumbnail)
        }
    }

    private func apply(_ view: ThreadView) {
        thread = view.thread
        isWorking = view.isWorking
        atWork = view.work.pace != nil
        if info != view.info { info = view.info }
        let pictures = view.pictures
        if heldPictures != pictures {
            heldPictures = pictures
            gatherPictures()
        }
        if heldQueue != view.held { heldQueue = view.held }
        if let edit = queuedEdit,
            !view.runs.contains(where: { $0.id == edit.run && $0.status == .queued })
        {
            queuedEdit = nil
            giveBack(edit)
        }
        let held = Dictionary(rows.map { ($0.id, $0) }) { kept, _ in kept }
        var streaming: [String: [ChatRow]] = [:]
        let shown = view.rows.map { row in
            let shows = RowShows(row, in: view)
            let shown = held[row.id] ?? ChatRow(row, shows: shows)
            shown.show(row, shows)
            for item in shows.streaming {
                streaming[item, default: []].append(shown)
            }
            return shown
        }
        self.streaming = streaming
        if !shown.elementsEqual(rows, by: ===) {
            rows = shown
        }
    }

    /// Grows the text of an item of the chat by what streamed into it, while a screen follows
    /// it: only the rows that show the item change.
    func append(_ grown: Appended) {
        guard followers > 0 else { return }
        for row in streaming[grown.item] ?? [] {
            row.grow(grown.item, by: grown.text)
        }
    }

    /// A screen follows the chat: increments the follower count synchronously so a handoff
    /// between its tab and its page never tears down the host subscription, syncing to the core in
    /// order.
    @discardableResult
    package func open() -> Task<Void, Never>? {
        followers += 1
        return syncSubscription()
    }

    /// A screen stops following the chat: decrements the follower count synchronously, leaving on
    /// the host once no screen remains, ordered after any in-flight open or leave.
    @discardableResult
    package func leave() -> Task<Void, Never>? {
        followers = max(0, followers - 1)
        return syncSubscription()
    }

    /// Drives the core subscription state (`subscribed`) toward `followers > 0` one RPC at a time
    /// so concurrent `leaveThread` and `openThread` calls can never race out of order.
    private func syncSubscription() -> Task<Void, Never>? {
        if let running = subscriptionTask {
            return running
        }
        guard (followers > 0) != subscribed else { return nil }
        let task = Task {
            defer { subscriptionTask = nil }
            while (followers > 0) != subscribed {
                if followers > 0 {
                    guard await ask(.openThread(host: key.host, thread: key.thread)) else { break }
                    subscribed = true
                } else {
                    await ask(.leaveThread(host: key.host, thread: key.thread))
                    subscribed = false
                }
            }
        }
        subscriptionTask = task
        return task
    }

    /// Loads the full item `id` from the core's local replica when a collapsed work row expands.
    package func item(id: String) async -> Item? {
        if case .success(.item(let loaded))? = await phone.ask(
            .chatItem(host: key.host, thread: key.thread, item: id)
        ) {
            return loaded
        }
        return nil
    }

    /// Takes in every picture of the chat, as its host `listed` them.
    func list(_ listed: [Attachment]) {
        guard listedPictures != listed else { return }
        listedPictures = listed
        gatherPictures()
    }

    private func gatherPictures() {
        var known: Set<String> = []
        let every = (listedPictures + heldPictures).filter { known.insert($0.file).inserted }
        if pictures != every { pictures = every }
    }

    /// Asks what its agent offers it, for its composer's chips, once the core has said what it
    /// is, which it does after it opens. Not knowing leaves them unshown, which no one needs
    /// telling, as on the Mac.
    package func offer() async {
        guard let thread else { return }
        let asked = PhoneRequest.catalog(
            host: key.host,
            cwd: thread.cwd,
            provider: thread.provider.id
        )
        switch await phone.ask(asked) {
        case .success(.catalog(let catalog)):
            self.catalog = catalog
        case .failure(let failed):
            Self.log.warning("what a chat can choose from: \(failed.says, privacy: .public)")
        case .success, nil:
            break
        }
    }

    /// What the chat is set to, as the core last said; nil until it opens.
    package var settings: ChatSettings? {
        thread.map { ChatSettings($0) }
    }

    /// Sets the chat to `chosen`, telling the host only what changes; it shows changed once the
    /// host says it is.
    package func change(to chosen: ChatSettings) async {
        guard let thread else { return }
        let change = ChatSettings(thread).changes(to: chosen, of: thread.id)
        await ask(.updateThread(host: key.host, params: change))
    }

    /// Whether it has something new, as the home lists it.
    package var isUnread: Bool {
        phone.listedThread(key)?.unread == true
    }

    /// The person has seen it, so what it has new isn't, on every device. A host that isn't told
    /// lists it unread once it's reached again, which no one needs telling.
    ///
    /// The first time since they came `back` to it, its timeline marks what was said since they last
    /// saw it, as its host says when that was; a host that wasn't told is asked again the next.
    package func read() async {
        let back = !isBack
        isBack = true
        if await !noteRead(back: back), back { isBack = false }
    }

    /// The person looks at it no more: all that was said until now they've seen.
    package func lookAway() async {
        guard isBack else { return }
        isBack = false
        await noteRead(back: false)
    }

    @discardableResult
    private func noteRead(back: Bool) async -> Bool {
        let asked = PhoneRequest.readThread(host: key.host, thread: key.thread, back: back)
        if case .failure(let failed)? = await phone.ask(asked) {
            Self.log.warning("noting a chat was seen: \(failed.says, privacy: .public)")
            return false
        }
        return true
    }

    /// Closes it on every device, which stops it (D13); true once the host has.
    package func close() async -> Bool {
        await ask(.closeThread(host: key.host, thread: key.thread))
    }

    /// Sends `text`, with `files` the app keeps: a turn of its own, or, while one works, a
    /// message that waits in the queue after it; true once the host has it.
    package func send(_ text: String, files: [FileToSend]) async -> Bool {
        await ask(.send(host: key.host, thread: key.thread, text: text, files: files))
    }

    /// Stops the turn working now, which holds what its queue has for a person.
    package func stop() async {
        await ask(.stop(host: key.host, thread: key.thread))
    }

    /// Does `act` to its queue, the messages that wait for a turn of their own; true once the
    /// host has.
    @discardableResult
    package func queue(_ act: QueueAct) async -> Bool {
        await ask(.queue(host: key.host, thread: key.thread, act: act))
    }

    /// Starts changing the message `run` waits to send, where it shows, from what it says.
    package func edit(queued run: Run) {
        queuedEdit = QueuedEdit(run)
    }

    /// The message being changed is written to say `text`.
    package func write(queued text: String) {
        queuedEdit?.text = text
    }

    /// Stops changing the message, which says what it said.
    package func cancelQueuedEdit() {
        queuedEdit = nil
    }

    /// The message being changed says what's written, once the host has it, unless that's
    /// nothing to say or what it said already. If it can't be changed any more, having started,
    /// what's written goes to the composer's draft.
    package func saveQueuedEdit() async {
        guard let edit = queuedEdit, edit.canSave else { return }
        queuedEdit = nil
        guard edit.isChanged else { return }
        if await !queue(.edit(run: edit.run, text: edit.text)) {
            giveBack(edit)
        }
    }

    /// What `edit` was written to say, when that's words it didn't say, goes to the composer's
    /// draft after what's written there, so neither is lost, as on the Mac.
    private func giveBack(_ edit: QueuedEdit) {
        guard edit.isChanged, !edit.text.isEmpty else { return }
        draft.text = draft.text.isEmpty ? edit.text : "\(draft.text)\n\n\(edit.text)"
    }

    /// Answers `request`, what the agent asks.
    package func respond(to request: String, with response: AgentResponse) async {
        await ask(
            .respond(
                host: key.host,
                respond: .init(threadId: key.thread, requestId: request, response: response)
            )
        )
    }

    static let log = Diagnostics.logger("chats")

    @discardableResult
    private func ask(_ request: PhoneRequest, then use: (Answer) -> Void = { _ in }) async -> Bool {
        switch await phone.ask(request) {
        case .success(let answer):
            use(answer)
            failure = nil
            return true
        case .failure(let failed):
            failure = failed
            return false
        case nil:
            return false
        }
    }
}
