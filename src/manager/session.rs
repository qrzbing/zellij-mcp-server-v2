use super::{ActionReplyMode, ZellijSessionManager};
use crate::zellij_ipc;

impl ZellijSessionManager {
    pub fn rename_session(&mut self, new_name: String) -> anyhow::Result<()> {
        zellij_utils::sessions::validate_session_name(&new_name)
            .map_err(|error| anyhow::anyhow!(error))?;

        if self.session_name == new_name {
            return Ok(());
        }

        self.send_action(
            vec![zellij_ipc::rename_session_action(new_name.clone())],
            ActionReplyMode::UnblockOrLog,
            None,
        )?;

        self.session_name = new_name.clone();
        // Zellij 0.46 names sockets after a stable session id and records the
        // renamed display name in the session index. Keep using the socket we
        // connected to; only the display name changes.

        tracing::debug!("Renamed session to: {}", self.session_name);

        Ok(())
    }
}
