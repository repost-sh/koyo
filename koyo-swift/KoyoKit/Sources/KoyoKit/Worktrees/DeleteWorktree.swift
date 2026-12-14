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
    var folder: String { URL(filePath: worktree.path).lastPathComponent }

    /// The branch Delete offers to take along, with the note under its toggle: the one checked
    /// out, if one is.
    var branch: Deleting.Said.Branch? {
        deleting?.said.branch
    }

    /// Asks the host what deleting would lose and do.
    func inspect() async {
        deleting = nil
        switch await phone.ask(
            .inspectWorktree(host: worktree.host, project: checkout.path, worktree: worktree.id)
        ) {
        case .success(.inspected(let said)):
            deleting = said
            deleteBranch = said.deleteBranch
        case .failure(let failed):
            failure = said(failed)
        case .success, nil:
            break
        }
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
            in: Directory(phone)
        ) {
            switch await phone.ask(request) {
            case .success(.deleted(let kept)):
                return Deleted(branchKept: kept)
            case .success:
                continue
            case .failure(let failed):
                failure = said(failed)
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

    private func said(_ failed: PhoneFailure) -> String {
        host.map { Words.failed(failed, host: $0) } ?? failed.says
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

/// The Delete Worktree sheet, as the Mac's dialog says it: "Delete <folder>?" over its path;
/// until the host answers, that it checks what deleting loses beside a spinner; then each line of
/// what the host said goes, and **Delete branch** with the branch's name when one is checked out,
/// its note under it, in red while it's on and some commits would go; Cancel and Delete, Delete
/// off until the host has said.
struct DeleteWorktreeSheet: View {
    @Bindable var ask: DeleteWorktreeAsk
    /// Told why the branch stayed, once deleted, when it was to go and couldn't.
    let deleted: (String?) -> Void
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        NavigationStack {
            Form {
                Section {
                    if let deleting = ask.deleting {
                        ForEach(Array(deleting.said.lines.enumerated()), id: \.offset) { _, line in
                            Text(line)
                        }
                    } else if ask.failure == nil {
                        Standing(words: Words.checkingLoss, working: true)
                            .foregroundStyle(Palette.muted)
                    }
                } header: {
                    Text(ask.worktree.path)
                        .font(.caption.monospaced())
                        .textCase(nil)
                }
                if let branch = ask.branch {
                    Section {
                        Toggle(isOn: $ask.deleteBranch) {
                            Text("\(Words.deleteBranch) \(Text(branch.name).monospaced())")
                            Text(branch.note)
                                .foregroundStyle(
                                    branch.warns && ask.deleteBranch
                                        ? Palette.failed : Palette.muted
                                )
                        }
                        .accessibilityIdentifier("delete-worktree-branch")
                    }
                }
                if let failure = ask.failure {
                    Text(failure).foregroundStyle(Palette.failed)
                }
            }
            .disabled(ask.busy)
            .navigationTitle(Words.deleteFolder(ask.folder))
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button(Words.cancel, systemImage: "xmark") { dismiss() }
                }
                ToolbarItem(placement: .destructiveAction) {
                    if ask.busy {
                        ProgressView()
                    } else {
                        Button(Words.delete, role: .destructive) { remove() }
                            .disabled(ask.deleting == nil)
                            .accessibilityIdentifier("delete-worktree-confirm")
                    }
                }
            }
            .task { await ask.inspect() }
        }
    }

    private func remove() {
        Task {
            guard let done = await ask.delete() else { return }
            dismiss()
            deleted(done.branchKept)
        }
    }
}
