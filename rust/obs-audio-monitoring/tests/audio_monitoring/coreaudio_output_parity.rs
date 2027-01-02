//! Tier 3 parity for the CoreAudio output monitor (#7071): the safe Rust
//! core against the unchanged
//! `libobs/audio-monitoring/osx/coreaudio-output.c.h` over the fake
//! CoreAudio, AudioQueue and CoreFoundation objects of
//! `oracle/coreaudio_output.c`, whose adapter the hybrid keeps is compiled
//! from the same header (`oracle/coreaudio_output_adapter.c`).
//!
//! Every scenario runs on both sides: the trace of the calls it made must be
//! identical call for call, so must the log lines, and so must the monitor
//! state it reached. `QUEUE_ENQUEUE_FAILS` is the one scenario the parity set
//! leaves out on purpose: the C's
//! `coreaudio_monitor_recover_failed_enqueue()` answers false and the Rust
//! pacing's answers true (`coreaudio_pacing::recover_failed_enqueue`), so the
//! failed enqueue's buffer and the fill loop after it differ by design. That
//! difference is characterized in the Tier 1 test
//! `fill_buffer_enqueue_failure_recovers`.
use core::ffi::c_char;
use std::ffi::CStr;
use std::sync::Mutex;

use obs_audio_monitoring::coreaudio_output::{
    Log, buffer_audio, create, destroy, on_audio_pause, on_audio_playback, reset,
};
use obs_c_oracle::coreaudio_output as oracle;

use super::coreaudio_fake::{BufferId, Fake, MonitorId, Source, SourceId};

/// The C's log text for one Rust [`Log`], so both sides' lines compare as
/// strings. `success()`'s line is `"%s: %s failed: %d"` over the function
/// name and the call it came from.
fn log_text(log: &Log) -> String {
    match *log {
        Log::EnqueueBufferFailed { status } => {
            format!("fill_buffer: AudioQueueEnqueueBuffer failed: {status}")
        }
        Log::FailedToEnqueueBuffer => "fill_buffer: Failed to enqueue buffer".to_string(),
        Log::QueueCreateFailed { status } => {
            format!("audio_monitor_init: AudioStreamBasicDescription failed: {status}")
        }
        Log::SetCurrentDeviceFailed { status } => {
            format!("audio_monitor_init: set current device failed: {status}")
        }
        Log::SetVolumeFailed { status } => {
            format!("audio_monitor_init: set volume failed: {status}")
        }
        Log::AllocateBufferFailed { status } => {
            format!("audio_monitor_init: allocation of buffer failed: {status}")
        }
        Log::InitMutexFailed => "audio_monitor_init: Failed to init mutex".to_string(),
        Log::CreateResamplerFailed => "audio_monitor_init: Failed to create resampler".to_string(),
        Log::StartFailed { status } => format!("audio_monitor_init: start failed: {status}"),
        Log::HalInitialized {
            channels,
            sample_rate,
        } => {
            format!(
                "coreaudio: initialized zero-copy HAL monitoring ({channels} ch @ {sample_rate:.0} Hz)"
            )
        }
    }
}

/// The monitor state both sides expose through the oracle's accessors.
#[derive(Debug, Default, PartialEq, Eq)]
struct State {
    channels: u32,
    use_hal: bool,
    hal_device_id: u32,
    hal_device_channels: u32,
    rings: u32,
    io_proc: bool,
    queue: bool,
    buffers: u32,
    resampler: bool,
    resampler_to_speakers: i32,
    resampler_from_speakers: i32,
    empty_buffers: usize,
    new_data: usize,
    buffer_size: usize,
    wait_size: usize,
    active: bool,
    paused: bool,
    ignored: bool,
}

