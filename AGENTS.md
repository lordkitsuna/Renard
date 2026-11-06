## Rust style (applications)

Follow `STYLE.md` (read it before your first Rust edit in a session; it is
not loaded automatically). Lint-enforced rules are caught by clippy: run
`cargo fmt --check` and `cargo clippy --all-targets` before every commit;
new warnings in changed code must be fixed. While writing code:
- Name a module/file after its main type (`foo.rs` for `Foo`); non-leaf
  modules only declare modules and re-export.
- `use` one module per statement; import types by bare name; call free
  functions as `module::function()`; import traits inside the function that
  needs them unless the file uses them heavily.
- Own or borrow; avoid `Rc`/`Arc` unless the alternative is unreasonably
  complex. Don't clone just to avoid a borrow.
- Named fields, not tuples (except single-field newtypes); newtypes for
  values with different meaning or units.
- `Option` for obvious absence, `Result` with context for recoverable
  failures, `panic!`/`expect` only for bugs and broken invariants.
- Constructors `new` / `try_new` / `from_foo`; conversions `as_`/`to_`/`into_`;
  no abbreviations an outsider wouldn't know.
- Explicit types on `.into()`, `.parse()` and non-obvious `collect()`;
  plain `for` loops over long iterator chains; `format!` to join more than
  two strings.
- Before committing, do the STYLE.md final review yourself.

## Session rules (every session)
- Read PROGRESS.md first (it is not loaded automatically). Then `git status`; if anything is modified, stop and report.
- One sub-step per session, one commit. Never `--amend`. No commit hashes in PROGRESS.md.
- Before editing, start one helper per group of related files (up to all four) in parallel; each returns a <=40-line brief (line ranges, signatures, nearest pattern); then read only those ranges. Scouts finish before any builder runs.
- Touch only the files the prompt lists. Scratch files only under .agent-tmp/ (never /tmp). Never touch .env, real config or secret files; never create real credentials.
- Read files in line ranges (`rg -n` first); don't re-read what you already have.
- Never guess an API: use only signatures seen in this session (registry source, a helper's verbatim quote) or in a compiler message.
- If a tool result contradicts the prompt, STOP and report; never invent a substitute value.
- No background processes, except a bounded `( timeout N <cmd> > .agent-tmp/<name>.log 2>&1 ) &` inside a single shell command that also does the sleep/curl/kill.
- After any compaction: re-read PROGRESS.md and re-run `git status` / `git diff --stat`; never reconstruct file contents, command output or helper reports from memory (re-run a lost helper).
- In the final report, quote facts only from this session's tool output (not from PLAN.md or memory).
- PROGRESS.md stays under 2,500 chars: at the end of a sub-step, replace State/Next and add at most one Done line (max 200 chars); when Done has more than 5 lines, move the oldest to HISTORY.md.
- Never read cargo registry or reference/ files unless the prompt explicitly asks; the prompt's facts are already verified. If something is missing, use one `rg -n` (no sed/awk/read of whole files), and if that is not enough, STOP and report what is missing.
- Use a builder for every cargo command except `cargo fmt --all`, including intermediate compiles (`cargo check -p <crate> --all-targets`).
- When you change a trait, an enum or a public signature, first run `rg -n` for its implementors / matches / callers across crates/ and include those files in the work (report them as extras).
- Never read a file of more than 150 lines without offset/limit: get line numbers with `rg -n` first and read only the ranges you need. After a compaction, re-read only the ranges you are about to edit, never whole files.
- Keep every non-test source file under 300 lines; unit tests may live in a sibling tests.rs. Split by topic when a change would push a file over.
- If live data contradicts a test's expectation, run at most one probe, then keep the test's assertion meaningful (pick different test data from the prompt or PLAN.md) or report; never weaken an assertion to make it pass, and never fetch YouTube pages to investigate.
- If a live test fails for a reason outside our code, STOP and ask before committing; never commit with a failing standard check.
- Refactors move code with line-range cuts only at top-level boundaries (see PLAN.md 'Split method'); one source file per session.

### Helpers
- Only the main agent edits and builds; helpers are read-only scouts.
- Give helpers ABSOLUTE paths, never placeholders. Never paste file contents, diffs or reports into a helper prompt.
- Helper reports can be wrong or even invented: spot-check every fact you rely on (`rg -n` at the quoted file:line) before using it in code or PLAN.md.
- To verify a fact, run one `rg -n` at the quoted file:line; never read whole files from the cargo registry or reference/ to re-verify.

- Re-run every standard check through a builder after your last code edit, however small; the commit must follow a full passing run with no code edits in between (PLAN.md/PROGRESS.md edits are fine).

### Standard checks (all, before committing)
- Send the checks to ONE builder subagent (builder1-4), never run them yourself: give it the exact commands below, without pipes. It returns PASS/FAIL and verbatim errors. Run `cargo fmt --all` yourself first (it rewrites files; the builder only runs `--check`). After fixing errors, send only the failed commands again.
- `cargo build --workspace` → 0 errors, 0 warnings
- `cargo clippy --workspace --all-targets -- -D warnings`
- `cargo fmt --all`, then `cargo fmt --all --check`
- `cargo test --workspace`
- `cargo test --workspace -- --ignored --skip known_broken` — these need network; RUN them, never skip; report each by name.
- Tests named `known_broken` are parked upstream failures listed in PLAN.md Known issues; run them only when the prompt asks.
- Final review: `git diff --cached --unified=0 -- '*.rs' ':!**/tests/**'` read in chunks of at most 200 lines; skip test files and code you just wrote in this context window; report only real violations of a STYLE.md rule as written.

### Finish
- Update PROGRESS.md (Done + Next), `git add -A`, commit with the message the prompt gives, then STOP.
- Report: commit hash, files changed, standard check results (ignored tests by name), final review result, plus whatever the prompt asks for.
