//! The workspace service's local half (`docs/remote.md` 7.2): its folder (`paths`) and the
//! app's own service, which only the app starts and stops (`own`), on top of the protocol and
//! the client every device speaks (`koyo_workspace_wire`), which is re-exported here whole.

pub mod own;
pub mod paths;

pub use koyo_workspace_wire::*;
pub use own::OwnWorkspace;
pub use paths::WorkspaceDir;