/// What one scenario did, as either side sees it.
#[derive(Debug, PartialEq, Eq)]
struct Outcome {
    /// The calls the scenario made, in order.
    trace: Vec<String>,
    /// The lines the scenario logged, in order.
    logs: Vec<String>,
    /// Whether `audio_monitor_create()` returned a monitor.
    created: bool,
    state: State,
    /// The capture callbacks the source ends up with: the C's counter, which
    /// a remove without an add leaves negative.
    callbacks: i32,
    /// `obs->audio.monitors`' item count.
    registered: usize,
}

fn strings(count: usize, at: unsafe extern "C" fn(usize) -> *const c_char) -> Vec<String> {
    (0..count)
        .map(|index| {
            unsafe { CStr::from_ptr(at(index)) }
                .to_string_lossy()
                .into_owned()
        })
        .collect()
}

/// The C oracle (`oracle/coreaudio_output.c`) stores its fake objects, trace
/// buffer, and captured state in file-scope statics. Serialize all calls into
/// `oracle_coreaudio_out_run()` and its state getters so parallel test threads
/// cannot race on `fake_obs` / `fake_source`.
static ORACLE_LOCK: Mutex<()> = Mutex::new(());

fn oracle_outcome(scenario: i32) -> Outcome {
    let _guard = ORACLE_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    unsafe { oracle::oracle_coreaudio_out_run(scenario) };
    Outcome {
        trace: strings(
            unsafe { oracle::oracle_coreaudio_out_trace_len() },
            oracle::oracle_coreaudio_out_trace_at,
        ),
        logs: strings(
            unsafe { oracle::oracle_coreaudio_out_log_count() },
            oracle::oracle_coreaudio_out_log_at,
        ),
        created: unsafe { oracle::oracle_coreaudio_out_created() } != 0,
        state: State {
            channels: unsafe { oracle::oracle_coreaudio_out_channels() },
            use_hal: unsafe { oracle::oracle_coreaudio_out_use_hal() } != 0,
            hal_device_id: unsafe { oracle::oracle_coreaudio_out_hal_device_id() },
            hal_device_channels: unsafe { oracle::oracle_coreaudio_out_hal_device_channels() },
            rings: u32::try_from(unsafe { oracle::oracle_coreaudio_out_ring_count() }).unwrap_or(0),
            io_proc: unsafe { oracle::oracle_coreaudio_out_io_proc() } != 0,
            queue: unsafe { oracle::oracle_coreaudio_out_queue() } != 0,
            buffers: u32::try_from(unsafe { oracle::oracle_coreaudio_out_buffer_count() })
                .unwrap_or(0),
            resampler: unsafe { oracle::oracle_coreaudio_out_resampler() } != 0,
            resampler_to_speakers: unsafe { oracle::oracle_coreaudio_out_resampler_to_speakers() },
            resampler_from_speakers: unsafe {
                oracle::oracle_coreaudio_out_resampler_from_speakers()
            },
            empty_buffers: unsafe { oracle::oracle_coreaudio_out_empty_buffers() },
            new_data: unsafe { oracle::oracle_coreaudio_out_new_data() },
            buffer_size: unsafe { oracle::oracle_coreaudio_out_buffer_size() },
            wait_size: unsafe { oracle::oracle_coreaudio_out_wait_size() },
            active: unsafe { oracle::oracle_coreaudio_out_active() } != 0,
            paused: unsafe { oracle::oracle_coreaudio_out_paused() } != 0,
            ignored: unsafe { oracle::oracle_coreaudio_out_ignored() } != 0,
        },
        callbacks: unsafe { oracle::oracle_coreaudio_out_callbacks() },
        registered: unsafe { oracle::oracle_coreaudio_out_registered() },
    }
}

fn plain(fake: &mut Fake) -> SourceId {
    fake.add_source(Source::default())
}

