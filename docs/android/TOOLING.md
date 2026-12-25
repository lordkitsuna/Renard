# Android app: tooling check (android-0, 12-25)

Checked on the machine of the app session (Arch Linux), which is not
the server session's desktop. This is what the machine itself has; the
owner chose Docker images over installing tools (next section).

| Tool | Found |
| --- | --- |
| Rust (cargo, rustc, clippy, rustfmt) | none |
| JDK | none |
| Android SDK, `sdkmanager`, `adb`, Gradle | none |
| Node, Docker 29.7.1 | yes |
| `/dev/kvm` (needed for a fast emulator) | yes |
| 36 cores, 18 GB RAM (about 12 GB available), 142 GB free on `/` | |

`STARTER_PROMPT.md` says "this machine has Java": that is the desktop.

## Docker setup (owner OK 12-25)

Everything carries the label `renard.dev=agent-tools`. The files are in the
gitignored `.agent-tmp/docker/`, so they exist only on that machine.

| Object | Contents |
| --- | --- |
| image `renard-dev-rust:1.100.1` | Rust 1.100.1 with clippy and rustfmt |
| image `renard-dev-android:37` | JDK 21, command-line tools, platform-tools, platform android-37.2, Build Tools 36.0.0 |
| container `renard-dev-db` | PostgreSQL 17 for tests, in memory only, no published port |
| volumes `renard-dev-*-cache`, network `renard-dev` | build caches; container network |

- `.agent-tmp/docker/cargo.sh <cargo arguments>` runs cargo there.
- `.agent-tmp/docker/clean.sh` removes everything with the label. The shared
  `postgres:17-alpine` image and Docker's build cache have no label and stay.

## What the app build needs

From the Android Gradle plugin 9.5 compatibility table
(<https://developer.android.com/build/releases/gradle-plugin>, read 12-25);
pin exact versions in android-1:

- JDK 17 or newer
- Android SDK command-line tools (`sdkmanager`), licences accepted by the owner
- SDK Build Tools 36.0.0 or newer
- one SDK platform; the plugin supports up to API level 37
- `platform-tools` (`adb`), only to install on a phone
- Gradle 9.6.0 or newer, through the project's own Gradle wrapper
- an emulator with a system image, only if UI tests should run without a phone

Used since android-1: Gradle 9.9.4 through the wrapper (checksum pinned),
plugin 9.5.3, Kotlin 2.5.0, platform 37.2 (the Compose release needs 37.1 or
newer). The image above has the SDK; a third labelled image,
`renard-dev-emulator:37`, adds a headless emulator with a plain Android 17
(no Google services), used to try the app against a throwaway server.
Build and test commands: `android/README.md`.

## Isolation check

Read from the files at `ec9c181`, before `android/` existed:

- The workspace `members` are eleven explicit `crates/*` entries, no globs.
- The only `build.rs` is `crates/db/build.rs` (it watches the crate's
  migrations), and the only `include_str!` reaching out of `crates/` reads
  `docs/openapi.json`. Neither touches app files.
- `deploy/Containerfile` runs `cargo build -p server` only. It does copy the
  whole repository, so android-1 put `android/` in `.dockerignore`:
  otherwise app edits needlessly invalidate the server image's build cache.

Baseline without `android/` at `ec9c181`, on the owner's desktop:
`cargo fmt --all --check` and `cargo build --workspace` pass; `cargo test
--workspace`: 144 binaries, 1561 passed, 0 failed, 540 ignored.
In that container the same checks give 1560 passed, 1 failed: only
`net_browser_ui_smoke`, which needs a browser runner that machine lacks. The
database tests (`--ignored --skip net_`) pass there: 445 passed, 0 failed.
