import Testing
@testable import KoyoKit

/// New Worktree's form, as the Mac's dialog decides: what's typed is previewed in the host's
/// folder, or none in Cloud; Create makes a request once a branch is picked and the name names
/// something, as the preview says, checking out a new branch under the prefix or the branch
/// itself; in Cloud, once a server can take it, the base has an environment, and the files git
/// ignores were offered when they go along. The filter narrows the branches.
struct WorktreesTests {
    private let mac = DeviceKey(hex: String(repeating: "07", count: 32))
    private let linux = DeviceKey(hex: String(repeating: "09", count: 32))
    private let named = WorktreePreview(branch: "me/fix-login", folder: "/Users/me/worktrees/fix-login")

    private var checkout: Worktree {
        Worktree(id: "main", host: mac, path: "/Users/me/koyo", head: .branch("main"), main: true, container: nil, said: nil)
    }

    private var project: Project {
        Project(key: .remote("github.com/me/koyo"), name: "koyo", worktrees: [checkout])
    }

    private func bases(environment: Bool) -> Bases {
        let none = environment ? nil : "main has no .koyo/ environment. An agent can set one up."
        return Bases(
            prefix: "me",
            branches: [
                .init(branch: .local("main"), noEnvironment: none),
                .init(branch: .local("koyo/environment"), noEnvironment: nil),
            ],
            default: .local("main"),
            folder: "/Users/me/worktrees",
            environment: .init(branch: .local("koyo/environment"), said: "koyo/environment has one.")
        )
    }

    private func request(_ form: NewWorktreeForm, _ bases: Bases, servers: [CloudServer] = [], files: [OfferedFile]? = nil,
                         previewed: WorktreePreview?) -> PhoneRequest? {
        form.request(of: project, from: checkout, bases: bases, servers: servers, files: files, previewed: previewed)
    }

    @Test func createMakesARequestOnceTheNameNamesSomethingANewBranchOrTheBranchItself() {
        var form = NewWorktreeForm()
        let bases = bases(environment: true)
        #expect(form.preview(in: bases) == nil && request(form, bases, previewed: named) == nil)
        form.picked = .local("main")
        form.name = "Fix login "
        let start = WorktreeStart.newBranch(base: .local("main"), prefix: "me")
        #expect(form.preview(in: bases) == .preview(name: "Fix login", start: start, folder: "/Users/me/worktrees"))
        #expect(request(form, bases, previewed: nil) == nil)
        #expect(request(form, bases, previewed: named) == .createWorktree(
            host: mac, project: "/Users/me/koyo", key: .remote("github.com/me/koyo"), projectName: "koyo", name: "Fix login",
            start: start, on: .host
        ))
        form.existing = true
        guard case .createWorktree(_, _, _, _, _, let existing, _) = request(form, bases, previewed: named) else {
            Issue.record("no request for the branch itself")
            return
        }
        #expect(existing == .existing(.local("main")) && form.listHeading == "Branch")
        form.on = .cloud
        guard case .preview(_, _, let folder) = form.preview(in: bases) else {
            Issue.record("no preview in Cloud")
            return
        }
        #expect(folder == nil)
    }

    @Test func cloudTakesTheServerPickedOrTheOnlyOneReadyAndTheFilesTicked() {
        var form = NewWorktreeForm(name: "Fix login", picked: .local("main"), on: .cloud)
        let bases = bases(environment: true)
        let other = DeviceKey(hex: String(repeating: "0a", count: 32))
        let servers = [CloudServer(key: linux, name: "box", why: nil), CloudServer(key: other, name: "mini", why: "Offline")]
        let files = [OfferedFile(path: ".env", size: 12, ticked: true), OfferedFile(path: ".env.prod", size: 9, ticked: false)]
        #expect(request(form, bases, files: files, previewed: named) == nil)
        #expect(request(form, bases, servers: servers, previewed: named) == nil)
        form.server = other
        #expect(form.server(among: servers) == linux)
        form.ticks[".env.prod"] = true
        guard case .createWorktree(_, _, _, _, _, _, let on) = request(form, bases, servers: servers, files: files, previewed: named) else {
            Issue.record("no request in Cloud with a server ready and the files offered")
            return
        }
        #expect(on == .cloud(server: linux, files: [".env", ".env.prod"]))
        let mine = [CloudServer(key: mac, name: "studio", why: nil)]
        #expect(!form.carriesFiles(from: mac, servers: mine))
        #expect(request(form, bases, servers: mine, previewed: named) != nil)
    }

    @Test func cloudMakesNoneFromABaseWithNoEnvironmentAndOffersTheOneSavedOn() {
        var form = NewWorktreeForm(name: "Fix login", picked: .local("main"), on: .cloud)
        let bases = bases(environment: false)
        let servers = [CloudServer(key: mac, name: "studio", why: nil)]
        #expect(form.noEnvironment(in: bases) == "main has no .koyo/ environment. An agent can set one up.")
        #expect(request(form, bases, servers: servers, previewed: named) == nil)
        let offered = form.offered(in: bases)
        #expect(offered?.said == "koyo/environment has one.")
        form.picked = offered?.branch
        #expect(form.noEnvironment(in: bases) == nil && form.offered(in: bases) == nil)
        #expect(request(form, bases, servers: servers, previewed: named) != nil)
        form.on = .host
        form.picked = .local("main")
        #expect(form.noEnvironment(in: bases) == nil)
    }

    @Test func theFilterNarrowsTheBranchesInTheirOrder() {
        var form = NewWorktreeForm()
        let branches: [Bases.Base] = ["main", "fix/login", "fixtures", "dev"].map { .init(branch: .local($0), noEnvironment: nil) }
        #expect(form.listHeading == "Start from")
        form.filter = "FIX"
        #expect(form.shown(branches).map(\.branch.shown) == ["fix/login", "fixtures"])
        form.filter = " "
        #expect(form.shown(branches) == branches)
        #expect(BranchRef.remote(remote: "origin", branch: "main").shown == "origin/main")
    }
}
