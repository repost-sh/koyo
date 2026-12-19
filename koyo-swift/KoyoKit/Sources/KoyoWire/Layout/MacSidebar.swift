import Foundation

/// A Mac's spaces as its sidebar has them (`koyo_phone::Sidebar`), in the order their marks show,
/// each with its projects in the order the sidebar lists them and each project's worktrees, by
/// their ids, in the sidebar's order; and the id of the space the sidebar shows.
package struct MacSidebar: Decodable, Hashable, Sendable {
    package let spaces: [MacSpace]
    package let shown: UInt64
}

/// A space of a Mac's sidebar: by its id, whatever its place among the spaces, its name, and its
/// projects.
package struct MacSpace: Decodable, Hashable, Sendable, Identifiable {
    /// A project as the Mac's sidebar lists it: by its key, with its worktrees by their ids.
    package struct Placed: Decodable, Hashable, Sendable {
        package let key: Project.Key
        package let worktrees: [String]
    }

    package let id: UInt64
    package let name: String
    package let projects: [Placed]
}
