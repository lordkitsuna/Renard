# Renard

A small self-hosted server for watching YouTube and Twitch without ads or
tracking, and for keeping up with new videos and live streams, made for a
household.

- **Web interface:** search, watch (quality and subtitle choice,
  SponsorBlock skipping, chapters, a playlist queue, wide player), channels
  with their Videos/Shorts/Live sections, playlists, comments.
- **Accounts:** subscriptions with a feed of new videos, "Live now" for
  followed channels, watch history that resumes where you stopped, your own
  playlists, preferences.
- **Twitch:** live channels with chat, past broadcasts, follows; optionally
  linked to your Twitch account.
- **Apps:** a Piped-compatible API, so LibreTube and other Piped apps can
  use it as their instance.

Renard is one Rust program and one PostgreSQL database, with nginx in
front for HTTPS.

## Install

See [docs/INSTALL.md](docs/INSTALL.md): a step-by-step guide for Debian,
Ubuntu and Arch Linux, and a container setup with Docker or Podman
([deploy/compose.yaml](deploy/compose.yaml)).

## Contributing

Issues and pull requests are welcome. [AGENTS.md](AGENTS.md) has the
rules for contributors and coding agents alike, and
[docs/dev-environment.md](docs/dev-environment.md) the setup for the
database, browser and network tests.

## License

See [LICENSE](LICENSE).
