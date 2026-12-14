import Foundation
import KoyoWire
import Observation
import os

/// A chat on a host, one for every screen that shows it (`Phone.chat`): open on the host while
/// any of them follows it, as it is then and again each time the core says it changed, and let
/// go once the last stops.
@MainActor
@Observable
package final class ChatSession {
    package let key: ChatKey
    /// The chat as the core last said; nil until it opens.
    package private(set) var view: ThreadView?
    /// What its agent offers it to be set to; nil until the host says.
    package private(set) var catalog: ChatCatalog?
    /// What went wrong the last time something was asked of the chat.
    package var failure: PhoneFailure?

    @ObservationIgnored private let phone: Phone
    /// How many screens follow it now.
    @ObservationIgnored private var followers = 0

    init(phone: Phone, key: ChatKey) {
        self.phone = phone
        self.key = key
    }

    /// Shows `view`, the chat as it changed, while a screen follows it.
    func show(_ view: ThreadView) {
        guard followers > 0 else { return }
        self.view = view
    }

    /// A screen follows the chat: the first opens it, as it is now and from then on as it
    /// changes.
    package func open() async {
        followers += 1
        guard followers == 1 else { return }
        await ask(.openThread(host: key.host, thread: key.thread)) { answer in
            if case .opened(let view) = answer { self.view = view }
        }
    }

    /// A screen stops following the chat: once none does, it changes no more on this phone, and
    /// stays as it is everywhere else.
    package func leave() async {
        followers -= 1
        guard followers == 0 else { return }
        await ask(.leaveThread(host: key.host, thread: key.thread))
    }

    /// Asks what its agent offers it, once it's open, for its composer's chips. Not knowing
    /// leaves them unshown, which no one needs telling, as on the Mac.
    package func offer() async {
        guard let thread = view?.thread else { return }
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
        view.map { ChatSettings($0.thread) }
    }

    /// Sets the chat to `chosen`, telling the host only what changes; it shows changed once the
    /// host says it is.
    package func change(to chosen: ChatSettings) async {
        guard let thread = view?.thread else { return }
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
