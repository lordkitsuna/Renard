# Inventory: channel (rustypipe 0.11.4)
rustypipe 0.11.4 from the cargo registry (`~/.cargo/registry/src/*/rustypipe-0.11.4/`); file:line below are relative to that root. RustyPipeQuery methods, all in src/client/channel.rs:
- `pub async fn channel_videos<S: AsRef<str> + Debug>(&self, channel_id: S) -> Result<Channel<Paginator<VideoItem>>, Error>` — src/client/channel.rs:83
- `pub async fn channel_videos_order<S: AsRef<str> + Debug>(&self, channel_id: S, order: ChannelOrder) -> Result<Paginator<VideoItem>, Error>` — src/client/channel.rs:95
- `pub async fn channel_videos_tab<S: AsRef<str> + Debug>(&self, channel_id: S, tab: ChannelVideoTab) -> Result<Channel<Paginator<VideoItem>>, Error>` — src/client/channel.rs:106
- `pub async fn channel_videos_tab_order<S: AsRef<str> + Debug>(&self, channel_id: S, tab: ChannelVideoTab, order: ChannelOrder) -> Result<Paginator<VideoItem>, Error>` — src/client/channel.rs:119
- `pub async fn channel_search<S: AsRef<str> + Debug, S2: AsRef<str> + Debug>(&self, channel_id: S, query: S2) -> Result<Channel<Paginator<VideoItem>>, Error>` — src/client/channel.rs:135
- `pub async fn channel_playlists<S: AsRef<str> + Debug>(&self, channel_id: S) -> Result<Channel<Paginator<PlaylistItem>>, Error>` — src/client/channel.rs:151
- `pub async fn channel_info<S: AsRef<str> + Debug>(&self, channel_id: S) -> Result<ChannelInfo, Error>` — src/client/channel.rs:174
- `pub async fn resolve_url<S: AsRef<str> + Debug>(self, url: S, resolve_albums: bool) -> Result<UrlTarget, Error>` — src/client/url_resolver.rs:61
- `pub async fn resolve_string<S: AsRef<str> + Debug>(self, s: S, resolve_albums: bool) -> Result<UrlTarget, Error>` — src/client/url_resolver.rs:239 (resolves channel name, legacy user name or @handle to UrlTarget::Channel; resolve_albums UNVERIFIED)
- `pub enum ChannelVideoTab { Videos, Shorts, Live }` (derives UNVERIFIED) — src/param/mod.rs:17-24
- `#[non_exhaustive] pub struct Channel<T>` — src/model/mod.rs:800-826; derives Debug, Clone, Serialize, Deserialize, PartialEq, Eq (src/model/mod.rs:799); fields: id: String, name: String, handle: Option<String>, subscriber_count: Option<u64>, video_count: Option<u64>, avatar: Vec<Thumbnail>, verification: Verification, description: String, tags: Vec<String>, banner: Vec<Thumbnail>, has_shorts: bool, has_live: bool, visitor_data: Option<String>, content: T
- `#[non_exhaustive] pub struct ChannelInfo` — src/model/mod.rs:837-854 (derive line UNVERIFIED past 854); derives Debug, Clone, Serialize, Deserialize, PartialEq, Eq (src/model/mod.rs:836); fields: id: String, url: String, description: String, subscriber_count: Option<u64>, video_count: Option<u64>, create_date: Option<Date>, view_count: Option<u64>, country: Option<Country>, links: Vec<(String, String)>
- GET /channel/{id} and GET /user/{name}: Channel { id, name, avatarUrl, bannerUrl, description, nextpage, subscriberCount (i64), verified (bool), relatedStreams (first page of the Videos tab, content items), tabs: [ { name, data } ] } — tabs exclude Videos; data is an opaque string the client sends back.
- GET /nextpage/channel/{id}?nextpage= → { nextpage, relatedStreams } (more Videos-tab items); empty nextpage → 400 "nextpage is a required parameter".
- GET /channels/tabs?data=&nextpage= (nextpage optional) → { nextpage, content: [content items] }; empty data → 400 "data is a required parameter".
- Tab names LibreTube knows: shorts, livestreams, playlists, albums, podcasts, courses. Ours: whichever of shorts, livestreams, playlists rustypipe supports.
- Our tab `data` = serde_json of { channelId, tab } (our own format, opaque to clients).
