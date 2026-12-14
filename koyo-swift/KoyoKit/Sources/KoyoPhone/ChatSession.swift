import Foundation
import KoyoWire
import Observation
import os

/// A chat open on a host, for as long as its screen shows it: opened as it is now, then shown
/// again each time the core says it changed, until the screen closes it.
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

    package init(phone: Phone, host: DeviceKey, thread: String) {
        self.phone = phone
        key = ChatKey(host: host, thread: thread)
    }

    func show(_ view: ThreadView) {
        self.view = view
    }

    /// Opens the chat: as it is now, and from then on as it changes. Its changes come here from
    /// now on: SwiftUI may make a screen's session more than once and keep only the first,
    /// which is the one that opens.
    package func open() async {
        phone.register(self)
        await ask(.openThread(host: key.host, thread: key.thread)) { answer in
            if case .opened(let view) = answer { self.view = view }
        }
        if let thread = view?.thread {
            await offered(to: thread)
        }
    }

    /// Asks what `thread`'s agent offers it. Not knowing leaves its chips unshown, which no one
    /// needs telling, as on the Mac.
    private func offered(to thread: ChatThread) async {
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

    /// Sets the chat to what `change` says; it shows changed once the host says it is.
    package func change(_ change: ThreadChange) async {
        await ask(.updateThread(host: key.host, params: change))
    }

    /// Stops following it here: it changes no more on this phone, and stays as it is
    /// everywhere else.
    package func leave() async {
        await ask(.leaveThread(host: key.host, thread: key.thread))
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
