import Foundation

/// What the phone answers a request with (`koyo_phone::Answer`).
package enum Answer: Decodable, Hashable, Sendable {
    case done
    case thread(ChatThread)
    /// What a chat's agent offers it.
    case catalog(ChatCatalog)
    case terminal(TerminalRecord)
    case branches(Bases)
    case servers([CloudServer])
    /// What a worktree is made as, or nil while its name names nothing for a new branch.
    case preview(WorktreePreview?)
    case offeredFiles([OfferedFile])
    /// The worktree made, as the home has it.
    case created(Worktree)
    case inspected(Deleting)
    /// The worktree is gone; its branch stayed, for this reason, when it was to go and couldn't.
    case deleted(branchKept: String?)
    /// Where a pane of a Mac's layout is after a split, a reopen or a move.
    case pane(PanePlace)
    /// What a close of a pane or a tab of a Mac's layout took, which `reopen` brings back.
    case closed(PaneClosed)
    /// Text copied from a terminal's active selection, or nil when nothing is selected.
    case text(String?)
    /// A chat's pictures.
    case pictures([Attachment])
    /// Where a file of a chat was read to.
    case file(String)
    /// Where each of a chat's pictures is at a tile's size, by its name.
    case thumbnails([String: String])
    /// Full work item read locally from the core's replica when expanding a collapsed row.
    case item(Item?)
    /// The colour themes a Mac can be set to.
    case themes([ThemeChoice])
    /// Whose work the colour themes are.
    case acknowledgements([Acknowledgement])

    private struct Deleted: Decodable {
        let branchKept: String?

        private enum CodingKeys: String, CodingKey {
            case branchKept = "branch_kept"
        }
    }

    package init(from decoder: any Decoder) throws {
        let tagged = try Tagged(from: decoder)
        switch tagged.name {
        case "done": self = .done
        case "thread": self = .thread(try tagged.value())
        case "catalog": self = .catalog(try tagged.value())
        case "terminal": self = .terminal(try tagged.value())
        case "branches": self = .branches(try tagged.value())
        case "servers": self = .servers(try tagged.value())
        case "preview": self = .preview(try tagged.value())
        case "offered_files": self = .offeredFiles(try tagged.value())
        case "created": self = .created(try tagged.value())
        case "inspected": self = .inspected(try tagged.value())
        case "deleted": self = .deleted(branchKept: try tagged.value(Deleted.self).branchKept)
        case "pane": self = .pane(try tagged.value())
        case "closed": self = .closed(try tagged.value())
        case "text": self = .text(try tagged.value())
        case "pictures": self = .pictures(try tagged.value())
        case "file": self = .file(try tagged.value())
        case "thumbnails": self = .thumbnails(try tagged.value())
        case "item": self = .item(try tagged.value())
        case "themes": self = .themes(try tagged.value())
        case "acknowledgements": self = .acknowledgements(try tagged.value())
        default: throw tagged.unknown("answer")
        }
    }
}
