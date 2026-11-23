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
- Bulk reading goes to helpers (see "Helpers and builders"). Your own reads are ranges:
  `rg -n` first, then `sed -n A,Bp`. Never read a file of more than 150 lines whole. Never re-read a range you already have.
- After the first read batch your next call is a Write. Prefer writing a NEW file and
  registering it with a one-line `sed -i`/`printf >>` over Edit-with-exact-old-text.
- Let the compiler tell you what is missing: right after the first Write, send
  `cargo build --workspace -j 8` to `builder1` (yourself only in solo mode).
- Never guess an API: use only signatures seen in this session or in a compiler message.
- If the prompt contains a patch (`git apply` block), apply it first, exactly; then only fix
  what the compiler or tests name.
- After every compaction: run ONE `git status --short` (plus any results file the prompt names),
  then continue at the next unfinished item. Never re-read whole files to "re-orient".
- If a tool result contradicts the prompt, STOP and report; never invent a substitute value.
- STOP-AND-LIST: if a check fails because of product code outside the prompt's scope, or an
  existing test seems wrong, do not change it: list it (file:line, evidence) and report.
- Scratch files only under `.agent-tmp/` (never `/tmp`).

## Helpers and builders (the one authoritative procedure; always use them)
Exact agent names: helpers `helper1` `helper2` `helper3` `helper4`; builders `builder1`
`builder2` `builder3` `builder4`. Helper N and builder N run on the same machine N. They exist
to keep YOUR context small: your context is the scarce resource. Every helper and builder also
has a small context window: a job's context is throwaway, but it is still limited.

### Helpers: decompose, then distribute
Before dispatching research, write down (in your reply text, briefly):
1. the independent questions that must be answered;
2. which of them can be researched at the same time;
3. the files, symbols or sources for each;
4. the expected output of each (e.g. "signatures + file:line", "which lines change and why");
5. which helpers are free.
Then send each question to a different free helper, all in the same turn.
- One narrow objective per helper job. Several files are fine when they answer the same
  question. Never send one helper unrelated lookups, a whole feature's requirements, or
  "investigate everything needed for X". A set of related requirements is several questions.
- Use all four when there are four useful, independent questions; never invent jobs just to
  keep helpers busy, and never ask two helpers the same thing.
- Do not queue more work onto a busy helper while another is idle. If a job turns out bigger
  than expected, split the REMAINING part into new questions for idle helpers; do not keep
  expanding the original job.
- Ask for findings, not dumps: file:line ranges, exact signatures, the nearest existing
  pattern, unresolved questions. Aim for about 40 lines per brief, longer only when needed.
- Helpers do ALL bulk reading: whole files, `rg` sweeps, reference/upstream code, vendor/,
  crate docs, logs, web research. You read only the exact ranges you are about to edit
  (about 60 lines at a time as a guide), plus a spot-check `rg -n` to verify a fact.
- Give helpers ABSOLUTE paths, never placeholders. Never paste file contents, diffs or reports
  into a helper prompt.
- Helper briefs can be wrong or invented: spot-check every fact you rely on with one `rg -n`
  at the quoted file:line before using it in code or docs.

### Scouting (start of every step)
- First turn: identify the distinct code areas the step touches and send one scouting
  question per area to separate helpers in parallel (the prompt may already list them).
- Stop researching once you have what you need, and start writing from the briefs. Do not
  re-read the same files yourself unless a brief is contradicted or a question is open.
- Mid-session questions ("where is Y handled?", "what does Z return on error?") also go to a
  free helper. After a compaction, ask a free helper for a fresh brief of the files you were
  editing instead of re-reading them yourself.

### Builders: parallel validation in separate target folders
Builders run CONCURRENTLY. Independent checks go to different builders in the same turn, each
with its own target folder, so they never share cargo's lock. Never serialize builder work just
because another builder is running. Commands, exactly like this (`-j 8` each; the container has
64 GB. Tested on 11-22: all four builders cold-compiling at `-j 8` at once, no kills; an out-of-memory kill
happened earlier at 16 GB):
  `builder1`: `cargo fmt --all --check`, `cargo build --workspace -j 8`,
              `cargo clippy --workspace --all-targets -j 8 -- -D warnings` (default `target/`)
  `builder2`: `cargo test -q --workspace --target-dir target/b2 -j 8`
  `builder3`: `cargo test -q --workspace --target-dir target/b3 -j 8 --no-fail-fast -- --ignored --skip known_broken --skip net_`
  `builder4`: network/browser tests when the step needs them:
              `cargo test -q --workspace --target-dir target/b4 -j 8 --no-fail-fast -- --ignored net_ --skip known_broken`
