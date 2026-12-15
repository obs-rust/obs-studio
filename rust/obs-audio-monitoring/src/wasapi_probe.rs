//! Safe core of the Windows WASAPI audio monitor's `IAudioClient3` low-latency
//! probe (#6800, unit B): the block
//! `libobs/audio-monitoring/win32/wasapi-output-probe.c.h` runs between the
//! endpoint's mix format and the resampler.
//!
//! The probe asks the client for `IAudioClient3`, reads the engine's
//! shared-mode period range, initialises the shared stream at the range's
//! minimum period and, whenever any of that does not happen, falls back to the
//! legacy one-second `IAudioClient::Initialize()` in shared mode. The
//! interface is released after the attempt and before the fallback, so every
//! path that got it gives it back; the success line is logged before the
//! release, and the fallback's failure line is the only other thing it logs.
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
//! The order is the C's:
//!
//! - [`initialize_stream()`] asks for `IAudioClient3`; without it, nothing else
//!   of the probe runs and the legacy `Initialize()` is the only stream
//!   initialisation.
//! - `GetSharedModeEnginePeriod()` fills the range. Its HRESULT and a minimum
//!   period of 0 are the C's one gate: either way the range is unusable.
//! - `InitializeSharedAudioStream()` at `min_frames` is the low-latency stream.
//!   Success logs the line and skips the fallback.
//! - the interface is released whether or not the stream opened.
//! - the fallback is `Initialize(..., 10000000, 0, ...)`, the C's one second of
//!   buffer; its failure logs `Failed to initialize:` and reports `false`.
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
    /// `blog()` through the file's `warn()` and `info()` macros.
    fn log(&mut self, log: Log);
}

/// The `IAudioClient3` probe and its legacy fallback, as one step of the
/// monitor's open: whether the stream is initialised.
///
/// The C's `low_latency_initialized` is this function's `low_latency`: every
/// branch that does not set it reaches the fallback, and the fallback is the
/// only path that can report a failed stream.
pub fn initialize_stream<H: Host>(host: &mut H) -> bool {
    let mut low_latency = false;

    if let Some(client3) = host.query_client3() {
        let (hr3, period) = host.get_shared_mode_engine_period(client3);
        // `SUCCEEDED(hr3) && min_period > 0`: an engine period of 0 frames is
        // no period to open the shared stream at, whatever the call answered.
        if hr3 >= 0 && period.min_frames > 0 {
            let hr3 = host.initialize_shared_audio_stream(client3, period.min_frames);
            if hr3 >= 0 {
                low_latency = true;
                // Read before the log, so the host is borrowed once.
                let sample_rate = host.sample_rate();
                host.log(Log::LowLatency {
                    period_frames: period.min_frames,
                    sample_rate,
                });
            }
        }
        // Every path that got the interface gives it back, and the success
        // line is already out: the C releases after the log.
        host.release_client3(client3);
    }

    if !low_latency {
        let hr = host.initialize_legacy(LEGACY_SHARED_BUFFER_HNS);
        if hr < 0 {
            host.log(Log::InitializeFailed { hr });
            return false;
        }
    }

    true
}