/// The Rust side of one scenario: the monitor's state is the C's
/// `capture_state()` copy, taken before the destroy that unregisters and
/// releases the shell, and the trace is what the whole scenario left.
fn outcome(fake: &mut Fake, monitor: Option<MonitorId>, source: SourceId) -> Outcome {
    let state = match monitor {
        Some(m) => {
            let mon = fake.monitor(m);
            State {
                channels: mon.channels,
                use_hal: mon.use_hal,
                hal_device_id: mon.hal_device_id,
                hal_device_channels: mon.hal_device_channels,
                rings: u32::try_from(mon.hal_rings.iter().filter(|&&ring| ring).count())
                    .unwrap_or(0),
                io_proc: mon.io_proc,
                queue: mon.queue,
                buffers: u32::try_from(mon.buffers.iter().filter(|&&buf| buf).count()).unwrap_or(0),
                resampler: mon.resampler,
                resampler_to_speakers: mon.resampler_to.map_or(0, |r| r.speakers),
                resampler_from_speakers: mon.resampler_from.map_or(0, |r| r.speakers),
                empty_buffers: mon.empty_buffers.len() * core::mem::size_of::<BufferId>(),
                new_data: mon.new_data.len(),
                buffer_size: mon.buffer_size,
                wait_size: mon.wait_size,
                active: mon.active,
                paused: mon.paused,
                ignored: mon.ignore,
            }
        }
        None => State::default(),
    };

    destroy(fake, monitor);

    Outcome {
        trace: fake
            .trace
            .iter()
            .map(|event| (*event).to_string())
            .collect(),
        logs: fake.logs.iter().map(log_text).collect(),
        created: monitor.is_some(),
        state,
        callbacks: fake.sources[source].callbacks,
        registered: fake.registered.len(),
    }
}

/// One `create()` from a clean world, the extra calls the scenario makes
/// between the create and the capture, and the destroy after it.
fn created(fake: &mut Fake, source: SourceId, after: impl FnOnce(&mut Fake, MonitorId)) -> Outcome {
    match create(fake, source) {
        Some(m) => {
            after(fake, m);
            outcome(fake, Some(m), source)
        }
        None => outcome(fake, None, source),
    }
}

