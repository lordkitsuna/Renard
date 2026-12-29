# Renard for Android

The first-party app for a Renard server. Plan and scope:
`docs/android/`; the server never needs this directory.

- Kotlin, Compose with Material 3, OkHttp, kotlinx.serialization,
  DataStore, Room, Navigation, Coil, Media3, WorkManager. Android 8.0 (API 26) or newer, no Google services.
- Build: JDK 17 or newer, Android SDK platform 37.2 and Build Tools
  36.0.0, `ANDROID_HOME` set. Then, in this directory:
  `./gradlew :app:assembleDebug :app:testDebugUnitTest :app:lintDebug`
- Layout (`app/src/main/kotlin/app/renard`): `data/api` is the HTTP API,
  `data` what screens use of it, `ui/<screen>` one screen with its view
  model. `AppContainer` wires them by hand.
- The API models are written by hand; `ContractTest` checks them against
  `docs/openapi.json`. Add each new endpoint there.
- Lists are made of `Card`s, whatever route they come from. `Pager` loads
  them page by page; the feed goes through the Room cache instead, which
  is dropped on a schema change and on sign-out.
- `player/Playback` is the one player, used from the main thread; screens
  observe `now`. `PlaybackService` keeps it going in the background.
  Anything that loads something to play does it in `Playback.loading`, or
  Android cuts it off when the user leaves.
  `ServerAuth` adds the session to media requests, for the server only.
- Audio only leaves the video track out, so it is not loaded; for Twitch
  `SoundOnlyPlaylists` picks the stream without a picture.
- `WatchReporter` tells the server what the player does with a YouTube
  video; the server passes on what YouTube's own page would report.
- `SettingsRepository` holds the account's preferences (the server's, with
  a local copy) and this device's own settings.
- `Queue` (in `LibraryRepository`) is the playlist a video was opened from;
  `Playback` takes the next video from it, else from the server's `upNext`.
- Watch progress goes through a table (`ProgressDao`) that is emptied when
  the server has it. It shares the feed cache's database and its fate.
- The session token is encrypted with an Android Keystore key and left
  out of backups. The app only talks `https`; debug builds also accept
  certificates the user installed, for test servers.
- From Android 17 a server on the local network needs the user's
  permission; without it connections silently time out. `LocalNetworkGuard`
  notices this, `Problem` asks.
- `linkTarget` reads YouTube and Twitch addresses, for shared links and for
  those in texts. The manifest lists the same forms.
- `Downloads` keeps videos as files, `DownloadWorker` fetches them,
  `NewsWorker` asks for new videos and streams.
- Wide screens: tabs at the side (`SignedInApp`) and a second column next
  to the player (`PlayerScreen`).
- Release builds are unsigned: `docs/android/RELEASE.md`.
- No signing key, server address or token belongs in this directory.
