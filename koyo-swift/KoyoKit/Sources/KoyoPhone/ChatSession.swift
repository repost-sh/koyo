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
    /// Its record, as the core last said; nil until it opens.
    package private(set) var thread: ChatThread?
    /// Whether a run of it is working now, which a person can stop.
    package private(set) var isWorking = false
    /// How full its conversation is, as of the last run that said.
    package private(set) var context: ContextFill?
    /// What its agent offers it to be set to; nil until the host says.
    package private(set) var catalog: ChatCatalog?
    /// What went wrong the last time something was asked of the chat.
    package var failure: PhoneFailure?

    @ObservationIgnored private let phone: Phone
    /// How many screens follow it now.
    @ObservationIgnored private var followers = 0
    /// The rows that show each item text streams into, by the item's id.
    @ObservationIgnored private var streaming: [String: [ChatRow]] = [:]

    init(phone: Phone, key: ChatKey) {
        self.phone = phone
        self.key = key
    }

    /// Shows `view`, the chat as the core laid it out now, while a screen follows it: a row it
    /// had keeps its place and changes only if what it shows did, and the list of rows changes
    /// only if a row came, went or moved.
    func show(_ view: ThreadView) {
        guard followers > 0 else { return }
        thread = view.thread
        isWorking = view.isWorking
        context = view.context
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
    /// between card and page never tears down the host subscription, opening on the first.
    @discardableResult
    package func open() -> Task<Void, Never>? {
        followers += 1
        guard followers == 1 else { return nil }
        return Task { await ask(.openThread(host: key.host, thread: key.thread)) }
    }

    /// A screen stops following the chat: decrements the follower count synchronously, leaving on
    /// the host once no screen remains.
    @discardableResult
    package func leave() -> Task<Void, Never>? {
        followers -= 1
        guard followers == 0 else { return nil }
        return Task { await ask(.leaveThread(host: key.host, thread: key.thread)) }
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

    /// Closes it on every device, which stops it (D13); true once the host has.
    package func close() async -> Bool {
        await ask(.closeThread(host: key.host, thread: key.thread))
    }

    /// Sends `text`, with `files` the app keeps; true once the host has it.
    package func send(_ text: String, files: [FileToSend]) async -> Bool {
        await ask(.send(host: key.host, thread: key.thread, text: text, files: files))
    }

    /// Stops the turn working now.
    package func stop() async {
        await ask(.stop(host: key.host, thread: key.thread))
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

    private static let log = Diagnostics.logger("chats")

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
