//! The workspace service's local half: its folder (`paths`) and the app's own service, which
//! only the app starts and stops (`own`), on top of the values and the client every device
//! speaks (`koyo_workspace_api`), which is re-exported here whole.

pub mod own;
pub mod paths;

pub use koyo_workspace_api::*;
pub use own::OwnWorkspace;
pub use paths::WorkspaceDir;
