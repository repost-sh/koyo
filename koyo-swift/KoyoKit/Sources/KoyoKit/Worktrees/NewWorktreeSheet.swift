import KoyoWire
import SwiftUI

/// The New Worktree sheet, in the Mac's dialog's order and words: its heading and the project
/// it's in; what it's for; **On**, the project's host or Cloud, and under Cloud **Server**, one
/// that can't take work dimmed with why; the files git ignores that go too; **Start from** (or
/// **Branch**), the host's branches narrowed by a filter, in Cloud what's said of a base with no
/// environment and **Base on koyo/environment** where it's offered; **Work on this branch**; then
/// Cancel and Create.
struct NewWorktreeSheet: View {
    @Environment(\.palette) private var palette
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
                        Text(failure).foregroundStyle(palette.failed)
                    }
                }
            }
            .disabled(ask.creating)
            .navigationTitle(Words.newWorktreeHeading)
            .navigationSubtitle(Words.inProject(ask.project.name))
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                SheetCancel { dismiss() }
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
            .foregroundStyle(palette.muted)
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
                        .foregroundStyle(palette.muted)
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
                        .foregroundStyle(palette.muted)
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
                            .foregroundStyle(palette.muted)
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