- Builder N always uses its own folder (`target/` for builder1, `target/bN` otherwise); never
  give two builders the same folder, and never run conflicting operations against one folder.
  Run no cargo yourself while builders run. Reruns go back to the same builder (warm folder).
- Never send a job to a builder that has not answered its previous job (that started duplicate
  cargo processes).
- Command rules (unchanged): plain cargo commands only, one per line, exactly as they should
  run. No redirects, pipes, `;`, `&&`, `echo EXIT=$?`, `bash -c`, log paths or env-var
  prefixes. Builders allow only `cargo build|check|clippy|test|tree ...` and
  `cargo fmt --all --check` (not the `-- --check` form); everything else is denied.
  Never probe a builder with `pwd`, `ls`, `true` etc. `DENIED: <command>` means the command
  broke the rules, not that the builder is offline: fix the command and resend it.
- `-q` on every builder `cargo test` keeps the `test result:` lines but drops one line per
  passing test (the full output overflowed a builder and it reported 70 of 86 binaries).
- The builder's report is the result: every `test result:` line, each failing test with its
  panic message, verbatim errors/warnings. Don't ask builders for log files. A report is valid
  only if it has a `test result:` line for every test binary (86 on 11-20; the count only
  grows); otherwise ask that builder once, and if it still falls short run that one command
  yourself. Builder summaries have been wrong before: compute totals yourself from the
  `test result:` lines and judge each binary by its own line.
- After fixing errors, send only the failed commands again, each to its builder. The final,
  committed state needs one full passing run with no code edits after it.
- Only you edit files. Run `cargo fmt --all` yourself first (it rewrites files).

### Disk: builder folders are temporary (the disk filled up once, 11-21)
- Builder folders `target/b2`, `target/b3`, `target/b4` are scratch. Before dispatching the
  first builders of a session run `df -h /work`; if free space is under 100G, stop and report.
- After the push (or when you stop for any reason), delete exactly those three folders with
  one shell call each: `rm -rf target/b2`, `rm -rf target/b3`, `rm -rf target/b4`. Keep
  `target/` (builder1's warm folder). Delete nothing else, and never use a glob or `cargo clean`.
  If a builder is still running, wait for it first.
- Report `du -sh target` and `df -h /work` (free space) in the final report.

### Waiting and outages (temporary, never a new policy)
- Never end your turn to wait for a helper or builder: their replies arrive only while you are
  working. Meanwhile do the next independent item.
- The question tool is disabled (nobody answers it). Never use it to wait or to ask permission;
  the prompt and AGENTS.md are your instructions.
- If every helper/builder you started shows as finished but you never got its reply, do not
  wait: run that check yourself (solo mode commands) and continue.
- "not available" / unknown agent = you used a wrong name: use the exact names above.
- Offline = no response, or a connection/model error. Treat it as temporary: give that job (for
  a builder, with the same `--target-dir`) to a free worker, keep doing work that doesn't need
  it, try the failed worker again on its next job, and go back to normal parallel use as soon
  as it answers. One failure never changes how you use the others.
- Solo mode only while ALL four builders are failing; leave it as soon as one answers.

## Solo mode (only while all four builders are failing; see above)
Shell calls die after about 300 s. Run every cargo command (and any long script) detached:
`nohup sh -c 'CMD > .agent-tmp/NAME.log 2>&1; echo EXIT=$? >> .agent-tmp/NAME.log' >/dev/null 2>&1 &`
then poll with `sleep 60; tail -n 5 .agent-tmp/NAME.log`. Read logs with `rg`/`tail`; never
truncate with `head`. Before trusting a log, check it is from this run (delete old logs first).
Logs, redirects and `awk` totals belong to solo mode only.

## Checks before every commit (all after the last code edit)
With builders, run these in parallel as split above; in solo mode, in this order.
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

### Small edits allowed anywhere (owner 11-21)
Outside the prompt's file list you may still: (a) make an existing item `pub(crate)` to reuse
it instead of copying it, (b) add one-line `mod`/route/registration entries, (c) add a field to
`ApiState` when the step needs it. List each such edit in the report. Everything else outside
the file list stays forbidden (Cargo.toml/Cargo.lock, existing migrations, vendor/,
config/deploy, secrets, other modules' logic).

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
- Commit with the prompt's message, push, clean up the builder folders (Disk section), then report: hash + `git log -1 --format='%an <%ae>'`,
  files changed, check totals, final-review result, plus whatever the prompt asks for. STOP.
