//! The chat relay hub: many viewers share ONE upstream chat connection per
//! channel (twitch-chat-2a).
//!
//! `ChatHub` lives in the api crate (not relay: relay is the SponsorBlock and
//! DeArrow relay clients and depends on no internal crate, while the hub needs
//! `sources::connect_chat` and sits in the app state beside the `/x/` routes).
//! The first subscriber of a channel starts one task running
//! `sources::connect_chat`; later subscribers share it through a tokio
//! broadcast channel — a viewer that cannot keep up skips events and never
//! blocks the others or the upstream reader. When the last subscriber drops,
//! the task tears the channel down after a short idle grace, so a quick page
//! reload reuses the connection. Upstream failures reconnect with backoff and
//! surface to viewers as `Disconnected`/`Connected` events. The connector is
//! injectable so tests run without network.

use std::collections::{HashMap, VecDeque};
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use model::chat::{ChatEvent, ChatRoomState};
use tokio::sync::{broadcast, watch};

/// Channels with a live upstream connection at once; over the cap new
/// channels are refused (503).
pub(crate) const CHAT_MAX_CHANNELS: usize = 50;
/// Viewers per channel; over the cap new viewers are refused (503).
pub(crate) const CHAT_MAX_SUBSCRIBERS: usize = 200;
/// Broadcast buffer per channel: a viewer that falls further behind skips
/// events (and learns about it) instead of blocking anyone.
const CHAT_BROADCAST_BUFFER: usize = 512;
/// How long a channel keeps its upstream after the last viewer left; a
/// reload inside the window must not reconnect.
const CHAT_IDLE_GRACE: Duration = Duration::from_secs(30);
/// Reconnect backoff: starts here, doubles per failed attempt, capped here;
/// a connection that stayed up for the cap resets the sequence.
const CHAT_BACKOFF_START: Duration = Duration::from_secs(1);
const CHAT_BACKOFF_MAX: Duration = Duration::from_secs(30);

/// One live upstream chat connection. `next_event` yields parsed events
/// until the connection ends (`None`); the hub then reconnects.
pub trait ChatStream: Send {
    /// The next upstream event, `None` when the connection ended.
    fn next_event(&mut self) -> Pin<Box<dyn Future<Output = Option<ChatEvent>> + Send + '_>>;
}

/// One in-flight connect: resolves to the stream, or the reason it failed.
pub type ChatConnect =
    Pin<Box<dyn Future<Output = Result<Box<dyn ChatStream>, String>> + Send + 'static>>;

/// Opens upstream chat connections. Injectable: the hub unit tests and the
/// route tests inject a fake connector and never touch the network.
pub trait ChatConnector: Send + Sync + 'static {
    /// Opens the upstream for `login`; `Err(reason)` means it could not
    /// connect (the hub retries with backoff and reports `reason`).
    fn connect(&self, login: String) -> ChatConnect;
}

/// The real connector: the anonymous Twitch IRC-over-WebSocket client.
struct TwitchConnector;

impl ChatConnector for TwitchConnector {
    fn connect(&self, login: String) -> ChatConnect {
        Box::pin(async move {
            sources::connect_chat(&login)
                .await
                .map(|chat| Box::new(chat) as Box<dyn ChatStream>)
                .map_err(|error| error.to_string())
        })
    }
}

/// The YouTube connector: the anonymous live-chat poller of one video
/// (youtube-chat-2). The client is built once; when it cannot be built
/// every connect fails with that reason (and the hub backs off).
struct YoutubeConnector {
    client: Result<sources::YoutubeChatClient, String>,
}

impl ChatConnector for YoutubeConnector {
    fn connect(&self, video_id: String) -> ChatConnect {
        let client = self.client.clone();
        Box::pin(async move {
            let client = client?;
            client
                .open(&video_id)
                .await
                .map(|chat| Box::new(chat) as Box<dyn ChatStream>)
                .map_err(|error| error.to_string())
        })
    }
}

impl ChatStream for sources::YoutubeChat {
    fn next_event(&mut self) -> Pin<Box<dyn Future<Output = Option<ChatEvent>> + Send + '_>> {
        Box::pin(self.next_event())
    }
}

/// The YouTube hub key: a valid video id, unchanged.
fn youtube_key(video_id: &str) -> Option<String> {
    model::video_id::VideoId::try_new(video_id)
        .ok()
        .map(|id| id.as_str().to_owned())
}

