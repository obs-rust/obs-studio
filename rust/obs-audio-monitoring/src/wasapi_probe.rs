//! Safe core of how the Windows WASAPI audio monitor initialises its shared
//! stream (#6800, unit B): the step
//! `libobs/audio-monitoring/win32/wasapi-output-probe.c.h` runs between the
//! endpoint's mix format and the resampler.
//!
//! The stream is `IAudioClient::Initialize()` in shared mode with one second of
//! buffer, as in the original C. The buffer is a limit, not a delay: the monitor
//! writes a packet as soon as it arrives.
//!
//! An `IAudioClient3` stream at the engine's minimum period was tried first
//! until #8000. Its buffer follows the period and can be smaller than one block
//! of the source; `GetBuffer()` then refuses every block, and nothing plays.
//!
//! The core owns the buffer's length and when a failure is logged. The
//! `IAudioClient`, the `WAVEFORMATEX` and the text of the line stay behind
//! [`Host`], whose shipped implementation is `ffi/wasapi_probe.rs` over
//! `audio-monitoring/win32/wasapi-output-probe.c.h`.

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

use crate::wasapi_period::LEGACY_SHARED_BUFFER_HNS;

/// The C state the step runs on. Each method is one call of
/// `wasapi-output-probe.c.h`.
pub trait Host {
    /// `monitor->client->lpVtbl->Initialize(monitor->client,
    /// AUDCLNT_SHAREMODE_SHARED, 0, buffer_hns, 0, wfex, NULL)`.
    fn initialize_legacy(&mut self, buffer_hns: i64) -> i32;
    /// `monitor->retry_wait != 0`: a failure to open the device is logged, and
    /// nothing has played since.
    fn is_retrying(&mut self) -> bool;
    /// `"Failed to initialize: %08lX"`.
    fn log_failed(&mut self, hr: i32);
}

/// Initialises the monitor's shared stream, as one step of its open: whether it
/// is initialised. A failure is logged with its HRESULT.
///
/// It must not ask for a shorter buffer: see the module's note on #8000.
pub fn initialize_stream<H: Host>(host: &mut H) -> bool {
    let hr = host.initialize_legacy(LEGACY_SHARED_BUFFER_HNS);
    if hr < 0 {
        if !host.is_retrying() {
            host.log_failed(hr);
        }
        return false;
    }
    true
}
