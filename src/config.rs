use std::{
    collections::BTreeSet,
    env,
    os::unix::fs::FileTypeExt,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

use zellij_utils::consts::CLIENT_SERVER_CONTRACT_DIR;

use crate::{cli::Cli, zellij_ipc};

#[derive(Clone, Debug)]
pub struct ZellijConfig {
    /// Zellij 路径
    #[allow(dead_code)]
    pub zellij_bin_path: PathBuf,
    /// Zellij Socket 路径
    pub zellij_socket_dir: PathBuf,
}

impl ZellijConfig {
    /// 从 cli 创建配置
    pub fn from_cli(_cli: &Cli) -> Self {
        let zellij_bin_path = zellij_bin_path();
        let zellij_socket_dir = zellij_socket_dir();

        tracing::debug!(
            "Using zellij binary '{}' and socket dir '{}'",
            zellij_bin_path.display(),
            zellij_socket_dir.display()
        );

        Self {
            zellij_bin_path,
            zellij_socket_dir,
        }
    }

    // 获取当前所有活跃的 Zellij Session 名称
    pub fn list_sessions(&self) -> anyhow::Result<Vec<String>> {
        let mut sessions = BTreeSet::new();

        for candidate in self.candidate_socket_paths() {
            if let Some(id) = candidate.file_name().and_then(|n| n.to_str())
                && self.session_is_alive(id, &candidate)
            {
                sessions.insert(zellij_utils::sessions::display_name_for_session_id(id));
            }
        }

        Ok(sessions.into_iter().collect())
    }

    pub fn create_background_session(&self, session_name: &str) -> anyhow::Result<bool> {
        zellij_utils::sessions::validate_session_name(session_name)
            .map_err(|error| anyhow::anyhow!(error))?;

        for candidate in self.candidate_socket_paths() {
            let Some(id) = candidate.file_name().and_then(|name| name.to_str()) else {
                continue;
            };
            if (id == session_name
                || zellij_utils::sessions::display_name_for_session_id(id) == session_name)
                && self.session_is_alive(id, &candidate)
            {
                return Ok(false);
            }
        }

        // Zellij 0.46 names sockets by a registered session id and keeps the
        // display name in its session index. Register the new session first so
        // its socket gets an id, then start and initialize the server exactly
        // like a detached CLI session does.
        let socket_dir = self.socket_dir_for_creation();
        std::fs::create_dir_all(&socket_dir)?;
        let socket_path =
            zellij_utils::consts::new_session_socket_path_in(&socket_dir, session_name);

        let mut child = Command::new(&self.zellij_bin_path)
            .arg("--server")
            .arg(&socket_path)
            .env("ZELLIJ", "0")
            .env("ZELLIJ_SESSION_NAME", session_name)
            .env_remove("ZELLIJ_SESSION_ID")
            .env_remove("ZELLIJ_PANE_ID")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()?;

        let deadline = Instant::now() + Duration::from_secs(10);
        let mut initialized = false;
        loop {
            if !initialized
                && let Ok(mut connection) = zellij_ipc::ZellijIpcConnection::connect(&socket_path)
            {
                connection.send_client_msg(zellij_ipc::first_client_connected_request(
                    env::current_dir().ok(),
                ))?;
                initialized = true;
            }

            if self.session_is_alive(session_name, &socket_path) {
                if let Err(error) = child.try_wait() {
                    tracing::debug!("Failed to check zellij server child status: {}", error);
                }
                zellij_ipc::wait_for_session_ready(&socket_path)?;
                return Ok(true);
            }

            if let Some(status) = child.try_wait()?
                && !status.success()
            {
                anyhow::bail!(
                    "Failed to create session '{}': zellij server exited with status {}",
                    session_name,
                    status
                );
            }

            if Instant::now() >= deadline {
                anyhow::bail!(
                    "Timed out waiting for session '{}' to become available",
                    session_name
                );
            }

            thread::sleep(Duration::from_millis(10));
        }
    }

    fn candidate_socket_paths(&self) -> Vec<PathBuf> {
        let mut candidates = Vec::new();
        let mut seen = BTreeSet::new();

        for root in self.candidate_search_roots() {
            if !root.exists() {
                continue;
            }

            if let Ok(entries) = std::fs::read_dir(&root) {
                for entry in entries.flatten() {
                    let path = entry.path();

                    if Self::is_socket_path(&path) && seen.insert(path.clone()) {
                        candidates.push(path.clone());
                    }

                    if path.is_dir()
                        && let Ok(children) = std::fs::read_dir(&path)
                    {
                        for child in children.flatten() {
                            let child_path = child.path();
                            if Self::is_socket_path(&child_path) && seen.insert(child_path.clone())
                            {
                                candidates.push(child_path);
                            }
                        }
                    }
                }
            }
        }

        candidates
    }

    fn candidate_search_roots(&self) -> Vec<PathBuf> {
        let mut roots = vec![self.zellij_socket_dir.to_path_buf()];

        if self.zellij_socket_dir.file_name().and_then(|n| n.to_str()) != Some("zellij")
            && let Some(parent) = self.zellij_socket_dir.parent()
        {
            roots.push(parent.to_path_buf());
        }

        roots
    }

    fn socket_dir_for_creation(&self) -> PathBuf {
        let contract_dir = CLIENT_SERVER_CONTRACT_DIR.as_str();

        if self
            .zellij_socket_dir
            .file_name()
            .and_then(|name| name.to_str())
            == Some(contract_dir)
        {
            return self.zellij_socket_dir.to_path_buf();
        }

        if self
            .zellij_socket_dir
            .file_name()
            .and_then(|name| name.to_str())
            == Some("zellij")
        {
            return self.zellij_socket_dir.join(contract_dir);
        }

        if let Some(parent) = self.zellij_socket_dir.parent()
            && parent.file_name().and_then(|name| name.to_str()) == Some("zellij")
        {
            return parent.join(contract_dir);
        }

        self.zellij_socket_dir.to_path_buf()
    }

    fn is_socket_path(path: &Path) -> bool {
        std::fs::metadata(path)
            .map(|metadata| metadata.file_type().is_socket())
            .unwrap_or(false)
    }

    fn session_is_alive(&self, session_name: &str, socket_path: &Path) -> bool {
        if !socket_path.exists() {
            return false;
        }

        let socket_path = socket_path.to_path_buf();
        let session_name = session_name.to_string();
        let session_name_for_probe = session_name.clone();
        let (tx, rx) = std::sync::mpsc::channel();

        std::thread::spawn(move || {
            let alive = match zellij_ipc::probe_session(&socket_path) {
                Ok(alive) => alive,
                Err(error) => {
                    tracing::debug!(
                        "Failed to connect to session '{}': {}",
                        session_name_for_probe,
                        error
                    );
                    false
                }
            };

            if let Err(error) = tx.send(alive) {
                tracing::debug!("Failed to send session probe result: {}", error);
            }
        });

        match rx.recv_timeout(std::time::Duration::from_millis(500)) {
            Ok(alive) => alive,
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                tracing::warn!(
                    "Timed out waiting for ConnStatus response from session '{}'",
                    session_name
                );
                false
            }
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => false,
        }
    }

    /// 根据 Session 名称定位实际 socket 路径
    pub fn session_socket_path(&self, session_name: &str) -> anyhow::Result<PathBuf> {
        for candidate in self.candidate_socket_paths() {
            let Some(candidate_name) = candidate.file_name().and_then(|name| name.to_str()) else {
                continue;
            };

            if (candidate_name == session_name
                || zellij_utils::sessions::display_name_for_session_id(candidate_name)
                    == session_name)
                && self.session_is_alive(candidate_name, &candidate)
            {
                return Ok(candidate);
            }
        }

        anyhow::bail!("No active Zellij session named '{}'", session_name)
    }
}

/// 获取 Zellij 二进制的路径
/// 可以被 ZELLIJ_BIN_PATH 设置
/// 否则从系统的 PATH 环境变量中寻找
pub fn zellij_bin_path() -> PathBuf {
    std::env::var_os("ZELLIJ_BIN_PATH")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("zellij"))
}

/// 获取 Zellij Socket 文件夹路径
/// 可以被 ZELLIJ_SOCKET_DIR 设置
/// 否则为 zellij_utils::consts::ZELLIJ_SOCK_DIR
/// 在 Linux 上一般为 /run/user/1000/zellij/contract_version_1/
pub fn zellij_socket_dir() -> PathBuf {
    std::env::var_os("ZELLIJ_SOCKET_DIR")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| zellij_utils::consts::ZELLIJ_SOCK_DIR.clone())
}