impl ChatStream for sources::TwitchChat {
    fn next_event(&mut self) -> Pin<Box<dyn Future<Output = Option<ChatEvent>> + Send + '_>> {
        Box::pin(self.next_event())
    }
}

/// Why `ChatHub::subscribe` refused a viewer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChatError {
    /// Not a channel key: a Twitch login (see `twitch_hls::normalize_login`)
    /// or, on the YouTube hub, a video id.
    InvalidLogin,
    /// `CHAT_MAX_CHANNELS` channels already have a live upstream.
    TooManyChannels,
    /// `CHAT_MAX_SUBSCRIBERS` viewers already watch this channel.
    TooManySubscribers,
}

/// The room facts a late joiner is told on arrival: the latest `RoomState`
/// and a `Connected` event while the upstream is up. Nothing else is kept;
/// messages are not replayed.
#[derive(Default)]
struct Room {
    last_room_state: Option<ChatRoomState>,
    connected: bool,
}

/// One channel's shared upstream: the fan-out sender, the subscriber count
/// (the single source of truth, only mutated under the hub lock), and the
/// room facts for late joiners.
struct Channel {
    events: broadcast::Sender<ChatEvent>,
    subscribers: watch::Sender<usize>,
    room: Arc<Mutex<Room>>,
}

/// Fan-out hub for chat streams, held in `ApiState`. Cheap to clone.
#[derive(Clone)]
pub struct ChatHub {
    channels: Arc<Mutex<HashMap<String, Channel>>>,
    connector: Arc<dyn ChatConnector>,
    /// Validates and normalizes a channel key (a Twitch login, a YouTube
    /// video id); `None` refuses it as [`ChatError::InvalidLogin`].
    key: fn(&str) -> Option<String>,
}

impl ChatHub {
    /// The hub with the real (Twitch) connector.
    pub fn new() -> Self {
        Self::with_connector(Arc::new(TwitchConnector))
    }

    /// The hub with an injected connector (tests: a fake, no network).
    pub fn with_connector(connector: Arc<dyn ChatConnector>) -> Self {
        Self::keyed(connector, crate::twitch_hls::normalize_login)
    }

    /// The YouTube live-chat hub: one shared poller per live video.
    pub fn youtube() -> Self {
        let client = sources::YoutubeChatClient::new().map_err(|error| error.to_string());
        Self::youtube_with_connector(Arc::new(YoutubeConnector { client }))
    }

    /// The YouTube hub with an injected connector (keys are video ids).
    pub fn youtube_with_connector(connector: Arc<dyn ChatConnector>) -> Self {
        Self::keyed(connector, youtube_key)
    }

    fn keyed(connector: Arc<dyn ChatConnector>, key: fn(&str) -> Option<String>) -> Self {
        Self {
            channels: Arc::new(Mutex::new(HashMap::new())),
            connector,
            key,
        }
    }

    /// Channels (or videos) with a live or grace-period upstream right now
    /// (admin overview; test introspection).
    pub fn channel_count(&self) -> usize {
        self.lock_channels().len()
    }

    /// Watch the channel `login` (validated and lowercased with the existing
    /// rule). The first subscriber of a channel starts its upstream task.
    pub fn subscribe(&self, login: &str) -> Result<Subscription, ChatError> {
        let login = (self.key)(login).ok_or(ChatError::InvalidLogin)?;
        let mut channels = self.lock_channels();
        if let Some(channel) = channels.get(&login) {
            let count = *channel.subscribers.borrow();
            if count >= CHAT_MAX_SUBSCRIBERS {
                return Err(ChatError::TooManySubscribers);
            }
            // The task owns a Receiver, so send only fails on teardown.
            channel.subscribers.send(count + 1).ok();
            let receiver = channel.events.subscribe();
            let replay = room_replay(&channel.room);
            return Ok(Subscription {
                hub: self.clone(),
                login,
                receiver,
                replay: VecDeque::from(replay),
            });
        }
        if channels.len() >= CHAT_MAX_CHANNELS {
            return Err(ChatError::TooManyChannels);
        }
        let (events, _) = broadcast::channel(CHAT_BROADCAST_BUFFER);
        // The new viewer counts from the start; the count lives in the watch
        // and is only changed while holding the hub lock.
        let (subscribers, watcher) = watch::channel(1usize);
        let room = Arc::new(Mutex::new(Room::default()));
        // Subscribe the receiver BEFORE spawning: another runtime worker must
        // not be able to emit events before this viewer is attached.
        let receiver = events.subscribe();
        tokio::spawn(run_channel(
            login.clone(),
            Arc::clone(&self.connector),
            Arc::clone(&self.channels),
            events.clone(),
            Arc::clone(&room),
            watcher,
        ));
        channels.insert(
            login.clone(),
            Channel {
                events,
                subscribers,
                room,
            },
        );
        Ok(Subscription {
            hub: self.clone(),
            login,
            receiver,
            replay: VecDeque::new(),
        })
    }

