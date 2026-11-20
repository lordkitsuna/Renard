# rustpiped — agent rules

## What we are building
A self-hosted, single-binary server for **easy viewing of YouTube and Twitch, and tracking
of new releases and live streams** for a small household. It serves a server-rendered web UI
and a Piped-compatible JSON API (for LibreTube and older Piped clients). nginx always sits in
front (TLS, HTTP/2, caching); the app never does TLS itself. PostgreSQL is the only external
service.

## Read first (every session)
1. Update main: `git pull --ff-only https://github.com/lordkitsuna/rustpiped.git main` (the
   `origin` remote does not resolve inside the container; always use this URL). If it fails,
   STOP and report: never work on a stale checkout.
2. `PROGRESS.md` (state, next step, gotchas). It is not loaded automatically.
3. `git status --short`. If anything is modified that your prompt did not create, STOP and report.
4. The prompt. It is the contract for this session; it lists the files you may touch.
Read `STYLE.md` before your first Rust or JavaScript edit. `docs/DECISIONS.md` (owner
decisions), `docs/ARCHITECTURE.md` and `docs/inventory/*.md` (reference tables): read only
when the prompt points you there.

## How to work (context is small; re-reading is the main cost)
- One sub-step per session, one commit. Never `--amend`.
- Read in ranges: `rg -n` first, then `sed -n A,Bp`. Never read a file of more than 150 lines
  whole. Never re-read a range you already have.
- After the first read batch your next call is a Write. Prefer writing a NEW file and
  registering it with a one-line `sed -i`/`printf >>` over Edit-with-exact-old-text.
- Let the compiler tell you what is missing: build right after the first Write.
- Never guess an API: use only signatures seen in this session or in a compiler message.
- If the prompt contains a patch (`git apply` block), apply it first, exactly; then only fix
  what the compiler or tests name.
- After every compaction: run ONE `git status --short` (plus any results file the prompt names),
  then continue at the next unfinished item. Never re-read whole files to "re-orient".
- If a tool result contradicts the prompt, STOP and report; never invent a substitute value.
- STOP-AND-LIST: if a check fails because of product code outside the prompt's scope, or an
  existing test seems wrong, do not change it: list it (file:line, evidence) and report.
- Scratch files only under `.agent-tmp/` (never `/tmp`).

## Helpers and builders (always use them)
Exact agent names: helpers `helper1` `helper2` `helper3` `helper4`; builders `builder1`
`builder2` `builder3` `builder4`. Helper N and builder N run on the same machine N. Use them in
every session; they keep your context small and cut compactions.
- Your context is the scarce resource; helpers' is not. Helpers do ALL bulk reading:
  whole files, `rg` sweeps, reference/upstream code, vendor/, crate docs, logs. You read only
  the exact ranges you are about to edit (about 60 lines at a time as a guide).
- Helpers and builders have small context windows too: a job's context is throwaway, but it is
  still limited. ONE narrow question per helper job (one topic, a few files). Split anything
  bigger across helpers; never hand one helper a list of unrelated lookups.
- Parallel by default: give independent jobs to different helpers in the same turn (up to all
  four): context scouting, reading/searching code, "find every caller of X", web or crate-doc
  lookups, analysis. Ask for answers, not dumps ("which lines must change and why"); aim for about 40 lines, longer
  only when the question needs it.
- Mid-session questions ("where is Y handled?", "what does Z return on error?") go to a
  helper, not to your own reads. After a compaction, ask a helper for a fresh brief of the
  files you were editing instead of re-reading them yourself.
- Context scout first: before editing, start one helper per group of related files in
  parallel. Each returns a brief (target about 40 lines, longer if needed): exact line ranges to change, public
  signatures, the nearest existing pattern, all with file:line. Then read only those ranges.
- Builders: all four in PARALLEL, sent in the same turn, each in its own target folder and
  capped with `-j 4` (container has 32 GB). Write the commands exactly like this:
  `builder1`: `cargo fmt --all --check`, `cargo build --workspace -j 4`,
              `cargo clippy --workspace --all-targets -j 4 -- -D warnings` (default `target/`)
  `builder2`: `cargo test -q --workspace --target-dir target/b2 -j 4`
  `builder3`: `cargo test -q --workspace --target-dir target/b3 -j 4 --no-fail-fast -- --ignored --skip known_broken --skip net_`
  `builder4`: network/browser tests when the step needs them:
              `cargo test -q --workspace --target-dir target/b4 -j 4 --no-fail-fast -- --ignored net_ --skip known_broken`
  Flags go before `--`. Format check is `cargo fmt --all --check` (the builders do not allow
  the `-- --check` form). Never give two builders the same target folder; never send a job to
  a builder that has not answered its previous job (that started duplicate cargo processes);
  run no cargo yourself while builders run. Reruns go back to the same builder (warm folder).
- `-q` on every builder `cargo test` keeps the `test result:` lines but drops one line per
  passing test (the full output overflowed a builder and it reported 70 of 86 binaries).
- A builder report is valid only if it has a `test result:` line for every test binary (86
  on 11-20; the count only grows). Otherwise ask that builder once for all `test result:`
  lines; if it still falls short, run that one command yourself.
- Never end your turn to wait for a helper or builder: their replies arrive only while you are
  working. If you have nothing else to do, do the next small item or re-check the plan.
