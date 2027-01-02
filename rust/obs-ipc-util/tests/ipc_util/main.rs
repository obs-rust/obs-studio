//! obs-ipc-util tests: a module of the core category binary
//! (`obs-tests-core`, rust/obs-data/tests/core.rs), not a binary of its own.
//! The message assembler and the inject helper's command line run on every
//! host; the named-pipe server, the inject helper's start and their Tier 3
//! cases against the C are Windows-only, as that code is (they run under
//! Wine on Linux CI, #5845).

mod inject;
#[cfg(windows)]
mod inject_start;
mod message;
#[cfg(windows)]
mod pipe;
#[cfg(windows)]
mod server;
#[cfg(windows)]
mod server_parity;
