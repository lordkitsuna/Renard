//! The `rustpiped` binary: config (TOML + env-var overrides), crate
//! wiring and startup.
//!
//! Phase 0.1: skeleton — print the version and exit.

fn main() {
    println!("rustpiped {}", env!("CARGO_PKG_VERSION"));
}