- "not available" / unknown agent = you used a wrong name: use the exact names above. A harness
  or connection error from one builder: give its job (same `--target-dir`) to an idle builder. Solo mode only
  when all four builders failed in this session.
- Give helpers ABSOLUTE paths, never placeholders. Never paste file contents, diffs or reports
  into a helper prompt.
- Helper briefs can be wrong or invented: spot-check every fact you rely on with one `rg -n`
  at the quoted file:line before using it in code or docs.
- Only you edit files. Run `cargo fmt --all` yourself first (it rewrites files).
- Builder jobs: plain cargo commands only, one per line, exactly as they should run. No
  redirects, pipes, `;`, `&&`, `echo EXIT=$?`, `bash -c`, log paths or env-var prefixes.
  Builders allow only `cargo build|check|clippy|test|tree ...` and `cargo fmt --all --check`;
  everything else is denied.
- The builder's report is the result: it holds every `test result:` line, each failing test
  with its panic message, and verbatim errors/warnings. Don't ask builders for log files.
- `DENIED: <command>` means the command broke the builder rules, not that the builder is
  offline: fix the command and resend it. Never probe a builder with `pwd`, `ls`, `true` etc.
  (always denied). Offline = no response, or a connection/model error.
- After fixing errors send only the failed commands again, each to its builder. The final, committed state needs one full
  passing run with no code edits after it.
- Builder summaries have been wrong before: compute the totals yourself from the returned
  `test result:` lines, and judge each binary by its own line.

## Solo mode (only when all four builders failed, as defined above)
Shell calls die after about 300 s. Run every cargo command (and any long script) detached:
`nohup sh -c 'CMD > .agent-tmp/NAME.log 2>&1; echo EXIT=$? >> .agent-tmp/NAME.log' >/dev/null 2>&1 &`
then poll with `sleep 60; tail -n 5 .agent-tmp/NAME.log`. Read logs with `rg`/`tail`; never
truncate with `head`. Before trusting a log, check it is from this run (delete old logs first).
Logs, redirects and `awk` totals belong to solo mode only.

## Checks before every commit (in this order, all after the last code edit)
1. `cargo fmt --all --check` (if it fails: `cargo fmt --all` once, re-run)
2. `cargo build --workspace` (0 warnings)
3. `cargo clippy --workspace --all-targets -- -D warnings`
4. `cargo test --workspace`
5. `cargo test --workspace --no-fail-fast -- --ignored --skip known_broken --skip net_`
   (database tests). Network tests are all named `net_*`; run them
   (`cargo test --workspace --no-fail-fast -- --ignored net_`) only when the prompt says so or
   the change touches `crates/extractor`, `crates/proxy`, `crates/relay` or `vendor/`.
   Name every new network test `net_<what>`.
6. Any change under `crates/web/assets/` (JavaScript, CSS): run the browser smoke test
   (`cargo test -p server --test browser_smoke -- --ignored net_browser_ui_smoke`) and
   `node --check` on each changed file. While the test is marked `known_broken`, it must
   not fail any check beyond the ones listed in its ignore reason; report the JSON lines.
Report totals per check by summing all `test result:` lines (passed/failed/ignored, number of
binaries). Name any failing test even if a rerun passes.
Known flake: `net_comment_with_replies_has_replies_page` — rerun once, report, don't touch.
If database tests fail with PoolTimedOut: STOP and report, no commit.

## Rules that never bend
- Do not weaken, skip, delete or loosen existing tests or assertions (adding is fine).
- No `#[allow(...)]` in new code. No new dependencies unless the prompt allows them.
- Never print or copy secrets: tokens, passwords, cookies, CSRF tokens, database URLs. Never
  open `.agent-db-url` or `.agent-tmp/smoke*.toml` to read values. Never connect to the
  database directly (no psql/psycopg); tests use the existing harness.
- Never change config sources, `.env`, connection strings, credentials, git config or remotes.
- Never touch `/work/.browser-tools` (use its `run.sh` only) or install anything.
- Only open local URLs (127.0.0.1) in the browser; never sign in to real external accounts.
- Git: commit as the configured identity. After a commit whose checks passed, push `main`:
  `git push https://github.com/lordkitsuna/rustpiped.git main`. If the push is rejected
  because main moved, `git pull --no-rebase` from the same URL, rerun nothing unless files
  overlap, then push again. Never force-push, never push
  other branches or tags, never delete branches.

## Finish
- Docs before the final check run: `PLAN.md` (move the step from "Now" to "Done" or update
  it; 1–3 "as built" lines go to `HISTORY.md`, not PLAN), `docs/DECISIONS.md` only if the
  prompt says a decision changed,
  `PROGRESS.md` (replace State/Next, add one Done line ≤ 200 chars; when Done has more than
  5 lines move the oldest to `HISTORY.md`; keep PROGRESS.md under 2,500 chars).
- STYLE.md final review: `git diff --cached --unified=0 -- '*.rs' ':!**/tests/**'` in chunks of
  ≤ 200 lines; report real violations as `file:line | rule | fix`, or "none".
- Commit with the prompt's message, push, then report: hash + `git log -1 --format='%an <%ae>'`,
  files changed, check totals, final-review result, plus whatever the prompt asks for. STOP.
