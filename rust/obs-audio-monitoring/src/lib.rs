//! Rust port of `libobs/audio-monitoring/`.
//!
//! [`pulse_stream_flags`] is the safe core of
//! `audio-monitoring/pulse/pulseaudio-stream-flags.c.h`, [`pulse_format`]
//! that of `audio-monitoring/pulse/pulseaudio-monitor-format.c.h`, and
//! [`pulse_monitor`] that of `audio-monitoring/pulse/pulseaudio-monitor-steps.c.h`
//! (the monitor's open and write steps of `pulseaudio-output.c`),
//! [`pulse_context`] that of `audio-monitoring/pulse/pulseaudio-wrapper.c.h`
//! (the shared context, mainloop and stream wrappers every PulseAudio unit of
//! the monitoring code goes through), [`pulse_enum_devices`] that of
//! `audio-monitoring/pulse/pulseaudio-enum-devices.c.h` and
//! `audio-monitoring/pulse/pulseaudio-monitoring-available.c.h` (the sink
//! list the settings UI shows and the backend's constant answer),
//! [`monitor_delay`] that of `audio-monitoring/monitor-delay.c.h` (the stale
//! cut and the front packet's verdict of the WASAPI monitor's
//! `process_audio_delay()`) and `audio-monitoring/monitor-video-sync.c.h`
//! (its video stall tracker), [`speaker_layout`] that of
//! `audio-monitoring/monitor-speaker-layout.c.h` (the speaker layout the
//! WASAPI monitor resamples to), [`coreaudio_pacing`] that of
//! `audio-monitoring/osx/coreaudio-pacing.c.h` (the queue pacing of the
//! CoreAudio monitor's `coreaudio-output.c`), [`coreaudio_output`] that of
//! `audio-monitoring/osx/coreaudio-output.c.h` (the CoreAudio monitor's HAL
//! IOProc and AudioQueue paths, #7071), and [`coreaudio_devices`] that
//! of `audio-monitoring/osx/coreaudio-device-rules.c.h` (the device rules of
//! the CoreAudio monitoring device list, `coreaudio-enum-devices.c`),
//! [`coreaudio_enum_devices`] that of
//! `audio-monitoring/osx/coreaudio-enum-devices.c.h` and
//! `coreaudio-monitoring-available.c.h` (the CoreAudio monitor's device
//! enumeration, `devices_match()`, `get_desktop_default_id()` and its
//! availability answer), and [`null_monitoring`] that of
//! `audio-monitoring/null/null-audio-monitoring.c.h` (the backend Linux and
//! FreeBSD select without PulseAudio). Their C ABI shims live in [`ffi`].
//!
//! [`wasapi_monitor`] is the lifecycle half of the Windows WASAPI monitor,
//! `audio-monitoring/win32/wasapi-output.c.h` (#6800), and [`wasapi_probe`] the
//! `IAudioClient3` low-latency probe that half runs,
//! `audio-monitoring/win32/wasapi-output-probe.c.h`; [`wasapi_playback`] is its
//! playback half, `on_audio_playback()` and `process_audio_delay()` of the
//! same file, and [`wasapi_enum_devices`] is the monitor's device
//! enumeration, `audio-monitoring/win32/wasapi-enum-devices.c.h` (#7051).

#![deny(unsafe_code)]

#[allow(unsafe_code)]
pub mod contiguous_ring;
pub mod coreaudio_devices;
pub mod coreaudio_enum_devices;
pub mod coreaudio_hal;
pub mod coreaudio_output;
pub mod coreaudio_pacing;
pub mod linux_audio;
pub mod monitor_delay;
pub mod monitoring_mix;
#[allow(unsafe_code)]
pub mod monitoring_mix_outputs;
pub mod null_monitoring;
#[allow(unsafe_code)]
pub mod platform;
pub mod pulse_context;
pub mod pulse_enum_devices;
pub mod pulse_format;
pub mod pulse_monitor;
pub mod pulse_output;
pub mod pulse_stream_flags;
pub mod speaker_layout;
pub mod spsc_fifo;
#[allow(unsafe_code)]
pub mod triple_buffer;
pub mod wasapi_enum_devices;
pub mod wasapi_monitor;
pub mod wasapi_period;
pub mod wasapi_playback;
pub mod wasapi_probe;
pub mod wasapi_retry;

#[allow(unsafe_code)]
pub mod ffi;

pub use pulse_stream_flags::{Backlog, reset_on_sink_event, stream_flags};
