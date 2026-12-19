import KoyoPhone
import KoyoWire
import SwiftUI

/// Deleting a worktree, asked of its host as the Mac's Delete asks it (`delete_worktree`): first
/// what deleting would lose, which deleting is then held to; its branch goes along when the host
/// says nothing goes with it, unless the person says otherwise. What's open in it is closed first.
/// Refused, as when more would go by then, or a close failing, what failed is said and the host is
/// asked again.
@MainActor
@Observable
final class DeleteWorktreeAsk: Identifiable {
    let worktree: Worktree
    /// The main checkout on the worktree's host, which names the project there.
    let checkout: Worktree
    /// What deleting would do, once the host said.
    private(set) var deleting: Deleting?
    var deleteBranch = false
    /// What deleting last failed with, in the phone's words.
    private(set) var failure: String?
    private(set) var busy = false

    @ObservationIgnored private let phone: Phone

    init(phone: Phone, worktree: Worktree, checkout: Worktree) {
        self.phone = phone
        self.worktree = worktree
        self.checkout = checkout
    }

    var host: Device? { phone.device(worktree.host) }

    /// The folder's name, which the title asks about.
    var folder: String { Words.folder(worktree.path) }

    /// The branch Delete offers to take along, with the note under its toggle: the one checked
    /// out, if one is.
    var branch: Deleting.Said.Branch? {
        deleting?.said.branch
    }

    /// Asks the host what deleting would lose and do.
    func inspect() async {
        deleting = nil
        let failed = await phone.perform(
            .inspectWorktree(host: worktree.host, project: checkout.path, worktree: worktree.id)
        ) { answer in
            guard case .inspected(let said) = answer else { return }
            deleting = said
            deleteBranch = said.deleteBranch
        }
        if let failed { failure = Words.failed(failed, host: host) }
    }

    /// Deletes it, losing no more than the host said: why its branch stayed, when it was to go
    /// and couldn't, or nil, once deleted; refused, what failed is said, the host asked again, and
    /// the sheet stays.
    func delete() async -> Deleted? {
        guard let deleting else { return nil }
        busy = true
        defer { busy = false }
        for request in deleting.requests(
            deleting: worktree,
            of: checkout,
            deleteBranch: deleteBranch,
            in: Directory(unordered: phone)
        ) {
            switch await phone.ask(request) {
            case .success(.deleted(let kept)):
                return Deleted(branchKept: kept)
            case .success:
                continue
            case .failure(let failed):
                failure = Words.failed(failed, host: host)
                await inspect()
                return nil
            case nil:
                return nil
            }
        }
        return nil
    }

    /// A worktree deleted, and why its branch stayed when it was to go and couldn't.
    struct Deleted {
        let branchKept: String?
    }
}

extension Deleting {
    /// What deleting `worktree`, of the project whose main checkout on its host is `checkout`,
    /// asks of the host, in order: each chat and terminal `directory` lists open in it closed
    /// first, as the Mac closes a worktree's pages before it deletes it, so nothing stays open in
    /// a folder that's gone; then the worktree deleted, its branch along when `deleteBranch`,
    /// losing no more than the host said.
    func requests(
        deleting worktree: Worktree,
        of checkout: Worktree,
        deleteBranch: Bool,
        in directory: Directory
    ) -> [PhoneRequest] {
        directory.sessions(in: worktree).map(\.closeRequest)
            + [
                .deleteWorktree(
                    host: worktree.host,
                    project: checkout.path,
                    worktree: worktree.id,
                    loss: loss,
                    deleteBranch: deleteBranch
                )
            ]
    }
}
