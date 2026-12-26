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
//! The `IAudioClient3` steps are still in [`Host`], unused.
//!
//! What the core owns is that decision, its order and the two log lines' values.
//! What it does not own is the `IAudioClient`/`IAudioClient3` COM objects and
//! the `WAVEFORMATEX` the mix format gave: they stay behind [`Host`], whose
//! shipped implementation (`ffi/wasapi_probe.rs` over
//! `audio-monitoring/win32/wasapi-output-probe.c.h`) keeps every pointer on its
//! side of the ABI. The handle `query_client3()` hands out is the one
//! `release_client3()` takes back, so the pairing is the type's, not the
//! caller's.
//!
//! The log lines' text is the shipped text and stays in the C half: [`Log`]
//! carries the values, and the host formats them with the C's own `format`
//! string and the `[audio monitoring: '%s']` prefix.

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

use crate::wasapi_period::{LEGACY_SHARED_BUFFER_HNS, SharedPeriodRange};

/// A line the probe logs. The host formats it with the C's `format` string and
/// the `[audio monitoring: '%s']` prefix, naming the monitor's source, so the
/// log text is the shipped text; `%s` in those strings is the C's
/// `__FUNCTION__`, which the host supplies.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Log {
    /// `"initialized low-latency WASAPI shared stream (%u frames @ %lu Hz)"`.
    LowLatency {
        /// `min_period`, the frames the shared stream was opened at.
        period_frames: u32,
        /// `wfex->nSamplesPerSec`, the device's rate.
        sample_rate: u32,
    },
    /// `"Failed to initialize: %08lX"`, the legacy `Initialize()`'s HRESULT.
    InitializeFailed { hr: i32 },
}

/// The C state the probe's rules run on. Each method is one call of
/// `wasapi-output-probe.c.h`, and the ones that read a COM object or the mix
/// format name that read.
pub trait Host {
    /// `IAudioClient3 *`. A handle is only ever the one `query_client3()`
    /// returned, which is why `release_client3()` takes it back.
    type Client3: Copy;

    /// `monitor->client->lpVtbl->QueryInterface(monitor->client,
    /// &IID_IAudioClient3, (void **)&client3)`: the interface, or `None` when
    /// the call failed or left the pointer NULL.
    fn query_client3(&mut self) -> Option<Self::Client3>;
    /// `client3->lpVtbl->GetSharedModeEnginePeriod(client3, wfex,
    /// &default_period, &fundamental_period, &min_period, &max_period)`.
    fn get_shared_mode_engine_period(&mut self, client3: Self::Client3)
    -> (i32, SharedPeriodRange);
    /// `client3->lpVtbl->InitializeSharedAudioStream(client3, 0,
    /// min_period, wfex, NULL)`.
    fn initialize_shared_audio_stream(&mut self, client3: Self::Client3, period_frames: u32)
    -> i32;
    /// `wfex->nSamplesPerSec`, which only the success line reads.
    fn sample_rate(&mut self) -> u32;
    /// `client3->lpVtbl->Release(client3)`.
    fn release_client3(&mut self, client3: Self::Client3);
    /// `monitor->client->lpVtbl->Initialize(monitor->client,
    /// AUDCLNT_SHAREMODE_SHARED, 0, buffer_hns, 0, wfex, NULL)`.
    fn initialize_legacy(&mut self, buffer_hns: i64) -> i32;
    /// `monitor->retry_wait != 0`: a failure to open the device is logged, and
    /// nothing has played since.
    fn is_retrying(&mut self) -> bool;
    /// `blog()` through the file's `warn()` and `info()` macros.
    fn log(&mut self, log: Log);
}

/// Initialises the monitor's shared stream, as one step of its open: whether it
/// is initialised. A failure is logged with its HRESULT.
///
/// It must not ask for a shorter buffer: see the module's note on #8000.
pub fn initialize_stream<H: Host>(host: &mut H) -> bool {
    let hr = host.initialize_legacy(LEGACY_SHARED_BUFFER_HNS);
    if hr < 0 {
        if !host.is_retrying() {
            host.log(Log::InitializeFailed { hr });
        }
        return false;
    }
    true
}
