//! `signal_reconnect()` (`libobs/obs-output-signal-reconnect.c.h`, #6797):
//! the "reconnect" signal `output_reconnect()` sends once the reconnect
//! thread has started, after its "Reconnecting in ..." log.
//!
//! - `timeout_sec` is the reconnect delay `output_reconnect()` read before
//!   it started the reconnect thread (#7014), in whole seconds, the
//!   `uint32_t` divided by 1000 and rounded down, so 999 ms is 0 and
//!   `UINT32_MAX` ms is 4294967.
//! - The signal goes out once, on the output's own handler, with
//!   `timeout_sec` then `output` on a fixed 128-byte calldata.
//!
//! The signal is sent once, through [`SignalReconnectFields`]. Nothing comes
//! from outside OBS: the delay is the output's own reconnect setting.

#![deny(
    clippy::arithmetic_side_effects,
    clippy::as_conversions,
    clippy::indexing_slicing,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::todo,
    clippy::unimplemented,
    clippy::unreachable
)]

/// The step of `signal_reconnect()` on one output.
pub trait SignalReconnectFields {
    /// Send "reconnect" on the output's handler with `timeout_sec` and the
    /// output itself.
    fn send(&mut self, timeout_sec: i64);
}

/// `timeout_sec` for a delay of `msec` milliseconds: `msec / 1000` on the
/// `uint32_t`, widened to the calldata's `long long`.
#[must_use]
pub fn timeout_sec(msec: u32) -> i64 {
    i64::from(msec.div_euclid(1000))
}

/// `signal_reconnect(output, msec)`.
pub fn signal_reconnect<F: SignalReconnectFields + ?Sized>(output: &mut F, msec: u32) {
    output.send(timeout_sec(msec));
}