    fn lock_channels(&self) -> std::sync::MutexGuard<'_, HashMap<String, Channel>> {
        // Never panic on poisoning: the map holds only fan-out state, and a
        // one-time recovery beats taking the whole server down (same pattern
        // as the login limiter).
        self.channels.lock().unwrap_or_else(|e| e.into_inner())
    }
}

impl Default for ChatHub {
    fn default() -> Self {
        Self::new()
    }
}

/// The replay a joining viewer sees first: latest room state, then `Connected`
/// while the upstream is up.
fn room_replay(room: &Arc<Mutex<Room>>) -> Vec<ChatEvent> {
    let room = room.lock().unwrap_or_else(|e| e.into_inner());
    let mut replay = Vec::with_capacity(2);
    if let Some(state) = room.last_room_state.clone() {
        replay.push(ChatEvent::RoomState(state));
    }
    if room.connected {
        replay.push(ChatEvent::Connected);
    }
    replay
}

/// A viewer's subscription; dropping it decrements the channel's subscriber
/// count, which lets the upstream task tear the channel down after the grace.
pub struct Subscription {
    hub: ChatHub,
    login: String,
    receiver: broadcast::Receiver<ChatEvent>,
    replay: VecDeque<ChatEvent>,
}

impl Subscription {
    /// The next event for this viewer: the replayed room facts first, then
    /// the live stream. `None` ends the stream (the channel was torn down).
    /// A viewer that lags skips and continues.
    pub async fn recv(&mut self) -> Option<ChatEvent> {
        if let Some(event) = self.replay.pop_front() {
            return Some(event);
        }
        loop {
            match self.receiver.recv().await {
                Ok(event) => return Some(event),
                // Skipped while this viewer was slow: just continue.
                Err(broadcast::error::RecvError::Lagged(_)) => continue,
                Err(broadcast::error::RecvError::Closed) => return None,
            }
        }
    }
}

impl Drop for Subscription {
    fn drop(&mut self) {
        let channels = self.hub.lock_channels();
        if let Some(channel) = channels.get(&self.login) {
            let count = channel.subscribers.borrow().saturating_sub(1);
            channel.subscribers.send(count).ok();
        }
    }
}

/// `true` when the channel has been unwatched (subscriber count 0) for
/// `CHAT_IDLE_GRACE` straight through, or the hub dropped the watch;
/// `false` immediately when a subscriber is present. Any change re-arms
/// the grace window.
async fn unwatched_for_grace(subscribers: &mut watch::Receiver<usize>) -> bool {
    loop {
        if *subscribers.borrow_and_update() > 0 {
            return false;
        }
        tokio::select! {
            changed = subscribers.changed() => {
                if changed.is_err() {
                    return true;
                }
                // Re-check the count: up means watched, 0 re-arms the grace.
            }
            () = tokio::time::sleep(CHAT_IDLE_GRACE) => return true,
        }
    }
}

/// `tokio::select!` arm version: parks while the channel is watched and only
/// resolves `true` once everyone has been gone for the whole grace (or the
/// watch dropped).
async fn unwatched_for_grace_while_live(subscribers: &mut watch::Receiver<usize>) -> bool {
    loop {
        if *subscribers.borrow_and_update() == 0 {
            if unwatched_for_grace(subscribers).await {
                return true;
            }
        } else if subscribers.changed().await.is_err() {
            return true;
        }
    }
}

