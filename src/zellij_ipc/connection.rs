use std::path::Path;

use anyhow::{Context, Result};
use zellij_utils::{
    consts::ipc_connect,
    ipc::{ClientToServerMsg, IpcReceiverWithContext, IpcSenderWithContext, ServerToClientMsg},
};

use super::{
    attach_client_request, client_exited_request, conn_status_request, is_connected_message,
};

pub struct ZellijIpcConnection {
    sender: IpcSenderWithContext<ClientToServerMsg>,
    receiver: IpcReceiverWithContext<ServerToClientMsg>,
}

impl ZellijIpcConnection {
    pub fn connect(path: &Path) -> Result<Self> {
        let stream = ipc_connect(path).with_context(|| {
            format!("Failed to connect to Zellij IPC socket {}", path.display())
        })?;
        let sender = IpcSenderWithContext::<ClientToServerMsg>::new(stream);
        let receiver = sender.get_receiver();

        Ok(Self { sender, receiver })
    }

    pub fn send_client_msg(&mut self, msg: ClientToServerMsg) -> Result<()> {
        self.sender.send_client_msg(msg)
    }

    pub fn recv_server_msg(&mut self) -> Result<ServerToClientMsg> {
        self.receiver
            .recv_server_msg()
            .map(|(msg, _context)| msg)
            .ok_or_else(|| anyhow::anyhow!("Connection closed before receiving server message"))
    }
}

pub fn probe_session(path: &Path) -> Result<bool> {
    let mut conn = ZellijIpcConnection::connect(path)?;
    conn.send_client_msg(conn_status_request())?;
    let msg = conn.recv_server_msg()?;
    let _ = conn.send_client_msg(client_exited_request());
    Ok(is_connected_message(&msg))
}

/// Wait until the session has finished initializing.
///
/// `Action` messages sent before the session is ready are dropped by Zellij;
/// an `AttachClient` handshake is the protocol's readiness barrier.
pub fn wait_for_session_ready(path: &Path) -> Result<()> {
    let mut conn = ZellijIpcConnection::connect(path)?;
    conn.send_client_msg(attach_client_request(std::env::current_dir().ok(), None)?)?;
    loop {
        match conn.recv_server_msg()? {
            ServerToClientMsg::UnblockInputThread | ServerToClientMsg::Exit { .. } => break,
            _ => {}
        }
    }
    let _ = conn.send_client_msg(client_exited_request());
    Ok(())
}
