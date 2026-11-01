## Rust style (applications)

Follow `STYLE.md` (read it before your first Rust edit in a session; it is
not loaded automatically). Lint-enforced rules are in `Cargo.toml`
`[lints]`: run `cargo fmt --check` and `cargo clippy --all-targets` before
every commit; new warnings in changed code must be fixed. While writing code:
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
- After editing, send one helper a style review of `git diff` against
  `STYLE.md` (job text in STYLE.md, last section) and fix what it reports.
