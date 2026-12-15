//! The agent host a check's chats start in the check's data folder.

/// Stops the agent host a check's chats started in its data folder, where it would run on as a
/// person's does.
pub fn stop_host(said: &mut Vec<String>) {
    let Some(data) = crate::settings::data_dir() else {
        return;
    };
    match koyo_agent::client::stop_host(
        &koyo_daemon::agent_host::dir(&data),
        env!("CARGO_PKG_VERSION"),
    ) {
        Ok(()) => said.push("stopped the agent host the check's chats started".into()),
        Err(error) => said.push(format!("the agent host is left running: {error}")),
    }
}