/// Removes the channel from the hub unless a viewer came back meanwhile.
/// `true` = the entry is gone (the task may exit).
fn remove_if_unwatched(channels: &Mutex<HashMap<String, Channel>>, login: &str) -> bool {
    let mut channels = channels.lock().unwrap_or_else(|e| e.into_inner());
    match channels.get(login) {
        Some(channel) if *channel.subscribers.borrow() == 0 => {
            channels.remove(login);
            true
        }
        // Still watched (a viewer returned) or already gone (someone else's
        // teardown won): either way this task must not keep the entry.
        Some(_) => false,
        None => true,
    }
}

/// The per-channel task: connect, fan events out, reconnect with backoff,
/// and exit (tearing the channel down) once it stays unwatched.
async fn run_channel(
    login: String,
    connector: Arc<dyn ChatConnector>,
    channels: Arc<Mutex<HashMap<String, Channel>>>,
    events: broadcast::Sender<ChatEvent>,
    room: Arc<Mutex<Room>>,
    mut subscribers: watch::Receiver<usize>,
) {
    let mut backoff = CHAT_BACKOFF_START;
    loop {
        // Only connect for watchers; give the channel up after the grace.
        loop {
            if !unwatched_for_grace(&mut subscribers).await {
                break;
            }
            if remove_if_unwatched(&channels, &login) {
                return;
            }
        }
        let started = tokio::time::Instant::now();
        match connector.connect(login.clone()).await {
            Ok(mut stream) => {
                // The upstream is live: tell viewers before the first event.
                remember_and_send(&room, &events, ChatEvent::Connected);
                loop {
                    tokio::select! {
                        event = stream.next_event() => {
                            let Some(event) = event else {
                                // Upstream ended without saying why: tell viewers.
                                remember_and_send(
                                    &room,
                                    &events,
                                    ChatEvent::Disconnected {
                                        reason: "upstream connection ended".to_owned(),
                                    },
                                );
                                break;
                            };
                            let ended = matches!(event, ChatEvent::Disconnected { .. });
                            remember_and_send(&room, &events, event);
                            if ended {
                                break;
                            }
                        }
                        // Cheap while watched; only fires once everyone left.
                        gone = unwatched_for_grace_while_live(&mut subscribers) => {
                            if gone && remove_if_unwatched(&channels, &login) {
                                return;
                            }
                        }
                    }
                }
                drop(stream); // aborts the source reader task
                remember_room(&room, false);
                if started.elapsed() >= CHAT_BACKOFF_MAX {
                    backoff = CHAT_BACKOFF_START; // a stable run resets the backoff
                }
            }
            Err(reason) => {
                remember_room(&room, false);
                events.send(ChatEvent::Disconnected { reason }).ok();
            }
        }
        // Back off before the next attempt; teardown still happens while we
        // sleep once the grace (longer than the cap) has passed.
        tokio::select! {
            gone = unwatched_for_grace_while_live(&mut subscribers) => {
                if gone && remove_if_unwatched(&channels, &login) {
                    return;
                }
            }
            () = tokio::time::sleep(backoff) => {}
        }
        backoff = (backoff * 2).min(CHAT_BACKOFF_MAX);
    }
}

/// Store the room facts this event carries, then fan it out. A `Connected`
/// on a successful connect is the hub's own; `Disconnected` comes either
/// from the source or from a failed connect attempt.
fn remember_and_send(
    room: &Arc<Mutex<Room>>,
    events: &broadcast::Sender<ChatEvent>,
    event: ChatEvent,
) {
    match &event {
        ChatEvent::RoomState(state) => {
            let mut room = room.lock().unwrap_or_else(|e| e.into_inner());
            let base = room
                .last_room_state
                .get_or_insert_with(ChatRoomState::default);
            merge_room_state(base, state);
        }
        ChatEvent::Connected => remember_room(room, true),
        ChatEvent::Disconnected { .. } => remember_room(room, false),
        _ => {}
    }
    // No viewers attached right now is normal (grace window): ignore Err.
    events.send(event).ok();
}

/// Merge the changed flags of `other` into this room state (0 means off, so
/// a flag of `Some(0)` turns the mode off; unset flags keep their value).
fn merge_room_state(base: &mut ChatRoomState, other: &ChatRoomState) {
    let ChatRoomState {
        slow_seconds,
        followers_only_minutes,
        emote_only,
        subs_only,
    } = other;
    if slow_seconds.is_some() {
        base.slow_seconds = *slow_seconds;
    }
    if followers_only_minutes.is_some() {
        base.followers_only_minutes = *followers_only_minutes;
    }
    if emote_only.is_some() {
        base.emote_only = *emote_only;
    }
    if subs_only.is_some() {
        base.subs_only = *subs_only;
    }
}

