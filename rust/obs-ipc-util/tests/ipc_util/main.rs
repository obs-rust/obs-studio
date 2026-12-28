//! obs-ipc-util tests: a module of the core category binary
//! (`obs-tests-core`, rust/obs-data/tests/core.rs), not a binary of its own.
//! The message assembler runs on every host; the named-pipe server and its
//! Tier 3 cases against the original C are Windows-only, as the server is
//! (they run under Wine on Linux CI, #5845).

mod message;
#[cfg(windows)]
mod pipe;
#[cfg(windows)]
mod server;
#[cfg(windows)]
mod server_parity;
