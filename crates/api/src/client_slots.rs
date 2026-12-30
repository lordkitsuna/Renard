//! Per-client concurrency caps (decisions-d): how many long-running
//! things (a download, a chat stream) one client may hold at once. A
//! client is a string key the caller builds: a signed-in user's id, or a
//! guest's address bucket (`login_limit::addr_key`, an IPv6 client as its
//! /64). A slot is held by a [`ClientSlot`] guard and given back when the
//! guard drops, so a cut connection frees it with the response body.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

/// Downloads one client address may run at once (`/x/download/...`).
pub const DOWNLOADS_PER_CLIENT: usize = 1;
/// Chat streams (Twitch and YouTube together) one user, or one guest
/// address, may hold open at once (`/x/chat/...`).
pub const CHAT_STREAMS_PER_CLIENT: usize = 4;

/// The per-client caps the API handlers enforce, held in `ApiState`.
#[derive(Debug, Clone)]
pub struct ClientCaps {
    /// Running downloads, keyed by client address.
    pub downloads: ClientSlots,
    /// Open chat streams, keyed by user or guest address.
    pub chat: ClientSlots,
}

impl Default for ClientCaps {
    fn default() -> Self {
        Self {
            downloads: ClientSlots::new(DOWNLOADS_PER_CLIENT),
            chat: ClientSlots::new(CHAT_STREAMS_PER_CLIENT),
        }
    }
}

/// The slots of every client for one kind of work, cheap to clone.
#[derive(Debug, Clone)]
pub struct ClientSlots {
    per_client: usize,
    held: Arc<Mutex<HashMap<String, usize>>>,
}

impl ClientSlots {
    /// Slots allowing `per_client` held at once per client key.
    #[must_use]
    pub fn new(per_client: usize) -> Self {
        Self {
            per_client,
            held: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    /// One slot for `client`, or `None` when it already holds
    /// `per_client` of them.
    #[must_use]
    pub fn try_acquire(&self, client: &str) -> Option<ClientSlot> {
        let mut held = self.held.lock().unwrap_or_else(|e| e.into_inner());
        let count = held.entry(client.to_owned()).or_insert(0);
        if *count >= self.per_client {
            return None;
        }
        *count += 1;
        Some(ClientSlot {
            client: client.to_owned(),
            held: Arc::clone(&self.held),
        })
    }

    /// The slots `client` holds right now (for the unit tests).
    #[cfg(test)]
    pub(crate) fn held_by(&self, client: &str) -> usize {
        let held = self.held.lock().unwrap_or_else(|e| e.into_inner());
        held.get(client).copied().unwrap_or(0)
    }

    /// The number of clients holding a slot (for the unit tests).
    #[cfg(test)]
    pub(crate) fn clients(&self) -> usize {
        let held = self.held.lock().unwrap_or_else(|e| e.into_inner());
        held.len()
    }
}

/// One held slot; dropping it gives the slot back (and forgets a client
/// that holds none any more, so the map only holds active clients).
#[derive(Debug)]
pub struct ClientSlot {
    client: String,
    held: Arc<Mutex<HashMap<String, usize>>>,
}

impl Drop for ClientSlot {
    fn drop(&mut self) {
        let mut held = self.held.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(count) = held.get_mut(&self.client) {
            *count = count.saturating_sub(1);
            if *count == 0 {
                held.remove(&self.client);
            }
        }
    }
}

#[cfg(test)]
#[path = "client_slots_tests.rs"]
mod tests;
