# Development environment

What the checks in `AGENTS.md` need beyond a Rust toolchain. Everything
here is optional for `cargo build` and the regular `cargo test
--workspace`, which fail only when the code is wrong.

## Rust

A current stable toolchain (the workspace uses edition 2024) with
`rustfmt` and `clippy`. Lints are in `Cargo.toml` `[workspace.lints]`
and `clippy.toml`. rustypipe is our own fork, fetched by git at the commit
in `Cargo.toml`, so the first build needs access to GitHub.

## Test database (the database tests)

The tests marked `#[ignore = "requires test database"]` need a
PostgreSQL server (17, as in `deploy/compose.yaml`) and a role that may create schemas: each
test makes a throwaway schema (`db::TestDb`) and drops it again.

1. Create a database and a role for the tests, e.g.
   `createuser renard_test -P` and `createdb -O renard_test renard_test`.
2. Put the connection URL
   (`postgres://renard_test:<password>@127.0.0.1/renard_test`) on one
   line in a file `.agent-db-url` at the repository root. The file is
   gitignored; never commit or print it. Alternatively, point
   `RENARD_TEST_DB_FILE` at a file elsewhere.
3. Run `cargo test --workspace -- --ignored --skip net_`.

A `PoolTimedOut` error means the server is unreachable or out of
connections, not a failing test.

## Browser tests

The browser tests drive the web UI with Playwright's Chromium through a
runner script: `RENARD_BROWSER_RUNNER=<script>`, called as
`<script> <test.cjs> [args...]`. A minimal runner:

```sh
#!/bin/sh
# run.sh <script.cjs> [args...]
DIR=$(cd "$(dirname "$0")" && pwd)
export NODE_PATH="$DIR/node_modules"
export PLAYWRIGHT_BROWSERS_PATH="$DIR/ms-playwright"
exec node "$@"
```

Set it up once in a folder of its own (outside the repository, or under
the gitignored `.agent-tmp/`), with Node 20 or newer:
`npm install playwright` and `npx playwright install chromium` in that
folder, then put `run.sh` there.

- `net_browser_ui_smoke` (`crates/server/tests/browser_smoke.rs`) runs in
  the regular suite. Without `RENARD_BROWSER_RUNNER` it passes with a note
  saying it did not run; set `RENARD_REQUIRE_BROWSER=1` to make a missing
  runner fail instead (do that on any machine that has one).
- The other browser tests (`browser_playback`, `browser_sabr`,
  `browser_signed_in`, `browser_screenshots`, `browser_smoke_signed_in`)
  are ignored network tests and need the runner.
- `net_browser_ui_smoke_signed_in` runs the same smoke signed in: it also
  needs the test database, `RENARD_BOTGUARD_BIN` and `RENARD_SIGNIN_DIR`
  (below). From an address YouTube bot-walls for guests, this is the one
  to trust; the guest smoke fails its watch checks there.

## Network tests

`cargo test --workspace -- --ignored net_` talks to YouTube and Twitch.
Results depend on the address you test from: YouTube answers a busy or
flagged address with "Sign in to confirm you're not a bot", which fails
the guest tests until the flag clears. The browser test that calls
SponsorBlock and similar services needs them reachable.

Optional tools, each named by an environment variable:

- `RENARD_BOTGUARD_BIN`: the `rustypipe-botguard` binary (PO tokens).
  The tests in `crates/extractor/tests/net_botguard.rs` fail without it on
  purpose; other tests use it when it is set. The test suite never
  downloads it.
- `RENARD_CHROMIUM_BIN`: a Chromium or Chrome binary for the attestor
  and session-keeper tests; without it they pass as no-ops.
- `RENARD_XVFB_BIN`: `Xvfb`, so that Chromium runs headful on a display
  of its own (YouTube mostly refuses headless Chromium).
- `RENARD_SIGNIN_DIR`: a folder with `youtube-cookies.txt` and
  `twitch-auth-token.txt` of throwaway accounts, for the signed-in live
  tests. Without it they pass with a note. Use throwaway accounts only, on
  a machine you trust, and never commit or print those files.

## Web assets

A change under `crates/web/assets/` also runs `node --check <file>` on
each changed JavaScript file and the browser smoke test with
`--nocapture` (it prints one JSON line per check).
