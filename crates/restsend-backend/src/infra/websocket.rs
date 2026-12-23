use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use tokio::sync::{mpsc, RwLock};

#[derive(Clone, Debug)]
pub enum SessionSender {
    Unbounded(mpsc::UnboundedSender<String>),
    Bounded(mpsc::Sender<String>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SendOutcome {
    Sent,
    Closed,
    Backpressure,
}

impl SessionSender {
    pub fn try_send(&self, payload: String) -> SendOutcome {
        match self {
            SessionSender::Unbounded(sender) => sender
                .send(payload)
                .map(|_| SendOutcome::Sent)
                .unwrap_or(SendOutcome::Closed),
            SessionSender::Bounded(sender) => match sender.try_send(payload) {
                Ok(_) => SendOutcome::Sent,
                Err(tokio::sync::mpsc::error::TrySendError::Full(_)) => SendOutcome::Backpressure,
                Err(tokio::sync::mpsc::error::TrySendError::Closed(_)) => SendOutcome::Closed,
            },
        }
    }
}

#[derive(Clone, Debug)]
pub struct WsSession {
    pub id: u64,
    pub device: String,
    pub sender: SessionSender,
}

#[derive(Clone, Default)]
pub struct WsHub {
    peers: Arc<RwLock<HashMap<String, Vec<WsSession>>>>,
    next_id: Arc<AtomicU64>,
}

impl WsHub {
    /// Register a session and return its unique id. A new connection for the
    /// same user+device replaces the old entry so stale sockets cannot keep
    /// receiving duplicates or remove the replacement when they finish.
    pub async fn register(&self, user_id: &str, device: &str, sender: SessionSender) -> u64 {
        let id = self
            .next_id
            .fetch_add(1, Ordering::Relaxed)
            .wrapping_add(1)
            .max(1);
        let mut peers = self.peers.write().await;
        let sessions = peers.entry(user_id.to_string()).or_default();
        sessions.retain(|session| session.device != device);
        sessions.push(WsSession {
            id,
            device: device.to_string(),
            sender,
        });
        id
    }

    pub async fn unregister_session(&self, user_id: &str, session_id: u64) {
        let mut peers = self.peers.write().await;
        if let Some(clients) = peers.get_mut(user_id) {
            clients.retain(|session| session.id != session_id);
            if clients.is_empty() {
                peers.remove(user_id);
            }
        }
    }

    pub async fn unregister(&self, user_id: &str, device: &str) {
        let mut peers = self.peers.write().await;
        if let Some(clients) = peers.get_mut(user_id) {
            clients.retain(|session| session.device != device);
            if clients.is_empty() {
                peers.remove(user_id);
            }
        }
    }

    pub async fn broadcast_to_user(
        &self,
        user_id: &str,
        payload: &str,
        drop_on_backpressure: bool,
    ) {
        let mut to_remove = Vec::new();
        {
            let peers = self.peers.read().await;
            if let Some(clients) = peers.get(user_id) {
                for session in clients {
                    let outcome = session.sender.try_send(payload.to_string());
                    match outcome {
                        SendOutcome::Sent => {}
                        SendOutcome::Closed => {
                            tracing::warn!(
                                user_id = %user_id,
                                device = %session.device,
                                "ws session removed: channel closed"
                            );
                            to_remove.push(session.id);
                        }
                        SendOutcome::Backpressure if drop_on_backpressure => {
                            tracing::warn!(
                                user_id = %user_id,
                                device = %session.device,
                                payload_len = payload.len(),
                                "ws session removed: backpressure"
                            );
                            to_remove.push(session.id);
                        }
                        SendOutcome::Backpressure => {
                            // Payload silently dropped on a full client queue; this
                            // is the transient cause of "conversation list stale
                            // until next sync", so leave a trace for diagnosis.
                            tracing::warn!(
                                user_id = %user_id,
                                device = %session.device,
                                payload_len = payload.len(),
                                "ws payload dropped: client queue full"
                            );
                        }
                    }
                }
            }
        }
        for id in to_remove {
            self.unregister_session(user_id, id).await;
        }
    }

    pub async fn send_to_device(
        &self,
        user_id: &str,
        device: &str,
        payload: &str,
        drop_on_backpressure: bool,
    ) {
        let mut remove_target = None;
        {
            let peers = self.peers.read().await;
            if let Some(clients) = peers.get(user_id) {
                if let Some(session) = clients.iter().rev().find(|s| s.device == device) {
                    let outcome = session.sender.try_send(payload.to_string());
                    let remove = matches!(outcome, SendOutcome::Closed)
                        || (drop_on_backpressure && matches!(outcome, SendOutcome::Backpressure));
                    if remove {
                        let reason = match outcome {
                            SendOutcome::Closed => "channel closed",
                            SendOutcome::Backpressure => "backpressure",
                            SendOutcome::Sent => "sent",
                        };
                        tracing::warn!(
                            user_id = %user_id,
                            device = %device,
                            payload_len = payload.len(),
                            reason,
                            "ws session removed"
                        );
                        remove_target = Some(session.id);
                    }
                }
            }
        }
        if let Some(id) = remove_target {
            self.unregister_session(user_id, id).await;
        }
    }

    /// Broadcast to every session of `user_id` except `except_device`
    /// (multi-device sync of own state, e.g. read markers).
    pub async fn broadcast_except_device(
        &self,
        user_id: &str,
        except_device: &str,
        payload: &str,
        drop_on_backpressure: bool,
    ) {
        let mut to_remove = Vec::new();
        {
            let peers = self.peers.read().await;
            if let Some(clients) = peers.get(user_id) {
                for session in clients {
                    if session.device == except_device {
                        continue;
                    }
                    let outcome = session.sender.try_send(payload.to_string());
                    match outcome {
                        SendOutcome::Sent => {}
                        SendOutcome::Closed => {
                            to_remove.push(session.id);
                        }
                        SendOutcome::Backpressure if drop_on_backpressure => {
                            to_remove.push(session.id);
                        }
                        SendOutcome::Backpressure => {
                            // Payload silently dropped on a full client queue; this
                            // is the transient cause of "conversation list stale
                            // until next sync", so leave a trace for diagnosis.
                            tracing::warn!(
                                user_id = %user_id,
                                device = %session.device,
                                payload_len = payload.len(),
                                "ws payload dropped: client queue full"
                            );
                        }
                    }
                }
            }
        }
        for id in to_remove {
            self.unregister_session(user_id, id).await;
        }
    }

    pub async fn is_online(&self, user_id: &str) -> bool {
        let peers = self.peers.read().await;
        peers.get(user_id).is_some_and(|items| !items.is_empty())
    }

    pub async fn total_sessions(&self) -> usize {
        let peers = self.peers.read().await;
        peers.values().map(Vec::len).sum()
    }

    pub async fn total_users(&self) -> usize {
        let peers = self.peers.read().await;
        peers
            .iter()
            .filter(|(_, sessions)| !sessions.is_empty())
            .count()
    }

    pub async fn all_user_ids(&self) -> Vec<String> {
        let peers = self.peers.read().await;
        let mut out = HashSet::new();
        for (user_id, sessions) in peers.iter() {
            if !sessions.is_empty() {
                out.insert(user_id.clone());
            }
        }
        out.into_iter().collect()
    }

    pub async fn list_devices(&self, user_id: &str) -> Vec<String> {
        let peers = self.peers.read().await;
        peers
            .get(user_id)
            .map(|sessions| sessions.iter().map(|v| v.device.clone()).collect())
            .unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn collect(rx: &mut mpsc::UnboundedReceiver<String>) -> Option<String> {
        tokio::time::timeout(std::time::Duration::from_millis(100), rx.recv())
            .await
            .ok()
            .flatten()
    }

    #[tokio::test]
    async fn reconnect_same_device_replaces_old_session_without_old_guard_removing_new() {
        let hub = WsHub::default();
        let (tx_old, mut rx_old) = mpsc::unbounded_channel();
        let (tx_new, mut rx_new) = mpsc::unbounded_channel();
        let old_id = hub
            .register("alice", "web", SessionSender::Unbounded(tx_old))
            .await;
        let new_id = hub
            .register("alice", "web", SessionSender::Unbounded(tx_new))
            .await;
        assert_ne!(old_id, new_id);
        assert_eq!(hub.total_sessions().await, 1);
        // Old sender was displaced when the reconnect arrived.
        assert!(collect(&mut rx_old).await.is_none());

        hub.broadcast_to_user("alice", "new payload", true).await;
        assert_eq!(collect(&mut rx_new).await.as_deref(), Some("new payload"));

        // Late cleanup of the old connection must not remove the new one.
        hub.unregister_session("alice", old_id).await;
        assert_eq!(hub.total_sessions().await, 1);
        hub.unregister_session("alice", new_id).await;
        assert_eq!(hub.total_sessions().await, 0);
    }

    #[tokio::test]
    async fn broadcast_removes_closed_sessions() {
        let hub = WsHub::default();
        let (tx, rx) = mpsc::unbounded_channel();
        hub.register("bob", "dev", SessionSender::Unbounded(tx))
            .await;
        drop(rx);
        hub.broadcast_to_user("bob", "payload", true).await;
        assert_eq!(hub.total_sessions().await, 0);
    }
}
