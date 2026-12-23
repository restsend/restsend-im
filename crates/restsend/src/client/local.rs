//! Local (offline) read helpers for native shells such as RestSend Desktop.
//!
//! These methods only read the core-owned store. They are intentionally not
//! annotated with the UniFFI/WASM export macro, so existing generated bindings
//! stay unchanged while native Rust applications can render cached data before
//! the network answers.

use super::Client;
use crate::models::{Conversation, GetChatLogsResult};
use crate::Result;

impl Client {
    /// Cached conversations, newest first. Used at startup so restored accounts
    /// show their list before incremental sync completes.
    pub async fn list_cached_conversations(&self, limit: u32) -> Result<Vec<Conversation>> {
        let limit = if limit == 0 { 100 } else { limit };
        let result = self.store.get_conversations("", limit).await?;
        Ok(result.items)
    }

    /// Cached messages for one conversation, without touching the network.
    pub async fn list_cached_chat_logs(
        &self,
        topic_id: &str,
        limit: u32,
    ) -> Result<GetChatLogsResult> {
        let limit = if limit == 0 { 40 } else { limit };
        let (logs, has_more) = self.store.get_chat_logs(topic_id, 0, None, limit).await?;
        Ok(GetChatLogsResult::from_local_logs(logs, has_more))
    }
}
