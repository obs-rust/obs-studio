//! Tests for `obs-audio-monitoring`, part of the core category binary
//! (`obs-tests-core`).

mod coreaudio_devices;
mod coreaudio_devices_parity;
mod coreaudio_enum_fake;
mod coreaudio_enum_parity;
mod coreaudio_fake;
mod coreaudio_hal;
mod coreaudio_output;
mod coreaudio_output_parity;
mod coreaudio_pacing;
mod coreaudio_pacing_parity;
mod linux_audio;
mod mirrored_ring;
mod monitor_delay;
mod monitor_delay_parity;
mod monitoring_mix;
mod monitoring_mix_outputs;
mod monitoring_mix_period;
mod null_monitoring;
mod null_monitoring_parity;
mod pulse_backlog;
mod pulse_context;
// The shims the oracle compares against call the C adapter, which only Linux
// and FreeBSD with PulseAudio monitoring compile (obs-data's dev-dependency
// asks for the feature; this crate's `ffi::pulse_context` is empty elsewhere).
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
mod pulse_context_parity;
mod pulse_enum_devices;
mod pulse_enum_devices_parity;
mod pulse_enum_fake;
mod pulse_flags;
mod pulse_format;
mod pulse_format_parity;
mod pulse_monitor;
mod pulse_monitor_parity;
mod pulse_output;
mod pulse_output_fake;
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
mod pulse_output_oracle_libobs;
mod pulse_parity;
// The shims the oracle compares against call the C adapter, which only Linux
// and FreeBSD with PulseAudio monitoring compile.
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
mod pulse_output_parity;
mod speaker_layout;
mod speaker_layout_parity;
mod spsc_fifo;
mod triple_buffer;
mod video_sync;
mod video_sync_parity;
mod wasapi_enum_devices;
mod wasapi_enum_devices_parity;
mod wasapi_enum_fake;
mod wasapi_fake;
mod wasapi_monitor;
mod wasapi_monitor_parity;
mod wasapi_period;
mod wasapi_playback;
mod wasapi_playback_parity;
mod wasapi_probe;
mod wasapi_probe_fake;
mod wasapi_probe_parity;
