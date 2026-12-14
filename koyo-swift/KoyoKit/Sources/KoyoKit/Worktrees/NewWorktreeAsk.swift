import KoyoPhone
import KoyoWire
import SwiftUI

/// New Worktree of a project, asked of the host of its main checkout, `checkout`, as the Mac's
/// dialog asks it: what new worktrees start from and the pool's Linux servers first, what it's
/// made as while its name is typed, the files git ignores once Cloud is chosen, then making it.
@MainActor
@Observable
final class NewWorktreeAsk: Identifiable {
    let project: Project
    let checkout: Worktree
    var form = NewWorktreeForm()
    /// What new worktrees start from, once the host said.
    private(set) var bases: Bases?
    private(set) var servers: [CloudServer] = []
    /// The files git ignores in the main checkout, once asked for.
    private(set) var files: [OfferedFile]?
    /// What it's made as, for the name and start last previewed; nil while the name names
    /// nothing.
    private(set) var preview: WorktreePreview?
    /// What asking or making last failed with, in the phone's words.
    private(set) var failure: String?
    private(set) var creating = false

    @ObservationIgnored private let phone: Phone

    init(phone: Phone, project: Project, checkout: Worktree) {
        self.phone = phone
        self.project = project
        self.checkout = checkout
    }

    /// The host of the main checkout, which reads the branches.
    var host: Device? { phone.device(checkout.host) }

    /// The request Create makes now, if the sheet is ready to make one.
    var request: PhoneRequest? {
        guard let bases, !creating else { return nil }
        return form.request(
            of: project,
            from: checkout,
            answered: .init(bases: bases, servers: servers, files: files, previewed: preview)
        )
    }

    /// The request that previews what's typed, which the sheet asks again as it changes.
    var previewing: PhoneRequest? {
        bases.flatMap(form.preview(in:))
    }

    /// Says what it's made as, for what's typed now.
    func showPreview() async {
        guard let previewing else {
            preview = nil
            return
        }
        if case .success(.preview(let previewed)) = await phone.ask(previewing) {
            preview = previewed
        }
    }

    /// Asks the host what new worktrees start from, with the prefix the Mac starts with, and the
    /// pool's servers: the default base picked.
    func load() async {
        let failed = await phone.perform(
            .branches(host: checkout.host, project: checkout.path, prefix: .githubUser)
        ) { answer in
            guard case .branches(let read) = answer else { return }
            bases = read
            form.picked = form.picked ?? read.default
        }
        if let failed { failure = Words.failed(failed, host: host) }
        if case .success(.servers(let listed)) = await phone.ask(.servers(host: checkout.host)) {
            servers = listed
        }
    }

    /// Makes it on the project's host or in Cloud, asking for the files git ignores as Cloud is
    /// chosen.
    func choose(_ on: NewWorktreeForm.On) async {
        form.on = on
        guard on == .cloud, files == nil else { return }
        let failed = await phone.perform(
            .offeredFiles(host: checkout.host, project: checkout.path)
        ) { answer in
            if case .offeredFiles(let offered) = answer { files = offered }
        }
        if let failed { failure = Words.failed(failed, host: host) }
    }

    /// Makes it: the worktree made, or nil with what failed said.
    func create() async -> Worktree? {
        guard let request else { return nil }
        creating = true
        defer { creating = false }
        switch await phone.ask(request) {
        case .success(.created(let made)):
            return made
        case .failure(let failed):
            failure = Words.failed(failed, host: host)
            return nil
        case .success, nil:
            return nil
        }
    }
}