#[expect(
    clippy::too_many_lines,
    reason = "one arm per oracle scenario, each on its own fake world"
)]
fn rust_outcome(scenario: i32) -> Outcome {
    let mut fake = Fake::new();

    match scenario {
        oracle::CREATE_HAL_AND_DESTROY => {
            let s = plain(&mut fake);
            created(&mut fake, s, |_, _| {})
        }
        oracle::CREATE_QUEUE_AND_DESTROY => {
            fake.device_id = Some(b"dev-1");
            fake.translate_ok = false;
            let s = plain(&mut fake);
            created(&mut fake, s, |_, _| {})
        }
        oracle::SELF_MONITOR_IGNORED => {
            let src = Source {
                output_flags: obs_audio_monitoring::pulse_monitor::DO_NOT_SELF_MONITOR,
                settings_device_id: Some(b"default"),
                ..Source::default()
            };
            let s = fake.add_source(src);
            created(&mut fake, s, |_, _| {})
        }
        oracle::NO_DEVICE_ID => {
            fake.device_id = None;
            let s = plain(&mut fake);
            created(&mut fake, s, |_, _| {})
        }

        oracle::HAL_IO_PROC_FAILS => {
            fake.io_proc_create_status = -1;
            let s = plain(&mut fake);
            created(&mut fake, s, |_, _| {})
        }
        oracle::HAL_DEVICE_START_FAILS => {
            fake.device_start_status = -1;
            let s = plain(&mut fake);
            created(&mut fake, s, |_, _| {})
        }
        oracle::HAL_RING_CREATE_FAILS => {
            fake.ring_create_fails = Some(1);
            let s = plain(&mut fake);
            created(&mut fake, s, |_, _| {})
        }

        oracle::QUEUE_NEW_FAILS => {
            fake.stream_format_status = -1;
            fake.queue_new_status = -1;
            let s = plain(&mut fake);
            created(&mut fake, s, |_, _| {})
        }
        oracle::QUEUE_SET_DEVICE_FAILS => {
            fake.device_id = Some(b"dev-1");
            fake.translate_ok = false;
            fake.stream_format_status = -1;
            fake.set_device_status = -1;
            let s = plain(&mut fake);
            created(&mut fake, s, |_, _| {})
        }
        oracle::QUEUE_SET_VOLUME_FAILS => {
            fake.stream_format_status = -1;
            fake.set_volume_status = -1;
            let s = plain(&mut fake);
            created(&mut fake, s, |_, _| {})
        }
        oracle::QUEUE_ALLOCATE_FAILS => {
            fake.stream_format_status = -1;
            fake.allocate_buffer_fails = Some(1);
            let s = plain(&mut fake);
            created(&mut fake, s, |_, _| {})
        }
        oracle::QUEUE_RESAMPLER_FAILS => {
            fake.stream_format_status = -1;
            fake.resampler_create_ok = false;
            let s = plain(&mut fake);
            created(&mut fake, s, |_, _| {})
        }
        oracle::QUEUE_START_FAILS => {
            fake.stream_format_status = -1;
            fake.start_queue_status = -1;
            let s = plain(&mut fake);
            created(&mut fake, s, |_, _| {})
        }

        oracle::RESET_HAL => {
            let s = plain(&mut fake);
            created(&mut fake, s, reset)
        }

        oracle::HAL_PLAYBACK => {
            let s = plain(&mut fake);
            created(&mut fake, s, |fake, m| on_audio_playback(fake, m, s, ()))
        }
        oracle::HAL_PAUSE => {
            let s = plain(&mut fake);
            created(&mut fake, s, on_audio_pause)
        }
        oracle::QUEUE_PLAYBACK_AND_BUFFERS => {
            fake.device_id = Some(b"dev-1");
            fake.translate_ok = false;
            fake.stream_format_status = -1;
            fake.resample_frames = 5000;
            let s = plain(&mut fake);
            created(&mut fake, s, |fake, m| {
                on_audio_playback(fake, m, s, ());
                buffer_audio(fake, m, 1);
                buffer_audio(fake, m, 2);
                buffer_audio(fake, m, 3);
            })
        }

        oracle::HAL_MONO_FROM_STEREO_MIX => {
            fake.stream_format.channels = 1;
            let s = plain(&mut fake);
            created(&mut fake, s, |fake, m| {
                on_audio_playback(fake, m, s, ());
                on_audio_pause(fake, m);
            })
        }
        oracle::HAL_UNSUPPORTED_7CH_FALLS_BACK => {
            fake.stream_format.channels = 7;
            let s = plain(&mut fake);
            created(&mut fake, s, |_, _| {})
        }
        oracle::HAL_MONO_IO_PROC_FAILS_FALLBACK => {
            fake.stream_format.channels = 1;
            fake.io_proc_create_status = -1;
            let s = plain(&mut fake);
            created(&mut fake, s, |_, _| {})
        }
        oracle::CREATE_RETRIES_ON_DEVICE_CHANGE => {
            fake.device_id = Some(b"dev-1");
            fake.change_device_on("cfstring_create", Some(b"dev-2"));
            let s = plain(&mut fake);
            created(&mut fake, s, |_, _| {})
        }
        oracle::RESET_EXHAUSTS_ON_DEVICE_CHANGE => {
            fake.device_id = Some(b"dev-1");
            fake.translate_ok = false;
            fake.stream_format_status = -1;
            let s = plain(&mut fake);
            created(&mut fake, s, |fake, m| {
                for id in [
                    b"dev-2".as_slice(),
                    b"dev-3".as_slice(),
                    b"dev-4".as_slice(),
                    b"dev-5".as_slice(),
                    b"dev-6".as_slice(),
                    b"dev-7".as_slice(),
                    b"dev-8".as_slice(),
                    b"dev-9".as_slice(),
                    b"dev-10".as_slice(),
                    b"dev-11".as_slice(),
                    b"dev-12".as_slice(),
                    b"dev-13".as_slice(),
                    b"dev-14".as_slice(),
                    b"dev-15".as_slice(),
                    b"dev-16".as_slice(),
                    b"dev-17".as_slice(),
                ] {
                    fake.change_device_on("cfstring_create", Some(id));
                }
                reset(fake, m);
            })
        }

        other => panic!("unknown scenario {other}"),
    }
}

