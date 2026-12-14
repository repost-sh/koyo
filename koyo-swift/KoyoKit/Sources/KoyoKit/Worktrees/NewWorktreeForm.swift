import Foundation
import KoyoWire

/// What the New Worktree sheet is filled in with, and the request it makes, as the Mac's dialog
/// decides them (`new_worktree`): a name, the branch to start from or to work on itself, and
/// where it's made, on the project's host or in Cloud on one of the pool's Linux servers. What it's
/// made as is said under the name as it's typed, and Create waits for a name that names something.
/// A server is the one picked while it can take work, else the only one that can. Made in Cloud on
/// a server other than the project's host, it takes the files git ignores along, each ticked as
/// offered until the person ticks it otherwise. A base with no `.koyo/` environment makes none in
/// Cloud.
struct NewWorktreeForm: Equatable {
    /// Where a worktree is made.
    enum On: Hashable {
        /// The host of the project's main checkout.
        case host
        /// One of the pool's Linux servers, in a container of its own.
        case cloud
    }

    var name = ""
    /// The branch to start from, or to work on.
    var picked: BranchRef?
    /// Work on the picked branch instead of starting a new one from it.
    var existing = false
    var on = On.host
    /// The server the person picked under Cloud.
    var server: DeviceKey?
    /// What the branch list is narrowed to.
    var filter = ""
    /// The offered files the person ticked otherwise than offered, by path.
    var ticks: [String: Bool] = [:]

    /// What the branch list's heading says.
    var listHeading: String { existing ? Words.branch : Words.startFrom }

    /// The bases the filter keeps, in their order.
    func shown(_ bases: [Bases.Base]) -> [Bases.Base] {
        let filter = filter.trimmingCharacters(in: .whitespaces)
        return filter.isEmpty
            ? bases : bases.filter { $0.branch.shown.localizedStandardContains(filter) }
    }

    /// The server Cloud makes it on: the one picked while it can take work, else the only one
    /// that can.
    func server(among servers: [CloudServer]) -> DeviceKey? {
        let ready = servers.filter { $0.why == nil }.map(\.key)
        if let server, ready.contains(server) { return server }
        return ready.count == 1 ? ready.first : nil
    }

    /// Whether it takes the offered files along: made in Cloud on a server other than `host`,
    /// the project's, which has them.
    func carriesFiles(from host: DeviceKey, servers: [CloudServer]) -> Bool {
        on == .cloud && server(among: servers) != host
    }

    /// Whether `file` goes along.
    func ticked(_ file: OfferedFile) -> Bool {
        ticks[file.path] ?? file.ticked
    }

    /// What Cloud says of the base picked when it makes no worktree from it, its tip having no
    /// `.koyo/` environment: what Set Up Environment, on the Mac, answers.
    func noEnvironment(in bases: Bases) -> String? {
        guard on == .cloud, let picked else { return nil }
        return bases.branches.first { $0.branch == picked }?.noEnvironment
    }

    /// The branch an environment was saved on, which Cloud offers to start from in place of the
    /// base picked when that has none.
    func offered(in bases: Bases) -> Bases.Offered? {
        noEnvironment(in: bases) == nil ? nil : bases.environment
    }

    /// What it checks out: a new branch from the branch picked, under `prefix`, or with
    /// `existing` the branch picked itself.
    func start(prefix: String?) -> WorktreeStart? {
        guard let picked else { return nil }
        return existing ? .existing(picked) : .newBranch(base: picked, prefix: prefix)
    }

    /// The request that says what it's made as under its name as it's typed: in the host's
    /// folder for one made on the project's host, none in Cloud.
    func preview(in bases: Bases) -> PhoneRequest? {
        guard let start = start(prefix: bases.prefix) else { return nil }
        return .preview(
            name: name.trimmingCharacters(in: .whitespaces),
            start: start,
            folder: on == .host ? bases.folder : nil
        )
    }

    /// What the sheet was answered, which the request is made from: what new worktrees start from
    /// and the folder they go in, the pool's Linux servers, the files git ignores once offered, and
    /// what the name typed is made as, once previewed.
    struct Answered {
        let bases: Bases
        var servers: [CloudServer] = []
        var files: [OfferedFile]?
        let previewed: WorktreePreview?
    }

    /// The request that makes it, of `project` from its main checkout `checkout`, once the sheet is
    /// ready to make one, as it was `answered`: a branch picked, a name that names something, as
    /// the preview says, and in Cloud a server, a base with an environment and, when they go along,
    /// the files offered.
    func request(of project: Project, from checkout: Worktree, answered: Answered) -> PhoneRequest?
    {
        let (bases, servers, files) = (answered.bases, answered.servers, answered.files)
        guard answered.previewed != nil, let start = start(prefix: bases.prefix) else { return nil }
        let made: WorktreeOn
        switch on {
        case .host:
            made = .host
        case .cloud:
            guard let server = server(among: servers), noEnvironment(in: bases) == nil else {
                return nil
            }
            if carriesFiles(from: checkout.host, servers: servers) {
                guard let files else { return nil }
                made = .cloud(server: server, files: files.filter(ticked).map(\.path))
            } else {
                made = .cloud(server: server, files: [])
            }
        }
        return .createWorktree(
            host: checkout.host,
            project: checkout.path,
            key: project.key,
            projectName: project.name,
            name: name.trimmingCharacters(in: .whitespaces),
            start: start,
            on: made
        )
    }
}
