//! Rust port of `shared/happy-eyeballs/` (RFC 6555 IPv6-first TCP fast
//! fallback), used by librtmp for every RTMP/RTMPS connection.
//!
//! [`policy`] is the resolver-family interleave, dispatch ladder and error
//! coalescing; [`HappyEyeballs`] runs it over non-blocking sockets. The
//! platform boundary is [`platform`] (BSD sockets and `poll`, or Winsock and
//! `WSAPoll`). [`ffi`] is the C ABI shim the hybrid `plugins/obs-outputs`
//! links in place of the original object library.
//!
//! The safe core polls one non-blocking descriptor per candidate instead of
//! running a blocking `connect()` thread per candidate. The observable API is
//! unchanged: `connect()` blocks through the same 200 ms fallback ladder,
//! `try`/`timedwait` return the same 0/`EAGAIN`/`-1`/`ETIMEDOUT` results,
//! and dropping the context closes every losing socket immediately.

#![deny(unsafe_code)]

pub mod connector;
#[allow(unsafe_code)] // the C ABI shim
pub mod ffi;
mod platform;
pub mod policy;

pub use connector::{FAILURE, HappyEyeballs, SUCCESS};
pub use platform::{EAGAIN, EINVAL, ETIMEDOUT, INVALID_SOCKET, RawSocket, close_raw};
pub use policy::{
    CONNECTION_TIMEOUT, DELAY, Family, MAX_ATTEMPTS, coalesce_errors, dispatch_plan,
    interleave_addresses,
};
