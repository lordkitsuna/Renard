# Renard

A small self-hosted server for watching YouTube and Twitch in a better
player, without ads, and for keeping up with new videos and live streams.
Made for a household.

- **Web interface:** search, watch (quality and subtitle choice,
  SponsorBlock skipping, chapters, a playlist queue, wide player, audio
  only, sleep timer), channels with their Videos/Shorts/Live sections,
  playlists, comments, live chat.
- **Accounts:** subscriptions with a feed of new videos, "Live now" for
  followed channels, watch history that resumes where you stopped on any
  device, your own playlists, preferences.
- **Signed-in YouTube playback (recommended):** each person can link a
  YouTube account. Renard keeps that session alive and plays every video
  as that account, the way YouTube's own page does. This is what keeps
  YouTube's "Sign in to confirm you're not a bot" check away.
- **Twitch:** live channels with chat, past broadcasts, follows. A linked
  Twitch account can write in chat and watch ad-free with Turbo or a
  subscription.
- **Apps:**
  - an Android app ([android/](android/)), built from this repository;
  - a Piped-compatible API, so LibreTube and other Piped apps can use
    Renard as their instance;
  - Renard's own `/x/` API ([docs/openapi.json](docs/openapi.json)), with
    per-user API keys for other programs such as a media server.

Renard is one Rust program and one PostgreSQL database, with nginx in
front for HTTPS.

## Recommended setup: signed-in playback

YouTube increasingly refuses guest playback from server addresses with a
"confirm you're not a bot" page. A server that plays as a real, signed-in
account rarely meets it. We strongly recommend this setup for every
install:

1. **Botguard** (`[youtube.botguard]`): mints the tokens YouTube's web
   player sends. Signed-in requests need it.
2. **The session keeper** (`[youtube.keeper]`, Chromium and Xvfb):
   YouTube renews a signed-in session's cookies about every 10 minutes
   and refuses old ones. The keeper keeps each saved session alive in a real
   browser.
3. **Each person saves YouTube cookies** under Settings → YouTube account.
   Take them from a private window, and preferably from a spare account,
   not your main one.

When a session can't play a video, Renard falls back to guest playback
for it. The guide's [Signed-in playback](docs/INSTALL.md#recommended-signed-in-playback)
section walks through the setup, and the
[wiki](https://github.com/lordkitsuna/Renard/wiki/Signed-in-playback)
explains it.

## Install

See [docs/INSTALL.md](docs/INSTALL.md): a step-by-step guide for Debian,
Ubuntu and Arch Linux, and a container setup with Docker or Podman
([deploy/compose.yaml](deploy/compose.yaml)). The
[wiki](https://github.com/lordkitsuna/Renard/wiki) has an overview,
client setup and troubleshooting.

## Contributing

Issues and pull requests are welcome. [AGENTS.md](AGENTS.md) has the
rules for contributors and coding agents alike,
[docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) the layout of the code, and
[docs/dev-environment.md](docs/dev-environment.md) the setup for the
database, browser and network tests.

## License

See [LICENSE](LICENSE).