#[test]
fn every_scenario_matches_the_c_oracle() {
    let scenarios = [
        oracle::CREATE_HAL_AND_DESTROY,
        oracle::CREATE_QUEUE_AND_DESTROY,
        oracle::SELF_MONITOR_IGNORED,
        oracle::NO_DEVICE_ID,
        oracle::HAL_IO_PROC_FAILS,
        oracle::HAL_DEVICE_START_FAILS,
        oracle::HAL_RING_CREATE_FAILS,
        oracle::QUEUE_NEW_FAILS,
        oracle::QUEUE_SET_DEVICE_FAILS,
        oracle::QUEUE_SET_VOLUME_FAILS,
        oracle::QUEUE_ALLOCATE_FAILS,
        oracle::QUEUE_RESAMPLER_FAILS,
        oracle::QUEUE_START_FAILS,
        oracle::RESET_HAL,
        oracle::HAL_PLAYBACK,
        oracle::HAL_PAUSE,
        oracle::QUEUE_PLAYBACK_AND_BUFFERS,
        oracle::HAL_MONO_FROM_STEREO_MIX,
        oracle::HAL_UNSUPPORTED_7CH_FALLS_BACK,
        oracle::HAL_MONO_IO_PROC_FAILS_FALLBACK,
        oracle::CREATE_RETRIES_ON_DEVICE_CHANGE,
        oracle::RESET_EXHAUSTS_ON_DEVICE_CHANGE,
        // oracle::QUEUE_ENQUEUE_FAILS is left out on purpose: see the module
        // docs, the C's and the Rust pacing's recovery answers differ.
    ];

    for scenario in scenarios {
        let expected = oracle_outcome(scenario);
        let actual = rust_outcome(scenario);
        assert_eq!(actual, expected, "scenario {scenario}");
    }
}

#[test]
fn hal_channel_mapping_scenarios_match_expected_layout_and_oracle() {
    let mono = oracle_outcome(oracle::HAL_MONO_FROM_STEREO_MIX);
    assert_eq!(rust_outcome(oracle::HAL_MONO_FROM_STEREO_MIX), mono);
    assert!(mono.state.use_hal);
    assert_eq!(mono.state.channels, 1);
    assert_eq!(mono.state.rings, 1);
    assert_eq!(mono.state.resampler_from_speakers, 2);
    assert_eq!(mono.state.resampler_to_speakers, 1);

    let fallback = oracle_outcome(oracle::HAL_UNSUPPORTED_7CH_FALLS_BACK);
    assert_eq!(
        rust_outcome(oracle::HAL_UNSUPPORTED_7CH_FALLS_BACK),
        fallback
    );
    assert!(!fallback.state.use_hal);
    assert!(fallback.state.queue);
    assert_eq!(fallback.state.channels, 2);
    assert_eq!(fallback.state.resampler_to_speakers, 2);

    let io_fail = oracle_outcome(oracle::HAL_MONO_IO_PROC_FAILS_FALLBACK);
    assert_eq!(
        rust_outcome(oracle::HAL_MONO_IO_PROC_FAILS_FALLBACK),
        io_fail
    );
    assert!(!io_fail.state.use_hal);
    assert!(io_fail.state.queue);
    assert_eq!(io_fail.state.channels, 2);
    assert_eq!(io_fail.state.resampler_to_speakers, 2);
}
