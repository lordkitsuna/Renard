# AGENTS.md

Instructions for coding agents, and the people directing them, working
on Renard. Human contributors: the same rules apply to you.

Renard is a self-hosted server for watching YouTube and Twitch and for
keeping up with new videos and live streams, made for a household: one
Rust binary (axum, maud and htmx for the web UI), PostgreSQL as its only
service, nginx in front for HTTPS (the server never does TLS itself). It
serves a server-rendered web UI, a Piped-compatible JSON API for existing
apps (LibreTube and other Piped clients) and its own `/x/` API for
features beyond Piped's. `README.md` says what it offers. The owner's
decisions are in `docs/DECISIONS.md`: a pull request does not reopen them
(open an issue to discuss one).

## Files and when to read them

- `docs/ARCHITECTURE.md`: the crates, their dependency direction and the
  request flow. Read it before your first change.
- `STYLE.md`: before your first Rust or JavaScript edit, and for the
  review before each commit.
- `docs/DECISIONS.md`: the fixed decisions (scope, API, accounts,
  YouTube, web UI, Twitch, the Android app).
- `docs/dev-environment.md`: toolchain, the test database, the browser
  runner, botguard and the optional tools the ignored tests need.
- `docs/inventory/*.md`: reference tables and wire facts per area
  (`sabr-wire.md` for YouTube's SABR protocol, `api-routes.md`,
  `tests.md`, ...). Search the one for your area before starting there.
- `PLAN.md`: the roadmap (done, now, later, known gaps). `HISTORY.md`:
  what each step built, newest first. Step ids in comments and docs
  (`sabr-web-6`) name the commit that built that part:
  `git log --grep '^sabr-web-6'`.
- `docs/openapi.json`: the `/x/` API contract (served at
  `/x/openapi.json`; a test checks it against the routes).
- `docs/INSTALL.md`: how users install it. Keep it working.
- rustypipe is our own fork (<https://github.com/lordkitsuna/rustypipe>),
  pinned to a commit in `Cargo.toml`. Its changes are listed in its
  `RENARD-CHANGES.md`. A change to it is made and tested there first; then
  the commit here is raised.
- `docs/android/`: the first-party Android app (plan, API gaps, tooling).
  The app lives in `android/` and is never needed to build, test or
  deploy the server: no Cargo member, build script or file include may
  point into it.

## Working notes

Agent sessions get compacted and lose detail; files don't. Keep these
notes in `.agent-tmp/` (gitignored: they survive restarts but never
reach a commit), and keep them current.
- `TASK.md`: at the start of a session, copy the instructions that started
  it word for word. Never edit it afterwards.
- `WORK.md`: working memory for the current change: goal, checklist with
  status, facts the change depends on, files touched, background jobs,
  things not to touch, next action. Update it at each milestone. After
  the change is committed, replace it with one line naming the commit.
- `FINDINGS.md`: research notes: what was read, and for each conclusion
  whether it was confirmed (by a test, a run, the code) or only inferred.
  Move lasting conclusions into `docs/` with the change.
- After a compaction, read `WORK.md`, then `TASK.md`, before anything
  else. If they and the summary disagree, ask instead of guessing.
- Scratch files (captures, logs, scripts) go into `.agent-tmp/` too,
  never into the repository or `/tmp`.

## Making a change

- Larger changes start as an issue: new features, new dependencies,
  changes clients see (the Piped API's shapes, `/x/` routes, config).
- Work on a branch (in a fork) and open a pull request against `main`:
  one logical change per pull request, without unrelated reformatting.
- The Piped-compatible API keeps its shapes: paths, query names, JSON
  fields and status codes follow Piped, because existing apps depend on
  them. New features go into `/x/` routes, documented in
  `docs/openapi.json`.
- A per-user answer is never publicly cacheable. The Piped routes in
  `crates/api/src/cache_control.rs` are marked cacheable for shared
  caches (`public`, `s-maxage`); an answer built from one viewer's
  credentials sets `Cache-Control: private, no-store` itself, which the
  middleware then keeps.
- A design decision goes into `docs/DECISIONS.md`; facts that will still
  matter (wire quirks, traps) go into the matching `docs/inventory/`
  file. Update `PLAN.md` and add a `HISTORY.md` entry for each step.
- Tests come with the change. Use the fixtures in the repository, never
  your own account data or captures.
- Your memory of crates and language features is out of date. Get
  third-party API facts from the source on disk (`~/.cargo/registry/src`,
  `~/.cargo/git/checkouts` for rustypipe), never from memory.
- Before every commit:
  - `cargo fmt --all --check`
  - `cargo build --workspace` (no warnings)
  - `cargo clippy --workspace --all-targets -- -D warnings`
  - `cargo test --workspace`
  - database tests: `cargo test --workspace -- --ignored --skip net_`
  - network tests, when the change touches `crates/extractor`,
    `crates/proxy`, `crates/relay`, `crates/sabr` or the rustypipe commit:
    `cargo test --workspace -- --ignored net_` (they talk to YouTube and
    Twitch; a test that needs the network is named `net_<what>`)
  - a change under `crates/web/assets/` also runs `node --check` on each
    changed file and the browser smoke test
    (`cargo test -p server --test browser_smoke -- --nocapture`).
- Database, browser and botguard tests need local setup
  (`docs/dev-environment.md`). Say in the pull request which checks ran
  and which were skipped for lack of a tool.
- The pull request says what changed and why, how it was tested, and how
  AI was used, if it was: which parts it wrote or reviewed.

Never:
- push to `main` directly, force-push it, or rewrite its history;
- weaken, skip or delete an existing test or assertion to make a change
  pass (fix the code, or explain in the pull request why the test was
  wrong);
- commit or print secrets: cookies, tokens, passwords, API keys, database
  URLs, `.env` files, the test database URL file;
- put personal or machine details into commits, code, tests or docs:
  names, email addresses, home folders, host names, IP addresses, account
  data, watch history;
- sign in to real accounts from tests or tools, or commit captures of a
  signed-in session (keep them in `.agent-tmp/`, never print their
  values);
- add a dependency, change `Cargo.lock`, a migration that already exists,
  or `deploy/` without saying so in the issue first;
- work around a blocked download, permission or check: report it instead.

## Style

Follow `STYLE.md` (it is not loaded automatically). Lint-enforced rules
are in `Cargo.toml` `[workspace.lints]` and `clippy.toml`; new code adds no
`#[allow(...)]`. Before each commit, review the staged diff against
`STYLE.md` yourself, a few files at a time; clippy cannot check
everything it asks for.

Project notes:
- Unit tests live in a sibling file (`foo_tests.rs`, declared with
  `#[cfg(test)] #[path = "foo_tests.rs"] mod foo_tests;`). Integration
  tests are one file per area under `crates/server/tests/`.
- Database tests are `#[ignore = "requires test database"]` and use
  `db::TestDb` (a throwaway schema per test).
- rustypipe's own unit tests run in its repository, not in the checks above.
- maud: inside `html!`, `let` is parsed as a pattern; keep bindings
  outside the macro.
- Known flaky network test: `net_comment_with_replies_has_replies_page`;
  rerun it once and mention it.