fn remember_room(room: &Arc<Mutex<Room>>, connected: bool) {
    room.lock().unwrap_or_else(|e| e.into_inner()).connected = connected;
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use tokio::sync::mpsc::UnboundedSender;

    /// A fake upstream: events pushed by the test until its sender is dropped
    /// (then `next_event` yields `None` and the hub reconnects).
    struct FakeStream {
        events: tokio::sync::mpsc::UnboundedReceiver<ChatEvent>,
    }

    impl ChatStream for FakeStream {
        fn next_event(&mut self) -> Pin<Box<dyn Future<Output = Option<ChatEvent>> + Send + '_>> {
            Box::pin(self.events.recv())
        }
    }

    #[derive(Default)]
    struct FakeConnector {
        connects: AtomicUsize,
        fail_first: usize,
        senders: Mutex<Vec<UnboundedSender<ChatEvent>>>,
    }

    impl FakeConnector {
        /// The send-side of the `i`-th successful connection (0-based),
        /// waiting briefly until the hub has opened it.
        async fn sender(&self, i: usize) -> UnboundedSender<ChatEvent> {
            loop {
                {
                    let senders = self.senders.lock().unwrap();
                    if let Some(sender) = senders.get(i) {
                        return sender.clone();
                    }
                }
                tokio::task::yield_now().await;
            }
        }

        /// Ends the `i`-th connection: the fake stream yields `None`.
        fn close(&self, i: usize) {
            self.senders.lock().unwrap().remove(i);
        }
    }

    impl ChatConnector for FakeConnector {
        fn connect(&self, _login: String) -> ChatConnect {
            // Everything touching `self` happens before the boxed future.
            let attempt = self.connects.fetch_add(1, Ordering::SeqCst);
            if attempt < self.fail_first {
                return Box::pin(async { Err("fake connect failed".to_owned()) });
            }
            let (sender, events) = tokio::sync::mpsc::unbounded_channel();
            self.senders.lock().unwrap().push(sender);
            Box::pin(async { Ok(Box::new(FakeStream { events }) as Box<dyn ChatStream>) })
        }
    }

    /// A distinct, comparable event per index.
    fn marker(index: usize) -> ChatEvent {
        ChatEvent::RoomState(ChatRoomState {
            slow_seconds: Some(index as u64),
            ..ChatRoomState::default()
        })
    }

    fn fake_hub() -> (ChatHub, Arc<FakeConnector>) {
        let connector = Arc::new(FakeConnector::default());
        let shared: Arc<dyn ChatConnector> = connector.clone();
        (ChatHub::with_connector(shared), connector)
    }

    #[tokio::test]
    async fn one_upstream_serves_all_viewers_in_order() {
        let (hub, connector) = fake_hub();
        let mut viewers = vec![
            hub.subscribe("Channel_A").expect("valid login"),
            hub.subscribe("channel_a").expect("login is lowercased"),
            hub.subscribe("channel_a").expect("second subscriber"),
        ];
        let upstream = connector.sender(0).await;
        assert_eq!(connector.connects.load(Ordering::SeqCst), 1, "one upstream");
        // The hub announces the live connection before any upstream event.
        for viewer in &mut viewers {
            assert_eq!(viewer.recv().await, Some(ChatEvent::Connected));
        }
        for index in 0..3 {
            upstream.send(marker(index)).expect("fake stream alive");
        }
        for viewer in &mut viewers {
            for index in 0..3 {
                assert_eq!(viewer.recv().await, Some(marker(index)), "viewer order");
            }
        }
    }

    #[tokio::test]
    async fn lagging_viewer_skips_and_never_blocks() {
        let (hub, connector) = fake_hub();
        let mut fast = hub.subscribe("fastchan").expect("valid login");
        let mut slow = hub.subscribe("fastchan").expect("second viewer");
        let upstream = connector.sender(0).await;
        assert_eq!(fast.recv().await, Some(ChatEvent::Connected));
        assert_eq!(slow.recv().await, Some(ChatEvent::Connected));
        let drain = tokio::spawn(async move {
            let mut got = 0usize;
            while got < 600 {
                if fast.recv().await.is_none() {
                    break;
                }
                got += 1;
            }
            got
        });
        for index in 0..600 {
            upstream.send(marker(index)).expect("fake stream alive");
            // Yield so the fast viewer keeps up on this (single-threaded)
            // runtime; the slow one never drains and lags behind.
            if index % 50 == 49 {
                tokio::task::yield_now().await;
            }
        }
        assert_eq!(
            drain.await.expect("drain task runs"),
            600,
            "fast viewer sees all"
        );
        // The lagging viewer skipped ahead but keeps receiving.
        assert!(
            slow.recv().await.is_some(),
            "slow viewer continues after lag"
        );
    }

    #[tokio::test(start_paused = true)]
    async fn last_viewer_leaving_tears_the_channel_down_after_grace() {
        let (hub, connector) = fake_hub();
        let viewer = hub.subscribe("chan").expect("valid login");
        connector.sender(0).await;
        assert_eq!(
            connector.connects.load(Ordering::SeqCst),
            1,
            "upstream started"
        );

        drop(viewer);
        // Let the channel task observe the drop and start its grace timer.
        tokio::task::yield_now().await;
        tokio::time::advance(CHAT_IDLE_GRACE - Duration::from_secs(1)).await;
        tokio::task::yield_now().await;
        assert_eq!(hub.channel_count(), 1, "grace keeps the upstream up");

        // A quick reload reuses the same channel and upstream.
        let mut reloaded = hub.subscribe("chan").expect("valid login");
        assert_eq!(hub.channel_count(), 1, "reloaded into the same channel");
        assert_eq!(reloaded.recv().await, Some(ChatEvent::Connected), "replay");
        drop(reloaded);
        tokio::task::yield_now().await;

        tokio::time::advance(CHAT_IDLE_GRACE + Duration::from_secs(1)).await;
        tokio::task::yield_now().await;
        assert_eq!(hub.channel_count(), 0, "idle grace tears the channel down");
        assert_eq!(
            connector.connects.load(Ordering::SeqCst),
            1,
            "no reconnect on teardown"
        );
    }

    #[tokio::test(start_paused = true)]
    async fn reconnect_backoff_then_reset_after_stable_connection() {
        let (hub, connector) = fake_hub();
        let mut viewer = hub.subscribe("chan").expect("valid login");
        assert_eq!(
            viewer.recv().await,
            Some(ChatEvent::Connected),
            "first connect"
        );

        // Upstream ends: viewers see Disconnected, then a Connected after the
        // 1 s backoff.
        connector.close(0);
        assert_eq!(
            viewer.recv().await,
            Some(ChatEvent::Disconnected {
                reason: "upstream connection ended".to_owned()
            }),
            "end of stream is reported"
        );
        tokio::time::advance(Duration::from_millis(900)).await;
        tokio::task::yield_now().await;
        assert_eq!(
            connector.connects.load(Ordering::SeqCst),
            1,
            "still backing off"
        );
        tokio::time::advance(Duration::from_millis(200)).await;
        tokio::task::yield_now().await;
        assert_eq!(
            connector.connects.load(Ordering::SeqCst),
            2,
            "reconnected after 1 s"
        );
        assert_eq!(
            viewer.recv().await,
            Some(ChatEvent::Connected),
            "back online"
        );

        // Next backoff step is 2 s.
        connector.close(0);
        assert!(viewer.recv().await.is_some(), "disconnected again");
        tokio::time::advance(Duration::from_millis(1900)).await;
        tokio::task::yield_now().await;
        assert_eq!(
            connector.connects.load(Ordering::SeqCst),
            2,
            "backoff doubled to 2 s"
        );
        tokio::time::advance(Duration::from_millis(200)).await;
        tokio::task::yield_now().await;
        assert_eq!(
            connector.connects.load(Ordering::SeqCst),
            3,
            "third connection"
        );
        assert!(viewer.recv().await.is_some(), "back online again");

        // A stable 30 s run resets the backoff: the next reconnect waits 1 s.
        tokio::time::advance(CHAT_BACKOFF_MAX).await;
        tokio::task::yield_now().await;
        connector.close(0);
        assert!(
            viewer.recv().await.is_some(),
            "disconnected after a stable run"
        );
        tokio::time::advance(Duration::from_millis(1200)).await;
        tokio::task::yield_now().await;
        assert_eq!(
            connector.connects.load(Ordering::SeqCst),
            4,
            "backoff reset to 1 s"
        );
    }

    #[tokio::test]
    async fn failed_connect_reports_disconnected_then_retries() {
        let connector = Arc::new(FakeConnector {
            fail_first: 1,
            ..FakeConnector::default()
        });
        let shared: Arc<dyn ChatConnector> = connector.clone();
        let hub = ChatHub::with_connector(shared);
        let mut viewer = hub.subscribe("chan").expect("valid login");
        assert_eq!(
            viewer.recv().await,
            Some(ChatEvent::Disconnected {
                reason: "fake connect failed".to_owned()
            }),
            "connect failure is reported"
        );
        // The retry succeeds after the 1 s backoff (test waits for the sender).
        let upstream = connector.sender(0).await;
        assert_eq!(connector.connects.load(Ordering::SeqCst), 2, "retried");
        assert_eq!(
            viewer.recv().await,
            Some(ChatEvent::Connected),
            "connected on retry"
        );
        upstream.send(marker(7)).expect("fake stream alive");
        assert_eq!(
            viewer.recv().await,
            Some(marker(7)),
            "events flow after retry"
        );
    }

    #[tokio::test]
    async fn late_viewer_receives_room_state_and_connected() {
        let (hub, connector) = fake_hub();
        let mut early = hub.subscribe("chan").expect("valid login");
        let upstream = connector.sender(0).await;
        assert_eq!(early.recv().await, Some(ChatEvent::Connected));
        let state = ChatRoomState {
            slow_seconds: Some(30),
            emote_only: Some(true),
            ..ChatRoomState::default()
        };
        upstream
            .send(ChatEvent::RoomState(state.clone()))
            .expect("fake stream alive");
        assert_eq!(
            early.recv().await,
            Some(ChatEvent::RoomState(state.clone()))
        );

        // The joiner first gets the latest room facts, then the live events.
        let mut late = hub.subscribe("chan").expect("valid login");
        assert_eq!(late.recv().await, Some(ChatEvent::RoomState(state)));
        assert_eq!(late.recv().await, Some(ChatEvent::Connected));
        upstream.send(marker(9)).expect("fake stream alive");
        assert_eq!(late.recv().await, Some(marker(9)));
    }

    #[tokio::test]
    async fn channel_cap_refuses_new_channels() {
        let (hub, _connector) = fake_hub();
        let mut viewers = Vec::new();
        for index in 0..CHAT_MAX_CHANNELS {
            viewers.push(
                hub.subscribe(&format!("chan{index}"))
                    .expect("under the cap"),
            );
        }
        assert!(
            matches!(
                hub.subscribe("chanoverflow"),
                Err(ChatError::TooManyChannels)
            ),
            "over the channel cap"
        );
        // Dropping the last viewer does not free a slot until the grace ends.
        viewers.pop();
        assert!(
            hub.subscribe("chanoverflow").is_err(),
            "slot frees only after the grace"
        );
    }

    #[tokio::test]
    async fn subscriber_cap_refuses_extra_viewers() {
        let (hub, _connector) = fake_hub();
        let mut viewers = Vec::new();
        for _ in 0..CHAT_MAX_SUBSCRIBERS {
            viewers.push(hub.subscribe("busychan").expect("under the cap"));
        }
        assert!(
            matches!(
                hub.subscribe("busychan"),
                Err(ChatError::TooManySubscribers)
            ),
            "over the subscriber cap"
        );
        viewers.pop();
        assert!(
            hub.subscribe("busychan").is_ok(),
            "dropping one frees a slot"
        );
    }

    #[tokio::test]
    async fn invalid_logins_are_refused() {
        let (hub, _connector) = fake_hub();
        for bad in ["", "has space", "UPPER-CASE", &"x".repeat(26), "héllo"] {
            assert!(
                matches!(hub.subscribe(bad), Err(ChatError::InvalidLogin)),
                "rejects {bad:?}"
            );
        }
        assert!(
            hub.subscribe("justinfan123").is_ok(),
            "plain login accepted"
        );
    }
}
