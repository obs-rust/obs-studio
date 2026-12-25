//! C ABI shims, one module per C file.

pub mod coreaudio_devices;
// The CoreAudio enumeration shims call the hidden `coreaudio_enum_*`
// adapter, which only libobs provides; a plugin staticlib reusing this
// crate must not carry them. libobs-rust turns on `libobs-adapters`.
#[cfg(all(target_os = "macos", feature = "libobs-adapters"))]
pub mod coreaudio_enum_devices;
pub mod coreaudio_pacing;
pub mod libpulse;
pub mod monitor_delay;
pub mod monitoring_mix;
pub mod null_monitoring;
pub mod pulse_context;
pub mod pulse_enum_devices;
pub mod pulse_format;
pub mod pulse_monitor;
mod pulse_monitor_state;
pub mod pulse_output;
mod pulse_stream;
pub mod pulse_stream_flags;
pub mod speaker_layout;
// The CoreAudio output shims call the macOS adapter (`coreaudio_out_*`) the
// same way, and only macOS defines the monitor through libobs: the pulse,
// null and WASAPI backends keep their own `audio_monitor_create/reset/destroy`
// and callbacks, so the module is macOS-only and behind `libobs-adapters`.
#[cfg(all(target_os = "macos", feature = "libobs-adapters"))]
pub mod coreaudio_output;

// The WASAPI shims call adapters that only libobs defines, hidden
// (`wasapi_enum_*`, `wasapi_monitor_*`, `wasapi_playback_*`,
// `wasapi_probe_*`). A plugin staticlib that reuses this crate (obs-asio's
// ring buffers) must not carry them: MSVC pulls their codegen unit into
// win-asio and the link fails (#7029). libobs-rust turns on
// `libobs-adapters`.
#[cfg(all(windows, feature = "libobs-adapters"))]
pub mod wasapi_enum_devices;
#[cfg(all(windows, feature = "libobs-adapters"))]
pub mod wasapi_monitor;
#[cfg(all(windows, feature = "libobs-adapters"))]
pub mod wasapi_playback;
#[cfg(all(windows, feature = "libobs-adapters"))]
pub mod wasapi_probe;
