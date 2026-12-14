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
            bases: bases,
            servers: servers,
            files: files,
            previewed: preview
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
        switch await phone.ask(
            .branches(host: checkout.host, project: checkout.path, prefix: .githubUser)
        ) {
        case .success(.branches(let read)):
            bases = read
            form.picked = form.picked ?? read.default
        case .failure(let failed):
            failure = said(failed)
        case .success, nil:
            break
        }
        if case .success(.servers(let listed)) = await phone.ask(.servers(host: checkout.host)) {
            servers = listed
        }
    }

    /// Makes it on the project's host or in Cloud, asking for the files git ignores as Cloud is
    /// chosen.
    func choose(_ on: NewWorktreeForm.On) async {
        form.on = on
        guard on == .cloud, files == nil else { return }
        switch await phone.ask(.offeredFiles(host: checkout.host, project: checkout.path)) {
        case .success(.offeredFiles(let offered)): files = offered
        case .failure(let failed): failure = said(failed)
        case .success, nil: break
        }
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
            failure = said(failed)
            return nil
        case .success, nil:
            return nil
        }
    }

    private func said(_ failed: PhoneFailure) -> String {
        host.map { Words.failed(failed, host: $0) } ?? failed.says
    }
}

/// The New Worktree sheet, in the Mac's dialog's order and words: its heading and the project
/// it's in; what it's for; **On**, the project's host or Cloud, and under Cloud **Server**, one
/// that can't take work dimmed with why; the files git ignores that go too; **Start from** (or
/// **Branch**), the host's branches narrowed by a filter, in Cloud what's said of a base with no
/// environment and **Base on koyo/environment** where it's offered; **Work on this branch**; then
/// Cancel and Create.
struct NewWorktreeSheet: View {
    @Bindable var ask: NewWorktreeAsk
    /// Told what opening a chat in the worktree made came to: its failure, or nil.
    let opened: (Worktree, PhoneFailure?) -> Void
    @Environment(Navigator.self) private var navigator
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        NavigationStack {
            Form {
                Section {
                    TextField(Words.worktreeName, text: $ask.form.name)
                        .textInputAutocapitalization(.never)
                        .autocorrectionDisabled()
                        .accessibilityIdentifier("new-worktree-name")
                } footer: {
                    previewLines
                }
                onSection
                if ask.form.on == .cloud {
                    serverSection
                    filesSection
                }
                baseSection
                Section {
                    Toggle(isOn: $ask.form.existing) {
                        Text(Words.workOnBranch)
                        Text(Words.workOnBranchDetail)
                    }
                } footer: {
                    if let failure = ask.failure {
                        Text(failure).foregroundStyle(Palette.failed)
                    }
                }
            }
            .disabled(ask.creating)
            .navigationTitle(Words.newWorktreeHeading)
            .navigationSubtitle(Words.inProject(ask.project.name))
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button(Words.cancel, systemImage: "xmark") { dismiss() }
                }
                ToolbarItem(placement: .confirmationAction) {
                    if ask.creating {
                        ProgressView()
                    } else {
                        Button(Words.create, systemImage: "checkmark") { create() }
                            .disabled(ask.request == nil)
                            .accessibilityIdentifier("new-worktree-create")
                    }
                }
            }
            .task { await ask.load() }
            .task(id: ask.previewing) { await ask.showPreview() }
        }
    }

    /// What it's made as, under its name, as the Mac says it: the branch it checks out, else what
    /// new branches go under; made on the project's host, the folder too, else the folder it goes
    /// in.
    @ViewBuilder private var previewLines: some View {
        if let bases = ask.bases {
            VStack(alignment: .leading, spacing: 2) {
                if let preview = ask.preview {
                    Label(preview.branch, systemImage: "arrow.triangle.branch")
                        .foregroundStyle(.primary)
                        .accessibilityIdentifier("new-worktree-branch")
                } else {
                    Label(bases.prefix.map { "\($0)/" } ?? "", systemImage: "arrow.triangle.branch")
                }
                if ask.form.on == .host {
                    Label(ask.preview?.folder ?? "\(bases.folder)/", systemImage: "folder")
                        .accessibilityIdentifier("new-worktree-folder")
                }
            }
            .font(.footnote.monospaced())
            .foregroundStyle(Palette.muted)
        }
    }

    /// **On**: the project's host, picked at first, or Cloud, dimmed with where to add a server
    /// while the pool has none.
    private var onSection: some View {
        Section(Words.on) {
            choice(ask.host?.name ?? "", why: nil, chosen: ask.form.on == .host) {
                Task { await ask.choose(.host) }
            }
            choice(
                Words.cloud,
                why: ask.servers.isEmpty ? Words.noServer : nil,
                chosen: ask.form.on == .cloud
            ) {
                Task { await ask.choose(.cloud) }
            }
        }
    }

    /// **Server**: each of the pool's Linux servers, the one Cloud makes it on checked.
    private var serverSection: some View {
        Section(Words.server) {
            let on = ask.form.server(among: ask.servers)
            ForEach(ask.servers) { server in
                choice(server.name, why: server.why, chosen: on == server.key) {
                    ask.form.server = server.key
                }
            }
        }
    }

    /// The files git ignores that go too, each with a tick, once offered; none when there are none.
    @ViewBuilder private var filesSection: some View {
        if ask.form.carriesFiles(from: ask.checkout.host, servers: ask.servers),
            let files = ask.files, !files.isEmpty
        {
            Section(Words.filesGoToo) {
                ForEach(files) { file in
                    Toggle(
                        file.path,
                        isOn: Binding(
                            get: { ask.form.ticked(file) },
                            set: { ask.form.ticks[file.path] = $0 }
                        )
                    )
                    .font(.footnote.monospaced())
                }
            }
        }
    }

    /// **Start from**, or **Branch**: the host's branches, the filter narrowing them, the default
    /// marked; in Cloud, what's said of a base with no environment, and the branch offered in
    /// its place.
    private var baseSection: some View {
        Section {
            TextField(Words.filterBranches, text: $ask.form.filter)
            if let bases = ask.bases {
                let shown = ask.form.shown(bases.branches)
                if shown.isEmpty {
                    Text(bases.branches.isEmpty ? Words.noBranches : Words.noBranchMatches)
                        .foregroundStyle(Palette.muted)
                }
                ForEach(shown, id: \.branch) { base in
                    branchRow(base.branch, isDefault: base.branch == bases.default)
                }
            } else if ask.failure == nil {
                ProgressView()
            }
        } header: {
            Text(ask.form.listHeading)
        } footer: {
            if let bases = ask.bases, let said = ask.form.noEnvironment(in: bases) {
                VStack(alignment: .leading, spacing: 8) {
                    Text(said)
                    if let offered = ask.form.offered(in: bases) {
                        HStack {
                            Text(offered.said)
                            Spacer()
                            Button(Words.baseOn(offered.branch.shown)) {
                                ask.form.picked = offered.branch
                            }
                            .buttonStyle(.bordered)
                        }
                    }
                }
            }
        }
    }

    private func branchRow(_ branch: BranchRef, isDefault: Bool) -> some View {
        Button {
            ask.form.picked = branch
        } label: {
            HStack {
                Label(branch.shown, systemImage: "arrow.triangle.branch")
                if isDefault {
                    Text(Words.defaultBranch)
                        .font(.caption)
                        .foregroundStyle(Palette.muted)
                }
                Spacer()
                if ask.form.picked == branch { Image(systemName: "checkmark") }
            }
        }
        .foregroundStyle(.primary)
        .accessibilityAddTraits(ask.form.picked == branch ? .isSelected : [])
    }

    /// A row that picks one of a few, checked when chosen, dimmed with why it can't be.
    private func choice(
        _ name: String,
        why: String?,
        chosen: Bool,
        pick: @escaping () -> Void
    ) -> some View {
        Button(action: pick) {
            HStack {
                VStack(alignment: .leading, spacing: 2) {
                    Text(name)
                    if let why {
                        Text(why)
                            .font(.footnote)
                            .foregroundStyle(Palette.muted)
                    }
                }
                Spacer()
                if chosen { Image(systemName: "checkmark") }
            }
        }
        .foregroundStyle(.primary)
        .disabled(why != nil)
        .accessibilityAddTraits(chosen ? .isSelected : [])
    }

    /// Makes it, and opens a chat in it once it's ready, as the Mac does: at once for a folder,
    /// once its container runs in Cloud.
    private func create() {
        Task {
            guard let made = await ask.create() else { return }
            dismiss()
            opened(made, await navigator.openChat(inMade: made))
        }
    }
}

extension Project {
    /// Its main checkout on `host`, which names the project there.
    func checkout(on host: DeviceKey) -> Worktree? {
        worktrees.first { $0.main && $0.host == host }
    }

    /// The main checkout New Worktree reads the branches on: `host`'s, else the first host's
    /// that has one, as the Mac reads them on a host that holds the project.
    func base(near host: DeviceKey) -> Worktree? {
        checkout(on: host) ?? worktrees.first(where: \.main)
    }
}
