//! `dup_last_error()` (`libobs/obs-output-dup-last-error.c.h`, #6725): the
//! copy of an output's last error that its `stop` signal carries
//! (`stop_params_init()`, for `signal_stop()` and the end-capture path).
//!
//! The order is [`last_error`]'s, the one `obs_output_get_last_error()`
//! borrows by: the output's own `last_error_message`, then each video
//! encoder slot in ascending order, then each audio encoder slot. Here every
//! error is a fresh copy the caller frees: the output's own message is
//! copied, and an encoder's is copied under that encoder's lock
//! (`obs_encoder_dup_last_error()`, #2110), so an end-capture thread
//! shutting the encoders down can't free it under the caller. The walk stops
//! at the first copy, so no copy is made only to be thrown away.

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

use crate::output_get_last_error::{LastErrorFields, last_error};

/// `dup_last_error(output)`: the first present error of `output`, where
/// [`LastErrorFields::own`] and [`LastErrorFields::encoder_error`] each
/// return a copy the caller owns. The output is never NULL here (its callers
/// hold it), so nothing is logged.
pub fn dup_last_error<F: LastErrorFields>(output: &mut F) -> Option<F::Error> {
    last_error(Some(output), || {})
}
