import KoyoWire
import SwiftUI

/// The Delete Worktree sheet, as the Mac's dialog says it: "Delete <folder>?" over its path;
/// until the host answers, that it checks what deleting loses beside a spinner; then each line of
/// what the host said goes, and **Delete branch** with the branch's name when one is checked out,
/// its note under it, in red while it's on and some commits would go; Cancel and Delete, Delete
/// off until the host has said.
struct DeleteWorktreeSheet: View {
    @Environment(\.palette) private var palette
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
                            .foregroundStyle(palette.muted)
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
                                        ? palette.failed : palette.muted
                                )
                        }
                        .accessibilityIdentifier("delete-worktree-branch")
                    }
                }
                if let failure = ask.failure {
                    Text(failure).foregroundStyle(palette.failed)
                }
            }
            .disabled(ask.busy)
            .navigationTitle(Words.deleteFolder(ask.folder))
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                SheetCancel { dismiss() }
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
