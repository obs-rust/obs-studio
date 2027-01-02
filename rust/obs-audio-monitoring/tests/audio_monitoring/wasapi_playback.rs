//! Tier 1 tests for `obs_audio_monitoring::wasapi_playback`: the playback half
//! of `libobs/audio-monitoring/win32/wasapi-output.c.h`, its two functions
//! `process_audio_delay()` and `on_audio_playback()`.
//!
//! Every test drives the fake host (`wasapi_fake.rs`) over one of the C's own
//! playback scenarios, `enum oracle_wasapi_playback_scenario`: the calls the
//! core made, the queue and the stall count it left behind, and the frames and
//! samples it wrote. [`setup()`] and [`call()`] are the same driver the Tier 3
//! parity test (`wasapi_playback_parity.rs`) runs both sides of, so a scenario
//! here is the scenario there.

use std::ptr;

use obs_audio_monitoring::wasapi_monitor::{self, Host as MonitorHost, Log};
use obs_audio_monitoring::wasapi_playback::{self, Audio, EPSILON, StreamCall, close_float};
use obs_audio_monitoring::wasapi_retry::Retry;

use super::wasapi_fake::{Endpoint, Fake, MonitorId, Packet, Source, SourceId};
use super::wasapi_probe_fake::E_FAIL;

/// One second, which is also the time the fake's clock starts at.
const SECOND: u64 = 1_000_000_000;

/// One playback scenario, numbered as `enum oracle_wasapi_playback_scenario`
/// in `oracle/wasapi_output_host.h`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Scenario {
    /// 0: a source with no video plays every packet straight to the device.
    Play = 0,
    /// 1: the same, with the source's volume at 0.5.
    Volume = 1,
    /// 2: the same, with the volume within `EPSILON` of 1.
    VolumeWithinEpsilon = 2,
    /// 3: another thread holds the playback lock.
    TryLockFails = 3,
    /// 4: the source is being deactivated (`activate_refs` 0).
    NoActivateRefs = 4,
    /// 5: `audio_resampler_resample()` fails.
    ResampleFails = 5,
    /// 6: `GetCurrentPadding()` fails.
    PaddingFails = 6,
    /// 7: `GetBuffer()` fails.
    GetBufferFails = 7,
    /// 8: `ReleaseBuffer()` fails.
    ReleaseBufferFails = 8,
    /// 9: an unbuffered, decoupled source with video: no delay queue.
    Decoupled = 9,
    /// 10: the audio runs 100 ms ahead of the video.
    Hold = 10,
    /// 11: the front packet drags and the new one is behind it.
    Drag = 11,
    /// 12: the queue is stale and is cleared first.
    Stale = 12,
    /// 13: the video has stood still for 100 ms and one packet.
    Stalled = 13,
    /// 14: `GetBuffer()` fails again, and the loss is logged already.
    GetBufferFailsAgain = 14,
    /// 15: a packet plays after a logged loss.
    PlaysAgain = 15,
    /// 16: the device could not be opened, and the wait is not over.
    Waits = 16,
    /// 17: the first try to open the device after a loss fails.
    OpenFails = 17,
    /// 18: the wait is over, and the next try fails too.
    OpenFailsAgain = 18,
}

// The oracle's numbering: only the Tier 3 parity test
// (`wasapi_playback_parity.rs`, `#![cfg(windows)]`) reads it, so it is absent
// on the other hosts where the Tier 1 cases still build this enum.
#[cfg(windows)]
impl Scenario {
    /// The oracle's `int` for this scenario.
    pub(crate) const fn as_i32(self) -> i32 {
        self as i32
    }

    /// Every scenario, in the oracle's order.
    pub(crate) const ALL: [Self; 19] = [
        Self::Play,
        Self::Volume,
        Self::VolumeWithinEpsilon,
        Self::TryLockFails,
        Self::NoActivateRefs,
        Self::ResampleFails,
        Self::PaddingFails,
        Self::GetBufferFails,
        Self::ReleaseBufferFails,
        Self::Decoupled,
        Self::Hold,
        Self::Drag,
        Self::Stale,
        Self::Stalled,
        Self::GetBufferFailsAgain,
        Self::PlaysAgain,
        Self::Waits,
        Self::OpenFails,
        Self::OpenFailsAgain,
    ];
}

/// The packet's planes: the fake's resampler writes the call's own buffer, so
/// the callback is handed one silent plane.
const PLANES: [*mut u8; 1] = [ptr::null_mut()];

/// The audio the callback is handed: one plane, 1024 frames, and the timestamp
/// every scenario starts from.
fn audio() -> Audio<'static> {
    Audio {
        planes: &PLANES,
        frames: 1024,
        timestamp: 1_000_000_000,
    }
}

/// A packet already in the delay queue: 64 frames of the fake's ramp, which is
/// what `audio_resampler_resample()` would have produced for it.
fn queued_packet(channels: u32, ts: u64) -> Packet {
    let samples = 64 * channels as usize;
    Packet {
        ts,
        frames: 64,
        samples: (1..=samples).map(|sample| sample as f32).collect(),
    }
}

/// The host a scenario runs on: a source, a monitor with a live stream
/// (`client`, `render` and `resampler` set, 48 kHz stereo) and the scenario's
/// own knobs.
pub(crate) fn setup(scenario: Scenario) -> (Fake, SourceId, MonitorId) {
    let mut fake = Fake::new();
    let source = fake.add_source(Source::default());
    let monitor = MonitorHost::new_monitor(&mut fake);
    {
        let m = fake.monitor_mut(monitor);
        m.source = Some(source);
        m.client = true;
        m.render = true;
        m.resampler = true;
        m.sample_rate = 48_000;
        m.channels = 2;
        m.device_id = Some(b"default".to_vec());
    }

    match scenario {
        Scenario::Play => {}
        Scenario::Volume => fake.source_mut(source).user_volume = 0.5,
        Scenario::VolumeWithinEpsilon => fake.source_mut(source).user_volume = 1.0 + 5e-5,
        Scenario::TryLockFails => fake.playback_try_lock = false,
        Scenario::NoActivateRefs => fake.source_mut(source).activate_refs = 0,
        Scenario::ResampleFails => fake.playback_resample = false,
        Scenario::PaddingFails => fake.playback_padding = E_FAIL,
        Scenario::GetBufferFails => fake.playback_get_buffer = E_FAIL,
        Scenario::ReleaseBufferFails => fake.playback_release_buffer = E_FAIL,
        Scenario::Decoupled => {
            fake.monitor_mut(monitor).source_has_video = true;
            fake.source_mut(source).async_unbuffered = true;
            fake.source_mut(source).async_decoupled = true;
        }
        Scenario::Hold => {
            fake.monitor_mut(monitor).source_has_video = true;
            fake.source_mut(source).last_frame_ts = 900_000_000;
        }
        Scenario::Drag => {
            fake.monitor_mut(monitor).source_has_video = true;
            fake.source_mut(source).last_frame_ts = 1_000_000_000;
            let packet = queued_packet(2, 800_000_000);
            fake.monitor_mut(monitor).delay_buffer.push_back(packet);
        }
        Scenario::Stale => {
            fake.monitor_mut(monitor).source_has_video = true;
            fake.source_mut(source).last_frame_ts = 1_000_000_000;
            fake.playback_now_ns = 1_000_000_001;
            let packet = queued_packet(2, 700_000_000);
            fake.monitor_mut(monitor).delay_buffer.push_back(packet);
        }
        Scenario::Stalled => {
            fake.monitor_mut(monitor).source_has_video = true;
            fake.source_mut(source).last_frame_ts = 500_000_000;
            let m = fake.monitor_mut(monitor);
            m.prev_video_ts = 500_000_000;
            m.time_since_prev = 100_000_001;
        }
        Scenario::GetBufferFailsAgain => {
            fake.playback_get_buffer = E_FAIL;
            fake.monitor_mut(monitor).stream_lost = true;
        }
        Scenario::PlaysAgain => {
            let m = fake.monitor_mut(monitor);
            m.stream_lost = true;
            m.retry = Retry {
                wait_ns: 4 * SECOND,
                at_ns: SECOND,
            };
        }
        Scenario::Waits | Scenario::OpenFails | Scenario::OpenFailsAgain => {
            fake.default_endpoint = E_FAIL;
            let m = fake.monitor_mut(monitor);
            m.client = false;
            m.render = false;
            m.resampler = false;
            m.stream_lost = true;
            m.retry = match scenario {
                Scenario::Waits => Retry {
                    wait_ns: SECOND,
                    at_ns: SECOND + 1,
                },
                Scenario::OpenFails => Retry::NONE,
                _ => Retry {
                    wait_ns: SECOND,
                    at_ns: SECOND,
                },
            };
        }
    }

    (fake, source, monitor)
}

/// One scenario's packet, as the capture callback receives it.
pub(crate) fn call(fake: &mut Fake, monitor: MonitorId, source: SourceId) {
    wasapi_playback::on_audio_playback(fake, monitor, source, audio());
}

/// The floats one call's resample produces: `frames * channels`.
const RESAMPLED: usize = 128;
/// Their sum: `1 + 2 + ... + 128`.
const RESAMPLED_SUM: f64 = 8256.0;

/// The trace of a playback call that loses the stream: the monitor keeps its
/// source and its format but drops everything it opened.
const FREE_FOR_RECONNECT: [&str; 7] = [
    "stop",
    "release_render",
    "stop",
    "release_client",
    "resampler_destroy",
    "deque_free",
    "buffer_free",
];

#[test]
fn a_packet_plays_straight_to_the_device() {
    let (mut fake, source, monitor) = setup(Scenario::Play);

    call(&mut fake, monitor, source);

    assert_eq!(
        fake.trace,
        vec![
            "resample",
            "get_current_padding",
            "get_buffer",
            "release_buffer"
        ]
    );
    assert_eq!(fake.playback_output_frames, 64);
    assert_eq!(fake.playback_output_checksum, RESAMPLED_SUM);
    // The call's locals are given back, the monitor keeps its stream and its
    // queue and the lock is released.
    assert!(fake.playbacks.is_empty());
    let m = fake.monitor(monitor);
    assert!(m.client);
    assert!(m.render);
    assert!(m.resampler);
    assert!(!m.locked);
    assert!(m.delay_buffer.is_empty());
    assert!(m.buf.is_empty());
    assert_eq!(m.last_recv_time, 0, "no video, so no delay queue");
}

#[test]
fn a_volume_off_one_is_applied_and_one_within_epsilon_is_not() {
    let (mut quiet, quiet_source, quiet_monitor) = setup(Scenario::Volume);
    call(&mut quiet, quiet_monitor, quiet_source);
    assert_eq!(
        quiet.trace,
        vec![
            "resample",
            "get_current_padding",
            "get_buffer",
            "release_buffer"
        ]
    );
    assert_eq!(quiet.playback_output_checksum, RESAMPLED_SUM / 2.0);

    // `close_float(vol, 1.0f, EPSILON)` is `fabsf(vol - 1.0f) <= 1e-4f`: 5e-5
    // is inside it, so the packet plays unattenuated.
    let (mut plain, plain_source, plain_monitor) = setup(Scenario::VolumeWithinEpsilon);
    call(&mut plain, plain_monitor, plain_source);
    assert_eq!(plain.playback_output_checksum, RESAMPLED_SUM);
}

#[test]
fn a_held_lock_returns_before_anything_is_read() {
    let (mut fake, source, monitor) = setup(Scenario::TryLockFails);

    call(&mut fake, monitor, source);

    // The C returns at the failed `TryAcquireSRWLockExclusive()`: no unlock,
    // no locals, nothing read.
    assert!(fake.trace.is_empty());
    assert!(fake.playbacks.is_empty());
    assert!(!fake.monitor(monitor).locked);
    assert_eq!(fake.playback_output_frames, 0);
}

#[test]
fn an_inactive_source_unlocks_and_plays_nothing() {
    let (mut fake, source, monitor) = setup(Scenario::NoActivateRefs);

    call(&mut fake, monitor, source);

    // `activate_refs == 0` is the C's `goto unlock` before the locals exist.
    assert!(fake.trace.is_empty());
    assert!(fake.playbacks.is_empty());
    assert!(!fake.monitor(monitor).locked);
}

#[test]
fn a_failed_resample_unlocks_and_drops_the_call() {
    let (mut fake, source, monitor) = setup(Scenario::ResampleFails);

    call(&mut fake, monitor, source);

    // The locals exist, so `unlock` destroys them; the stream is kept.
    assert_eq!(fake.trace, vec!["resample"]);
    assert!(fake.playbacks.is_empty());
    let m = fake.monitor(monitor);
    assert!(!m.locked);
    assert!(m.client);
    assert_eq!(fake.playback_output_frames, 0);
}

#[test]
fn a_failed_padding_read_drops_the_stream_for_a_reconnect() {
    let (mut fake, source, monitor) = setup(Scenario::PaddingFails);

    call(&mut fake, monitor, source);

    assert_eq!(
        fake.trace,
        [
            &["resample", "get_current_padding", "log"][..],
            &FREE_FOR_RECONNECT[..]
        ]
        .concat()
    );
    let m = fake.monitor(monitor);
    assert!(!m.client);
    assert!(!m.render);
    assert!(!m.resampler);
    assert!(!m.locked);
    assert!(fake.playbacks.is_empty());
    assert_eq!(fake.playback_output_frames, 0);
}

#[test]
fn a_failed_get_buffer_drops_the_stream_for_a_reconnect() {
    let (mut fake, source, monitor) = setup(Scenario::GetBufferFails);

    call(&mut fake, monitor, source);

    assert_eq!(
        fake.trace,
        [
            &["resample", "get_current_padding", "get_buffer", "log"][..],
            &FREE_FOR_RECONNECT[..]
        ]
        .concat()
    );
    let m = fake.monitor(monitor);
    assert!(!m.client);
    assert!(!m.render);
    assert!(!m.resampler);
    assert!(!m.locked);
    assert_eq!(fake.playback_output_frames, 0);
}

#[test]
fn a_failed_release_buffer_drops_the_stream_for_a_reconnect() {
    let (mut fake, source, monitor) = setup(Scenario::ReleaseBufferFails);

    call(&mut fake, monitor, source);

    assert_eq!(
        fake.trace,
        [
            &[
                "resample",
                "get_current_padding",
                "get_buffer",
                "release_buffer",
                "log"
            ][..],
            &FREE_FOR_RECONNECT[..]
        ]
        .concat()
    );
    // The frames were written before the release failed.
    assert_eq!(fake.playback_output_frames, 64);
    assert_eq!(fake.playback_output_checksum, RESAMPLED_SUM);
    let m = fake.monitor(monitor);
    assert!(!m.client);
    assert!(!m.render);
    assert!(!m.resampler);
    assert!(!m.locked);
}

/// The buffer the stream asks for has room for the source's blocks (#8000).
#[test]
fn the_buffer_is_larger_than_one_block() {
    const BLOCKS: usize = 10;
    let mut fake = Fake::new();
    fake.playback_resample_frames = 1024;
    fake.endpoint = Some(Endpoint::default());
    let source = fake.add_source(Source::default());
    let monitor = MonitorHost::new_monitor(&mut fake);
    fake.monitor_mut(monitor).source = Some(source);
    fake.monitor_mut(monitor).device_id = Some(b"default".to_vec());

    for _ in 0..BLOCKS {
        call(&mut fake, monitor, source);
    }

    assert_eq!(
        (
            fake.count("release_buffer"),
            fake.count("initialize_stream")
        ),
        (BLOCKS, 1),
        "blocks played, streams opened"
    );
    assert_eq!(fake.playback_output_frames, 1024);
}

#[test]
fn a_logged_loss_is_not_logged_again_and_a_played_packet_ends_it() {
    let (mut fake, source, monitor) = setup(Scenario::GetBufferFailsAgain);
    call(&mut fake, monitor, source);
    assert!(fake.playback_logs.is_empty());
    assert!(fake.monitor(monitor).stream_lost);
    assert!(!fake.monitor(monitor).client);

    let (mut fake, source, monitor) = setup(Scenario::PlaysAgain);
    call(&mut fake, monitor, source);
    assert!(fake.playback_logs.is_empty());
    assert_eq!(fake.plays_again_logs, 1);
    assert!(!fake.monitor(monitor).stream_lost);
    assert_eq!(fake.monitor(monitor).retry, Retry::NONE);
}

#[test]
fn a_lost_stream_is_logged_once_until_a_packet_plays() {
    let mut fake = Fake::new();
    let source = fake.add_source(Source::default());
    let monitor = MonitorHost::new_monitor(&mut fake);
    fake.monitor_mut(monitor).source = Some(source);
    fake.monitor_mut(monitor).device_id = Some(b"default".to_vec());

    // Three packets in a row lose the stream: one line.
    fake.playback_get_buffer = E_FAIL;
    for _ in 0..3 {
        call(&mut fake, monitor, source);
        fake.playback_now_ns += 60 * SECOND;
    }
    assert_eq!(fake.playback_logs, vec![(StreamCall::GetBuffer, E_FAIL)]);

    // A packet that is not written says nothing about the stream.
    fake.playback_get_buffer = 0;
    fake.playback_resample = false;
    call(&mut fake, monitor, source);
    assert!(fake.monitor(monitor).stream_lost);

    // One plays, so the next loss is news.
    fake.playback_resample = true;
    call(&mut fake, monitor, source);
    assert!(!fake.monitor(monitor).stream_lost);
    fake.playback_padding = E_FAIL;
    call(&mut fake, monitor, source);
    fake.playback_padding = 0;
    call(&mut fake, monitor, source);
    fake.playback_release_buffer = E_FAIL;
    call(&mut fake, monitor, source);
    assert_eq!(
        fake.playback_logs,
        vec![
            (StreamCall::GetBuffer, E_FAIL),
            (StreamCall::GetCurrentPadding, E_FAIL),
            (StreamCall::ReleaseBuffer, E_FAIL),
        ]
    );
}

/// Runs the capture callback every 10 ms for `seconds` and returns the times,
/// in seconds, at which it tried to open the device.
fn opens_in(fake: &mut Fake, monitor: MonitorId, source: SourceId, seconds: u64) -> Vec<f64> {
    let start = fake.playback_now_ns;
    let mut opens = Vec::new();
    while fake.playback_now_ns < start + seconds * SECOND {
        let before = fake.trace.len();
        call(fake, monitor, source);
        if fake.trace[before..].contains(&"create_enumerator") {
            opens.push((fake.playback_now_ns - start) as f64 / SECOND as f64);
        }
        fake.playback_now_ns += SECOND / 100;
    }
    opens
}

/// A monitor that plays, and loses its device for good.
fn lost_monitor() -> (Fake, SourceId, MonitorId) {
    let mut fake = Fake::new();
    let source = fake.add_source(Source::default());
    let monitor = wasapi_monitor::create(&mut fake, source).expect("the device is there");
    call(&mut fake, monitor, source);
    fake.clear_trace();
    fake.playback_padding = E_FAIL;
    (fake, source, monitor)
}

#[test]
fn a_missing_device_is_tried_after_one_second_and_then_less_often() {
    let (mut fake, source, monitor) = lost_monitor();
    fake.default_endpoint = E_FAIL;

    let opens = opens_in(&mut fake, monitor, source, 100);

    // The loss, one try at the next packet, then after 1, 2, 4, 8, 16, 30 s.
    assert_eq!(
        opens,
        vec![0.01, 1.01, 3.01, 7.01, 15.01, 31.01, 61.01, 91.01]
    );
    // The loss and its reason, each once.
    assert_eq!(
        fake.playback_logs,
        vec![(StreamCall::GetCurrentPadding, E_FAIL)]
    );
    assert_eq!(fake.logs.len(), 1, "{:?}", fake.logs);
    assert_eq!(fake.logs[0].1, Log::GetDevice { hr: E_FAIL });

    // The device is back: the next try plays, and that is logged once.
    fake.default_endpoint = 0;
    fake.playback_padding = 0;
    assert_eq!(opens_in(&mut fake, monitor, source, 60).len(), 1);
    assert_eq!(fake.plays_again_logs, 1);
    assert_eq!(fake.monitor(monitor).retry, Retry::NONE);
}

#[test]
fn opens_in_scales_linearly_with_trace_length() {
    let (mut fake, source, monitor) = lost_monitor();
    fake.default_endpoint = E_FAIL;

    let opens = opens_in(&mut fake, monitor, source, 10);
    assert_eq!(opens, vec![0.01, 1.01, 3.01, 7.01]);
    let steps = fake.trace_scan_steps();
    let budget = fake.trace.len().saturating_mul(4);
    assert!(
        steps <= budget,
        "opens_in scanned {steps} trace entries for a trace of length {} (budget {budget})",
        fake.trace.len()
    );
}

#[test]
fn an_explicit_endpoint_that_fails_to_activate_keeps_trying_and_recovers() {
    let mut fake = Fake::new();
    fake.device_id = Some(b"speaker-id");
    let source = fake.add_source(Source::default());
    let monitor =
        wasapi_monitor::create(&mut fake, source).expect("the explicit endpoint is there");
    call(&mut fake, monitor, source);
    assert_eq!(fake.playback_output_frames, 64);
    assert!(fake.monitor(monitor).client);
    assert_eq!(fake.count("get_default_endpoint"), 0);
    assert_eq!(fake.count("get_device"), 1);
    fake.clear_trace();
    fake.playback_output_frames = 0;

    // The stream is lost, and from then on the explicit endpoint is found by
    // GetDevice() but Activate() fails on every try.
    fake.playback_padding = E_FAIL;
    fake.activate = E_FAIL;
    let opens = opens_in(&mut fake, monitor, source, 40);

    // The loss, one try at the next packet, then after 1, 2, 4, 8, 16 s.
    assert_eq!(opens, vec![0.01, 1.01, 3.01, 7.01, 15.01, 31.01]);
    // Every try asked for the explicit endpoint, never the default one.
    assert_eq!(fake.count("get_device"), 6);
    assert_eq!(fake.count("get_default_endpoint"), 0);
    assert_eq!(fake.count("activate"), 6);
    // The loss and the first failed Activate, each once; no other endpoint is
    // tried in between.
    assert_eq!(
        fake.playback_logs,
        vec![(StreamCall::GetCurrentPadding, E_FAIL)]
    );
    assert_eq!(fake.logs.len(), 1, "{:?}", fake.logs);
    assert_eq!(fake.logs[0].1, Log::Activate { hr: E_FAIL });
    assert!(!fake.monitor(monitor).client);
    assert_eq!(fake.playback_output_frames, 0);

    // Activate() works again: after the last wait the explicit endpoint opens
    // by itself, plays, and ends the wait.
    fake.activate = 0;
    fake.playback_padding = 0;
    assert_eq!(opens_in(&mut fake, monitor, source, 30).len(), 1);
    assert_eq!(fake.count("get_default_endpoint"), 0);
    assert_eq!(fake.count("get_device"), 7);
    assert_eq!(fake.plays_again_logs, 1);
    assert_eq!(fake.monitor(monitor).retry, Retry::NONE);
    assert!(fake.monitor(monitor).client);
    assert_eq!(fake.playback_output_frames, 64);
}

#[test]
fn a_device_that_opens_but_refuses_every_packet_is_left_alone_too() {
    let (mut fake, source, monitor) = lost_monitor();
    fake.playback_padding = 0;
    fake.playback_get_buffer = E_FAIL;

    let opens = opens_in(&mut fake, monitor, source, 60);

    // Every try opens the device, so only a packet that plays may end the wait.
    assert_eq!(opens, vec![0.01, 1.01, 3.01, 7.01, 15.01, 31.01]);
    assert_eq!(fake.playback_logs, vec![(StreamCall::GetBuffer, E_FAIL)]);
    assert!(fake.logs.is_empty());
    assert_eq!(fake.plays_again_logs, 0);
}

#[test]
fn a_packet_during_the_wait_only_reads_the_clock() {
    let (mut fake, source, monitor) = setup(Scenario::Waits);
    call(&mut fake, monitor, source);
    assert_eq!(fake.trace, vec!["now_ns"]);
    assert!(!fake.monitor(monitor).locked);

    // The first failed try is logged and starts the wait.
    let (mut fake, source, monitor) = setup(Scenario::OpenFails);
    call(&mut fake, monitor, source);
    assert_eq!(fake.count("log"), 1);
    assert_eq!(
        fake.monitor(monitor).retry,
        Retry {
            wait_ns: SECOND,
            at_ns: 2 * SECOND,
        }
    );

    // The next one is not logged and doubles it.
    let (mut fake, source, monitor) = setup(Scenario::OpenFailsAgain);
    call(&mut fake, monitor, source);
    assert_eq!(fake.count("create_enumerator"), 1);
    assert_eq!(fake.count("log"), 0);
    assert_eq!(
        fake.monitor(monitor).retry,
        Retry {
            wait_ns: 2 * SECOND,
            at_ns: 3 * SECOND,
        }
    );
}

#[test]
fn a_stream_that_cannot_be_initialised_is_logged_once() {
    let (mut fake, source, monitor) = lost_monitor();
    let mut endpoint = Endpoint::default();
    endpoint.probe.legacy_hr = E_FAIL;
    fake.endpoint = Some(endpoint);

    let opens = opens_in(&mut fake, monitor, source, 10);

    assert_eq!(opens, vec![0.01, 1.01, 3.01, 7.01]);
    let endpoint = fake.endpoint.expect("the endpoint above");
    assert_eq!(endpoint.probe.logs.len(), 1);
}

#[test]
fn only_a_packet_that_plays_ends_the_wait() {
    let (mut fake, source, monitor) = lost_monitor();
    fake.default_endpoint = E_FAIL;
    opens_in(&mut fake, monitor, source, 20);
    assert_eq!(fake.monitor(monitor).retry.wait_ns, 16 * SECOND);

    // The device opens, and the packet is lost before it is written.
    fake.default_endpoint = 0;
    fake.playback_padding = 0;
    fake.playback_resample = false;
    opens_in(&mut fake, monitor, source, 20);
    assert!(fake.monitor(monitor).client);
    assert_eq!(fake.monitor(monitor).retry.wait_ns, 16 * SECOND);

    fake.playback_resample = true;
    call(&mut fake, monitor, source);
    assert_eq!(fake.monitor(monitor).retry, Retry::NONE);

    // The next loss starts again: one try at once, then after a second.
    fake.playback_padding = E_FAIL;
    fake.default_endpoint = E_FAIL;
    assert_eq!(opens_in(&mut fake, monitor, source, 3), vec![0.01, 1.01]);
}

#[test]
fn a_reset_during_the_wait_tries_at_once() {
    let (mut fake, source, monitor) = lost_monitor();
    fake.default_endpoint = E_FAIL;
    opens_in(&mut fake, monitor, source, 20);
    fake.clear_trace();

    // Still gone: the reset tries, and the wait starts again at one second.
    wasapi_monitor::reset(&mut fake, monitor);
    assert_eq!(fake.count("create_enumerator"), 1);
    assert_eq!(
        fake.monitor(monitor).retry,
        Retry {
            wait_ns: SECOND,
            at_ns: fake.playback_now_ns + SECOND,
        }
    );
    assert_eq!(
        opens_in(&mut fake, monitor, source, 2),
        vec![1.0],
        "the wait goes on after a failed reset"
    );

    // Back: the reset opens it, and the next packet plays.
    fake.default_endpoint = 0;
    fake.playback_padding = 0;
    wasapi_monitor::reset(&mut fake, monitor);
    assert!(fake.monitor(monitor).client);
    assert_eq!(fake.monitor(monitor).retry, Retry::NONE);
    fake.clear_trace();
    call(&mut fake, monitor, source);
    assert_eq!(fake.count("release_buffer"), 1);
    assert_eq!(fake.count("create_enumerator"), 0);
}

#[test]
fn a_failed_reset_leaves_a_playing_monitor_without_a_wait() {
    let (mut fake, source, monitor) = lost_monitor();
    fake.playback_padding = 0;
    fake.default_endpoint = E_FAIL;

    wasapi_monitor::reset(&mut fake, monitor);

    assert_eq!(fake.monitor(monitor).retry, Retry::NONE);
    call(&mut fake, monitor, source);
    assert_eq!(fake.count("release_buffer"), 1);
}

/// A monitor whose device could not be opened at create time (#8012) waits
/// like one that lost its device, and plays once the device is back.
#[test]
fn a_monitor_created_without_its_device_plays_after_the_wait() {
    let mut fake = Fake::new();
    let source = fake.add_source(Source::default());
    fake.default_endpoint = E_FAIL;
    let monitor = wasapi_monitor::create(&mut fake, source).expect("the monitor waits");
    fake.clear_trace();
    assert!(fake.monitor(monitor).stream_lost);
    assert_eq!(fake.monitor(monitor).retry.wait_ns, SECOND);

    // Before the wait is over, a packet only reads the clock.
    call(&mut fake, monitor, source);
    assert_eq!(fake.trace, vec!["now_ns"]);
    assert!(!fake.monitor(monitor).locked);

    // At one second the first try fails again: it is not logged a second
    // time and the next wait is twice as long.
    fake.playback_now_ns += SECOND;
    fake.clear_trace();
    call(&mut fake, monitor, source);
    assert_eq!(fake.count("create_enumerator"), 1);
    assert_eq!(fake.count("get_default_endpoint"), 1);
    assert_eq!(fake.count("add_callback"), 0);
    assert!(fake.logs.is_empty(), "logged once: {:?}", fake.logs);
    assert_eq!(fake.monitor(monitor).retry.wait_ns, 2 * SECOND);
    assert!(!fake.monitor(monitor).client);

    // The wait is over and the device is back: the packet opens it and
    // plays, and the recovery is logged once.
    fake.default_endpoint = 0;
    fake.playback_now_ns += 2 * SECOND;
    call(&mut fake, monitor, source);
    let m = fake.monitor(monitor);
    assert!(m.client);
    assert!(m.render);
    assert!(!m.stream_lost);
    assert_eq!(m.retry, Retry::NONE);
    assert_eq!(fake.playback_output_frames, 64);
    assert_eq!(fake.plays_again_logs, 1);
}

/// The chosen endpoint stays the chosen one: when it is unavailable at
/// create, the monitor waits for it and never falls back to the default
/// endpoint (#8011, #8012).
#[test]
fn an_explicit_endpoint_that_fails_at_create_is_the_only_one_tried() {
    let mut fake = Fake::new();
    let source = fake.add_source(Source::default());
    fake.device_id = Some(b"speaker-id");
    fake.device = E_FAIL;
    let monitor = wasapi_monitor::create(&mut fake, source).expect("the monitor waits");
    assert_eq!(fake.count("get_device"), 1);
    assert_eq!(fake.count("get_default_endpoint"), 0);
    fake.clear_trace();

    // The default endpoint works all along, but the first try after the wait
    // still asks only for the chosen endpoint, and fails quietly.
    fake.default_endpoint = 0;
    fake.playback_now_ns += SECOND;
    call(&mut fake, monitor, source);
    assert_eq!(fake.count("get_device"), 1);
    assert_eq!(fake.count("get_default_endpoint"), 0);
    assert!(!fake.monitor(monitor).client);
    assert!(fake.logs.is_empty(), "logged once: {:?}", fake.logs);
    assert_eq!(fake.monitor(monitor).retry.wait_ns, 2 * SECOND);

    // The chosen endpoint is back: the next wait is over and the packet plays.
    fake.device = 0;
    fake.playback_now_ns += 2 * SECOND;
    call(&mut fake, monitor, source);
    let m = fake.monitor(monitor);
    assert!(m.client);
    assert!(!m.stream_lost);
    assert_eq!(m.retry, Retry::NONE);
    assert_eq!(fake.count("get_device"), 2);
    assert_eq!(fake.count("get_default_endpoint"), 0);
    assert_eq!(fake.playback_output_frames, 64);
    assert_eq!(fake.plays_again_logs, 1);
}

#[test]
fn a_decoupled_source_skips_the_delay_queue() {
    let (mut fake, source, monitor) = setup(Scenario::Decoupled);

    call(&mut fake, monitor, source);

    // `source_has_video && !decoupled` is false: the packet is played without
    // the stale cut, the queue or the stall tracker.
    assert_eq!(
        fake.trace,
        vec![
            "resample",
            "get_current_padding",
            "get_buffer",
            "release_buffer"
        ]
    );
    let m = fake.monitor(monitor);
    assert!(m.delay_buffer.is_empty());
    assert_eq!(m.last_recv_time, 0);
    assert_eq!(m.prev_video_ts, 0);
    assert_eq!(fake.playback_output_checksum, RESAMPLED_SUM);
}

#[test]
fn a_packet_ahead_of_the_video_is_held() {
    let (mut fake, source, monitor) = setup(Scenario::Hold);

    call(&mut fake, monitor, source);

    // 100 ms ahead of the video is past `SYNC_NS`: the packet is queued and
    // nothing is written to the device.
    assert_eq!(
        fake.trace,
        vec!["resample", "get_current_padding", "now_ns", "sync_offset"]
    );
    let m = fake.monitor(monitor);
    assert_eq!(m.delay_buffer.len(), 1);
    assert_eq!(
        m.delay_buffer.front().map(|packet| packet.ts),
        Some(1_000_000_000)
    );
    assert!(m.buf.is_empty());
    assert_eq!(m.last_recv_time, 1_000_000_000);
    assert_eq!(m.prev_video_ts, 900_000_000);
    assert_eq!(m.time_since_prev, 0);
    assert_eq!(fake.playback_output_frames, 0);
}

#[test]
fn a_dragging_packet_is_cut_while_another_is_queued() {
    let (mut fake, source, monitor) = setup(Scenario::Drag);

    call(&mut fake, monitor, source);

    // The front packet is 200 ms behind the video, so it is popped and, with
    // the new packet still queued, dropped; the new one then plays.
    assert_eq!(
        fake.trace,
        vec![
            "resample",
            "get_current_padding",
            "now_ns",
            "sync_offset",
            "get_buffer",
            "release_buffer"
        ]
    );
    let m = fake.monitor(monitor);
    assert!(m.delay_buffer.is_empty());
    assert_eq!(m.buf.len(), RESAMPLED * 4, "`buf.num` is the byte count");
    assert_eq!(m.prev_video_ts, 1_000_000_000);
    assert_eq!(fake.playback_output_frames, 64);
    assert_eq!(fake.playback_output_checksum, RESAMPLED_SUM);
}

#[test]
fn a_stale_queue_is_cleared_before_the_packet_plays() {
    let (mut fake, source, monitor) = setup(Scenario::Stale);

    call(&mut fake, monitor, source);

    // The last packet arrived more than a second ago: the queue is emptied
    // before the new packet is pushed, so it plays at once.
    assert_eq!(
        fake.trace,
        vec![
            "resample",
            "get_current_padding",
            "now_ns",
            "deque_free",
            "sync_offset",
            "get_buffer",
            "release_buffer"
        ]
    );
    let m = fake.monitor(monitor);
    assert!(m.delay_buffer.is_empty());
    assert_eq!(m.last_recv_time, 1_000_000_001);
    assert_eq!(fake.playback_output_frames, 64);
    assert_eq!(fake.playback_output_checksum, RESAMPLED_SUM);
}

#[test]
fn a_stalled_video_stream_plays_the_packet() {
    let (mut fake, source, monitor) = setup(Scenario::Stalled);

    call(&mut fake, monitor, source);

    // The same video timestamp adds the packet's 1333333 ns to the count,
    // which is past `VIDEO_STALL_NS`: the gate is shut and the packet plays
    // however far ahead it is.
    assert_eq!(
        fake.trace,
        vec![
            "resample",
            "get_current_padding",
            "now_ns",
            "sync_offset",
            "get_buffer",
            "release_buffer"
        ]
    );
    let m = fake.monitor(monitor);
    assert_eq!(m.prev_video_ts, 500_000_000);
    assert_eq!(m.time_since_prev, 101_333_334);
    assert!(m.delay_buffer.is_empty());
    assert_eq!(fake.playback_output_frames, 64);
    assert_eq!(fake.playback_output_checksum, RESAMPLED_SUM);
}

#[test]
fn a_closed_stream_is_opened_again_before_the_packet_plays() {
    let mut fake = Fake::new();
    let source = fake.add_source(Source::default());
    let monitor = MonitorHost::new_monitor(&mut fake);
    fake.monitor_mut(monitor).source = Some(source);
    fake.monitor_mut(monitor).device_id = Some(b"default".to_vec());

    call(&mut fake, monitor, source);

    // `!has_client && !audio_monitor_init_wasapi()`: the callback opens the
    // endpoint itself, exactly as `audio_monitor_create()` would, and then
    // plays the packet.
    assert_eq!(
        fake.trace,
        vec![
            "create_enumerator",
            "get_default_endpoint",
            "activate",
            "release_device",
            "get_mix_format",
            "initialize_stream",
            "output_info",
            "resampler_create",
            "buffer_size",
            "get_render_client",
            "start",
            "finish_init",
            "resample",
            "get_current_padding",
            "get_buffer",
            "release_buffer",
        ]
    );
    let m = fake.monitor(monitor);
    assert!(m.client);
    assert!(m.render);
    assert!(m.resampler);
    assert_eq!(m.sample_rate, 48_000);
    assert_eq!(m.channels, 2);
    assert_eq!(fake.playback_output_frames, 64);
}

#[test]
fn a_failed_reopen_drops_the_stream_for_a_reconnect() {
    let mut fake = Fake::new();
    let source = fake.add_source(Source::default());
    let monitor = MonitorHost::new_monitor(&mut fake);
    fake.monitor_mut(monitor).source = Some(source);
    fake.monitor_mut(monitor).device_id = Some(b"default".to_vec());
    fake.initialize_stream = false;

    call(&mut fake, monitor, source);

    // `!has_client && !audio_monitor_init_wasapi()`: the callback opens the
    // endpoint, fails before `Start()`, and drops the half-built stream for a
    // reconnect. No playback was created, so nothing is resampled or written.
    assert_eq!(
        fake.trace,
        vec![
            "create_enumerator",
            "get_default_endpoint",
            "activate",
            "release_device",
            "get_mix_format",
            "initialize_stream",
            "finish_init",
            "now_ns",
            "stop",
            "stop",
            "release_client",
            "resampler_destroy",
            "deque_free",
            "buffer_free",
        ]
    );
    let m = fake.monitor(monitor);
    assert!(!m.client);
    assert!(!m.render);
    assert!(!m.resampler);
    assert!(!m.locked);
    assert!(fake.playbacks.is_empty());
    assert_eq!(fake.playback_output_frames, 0);
    assert_eq!(fake.playback_output_checksum, 0.0);
}

#[test]
fn a_reconnect_opens_the_monitor_snapshot_with_monitoring_locked() {
    let mut fake = Fake::new();
    fake.device_id = Some(b"new-global");
    fake.monitoring_lock_held = true;
    let source = fake.add_source(Source::default());
    let monitor = MonitorHost::new_monitor(&mut fake);
    {
        let m = fake.monitor_mut(monitor);
        m.source = Some(source);
        m.device_id = Some(b"old-\xFF\x80".to_vec());
    }

    call(&mut fake, monitor, source);

    assert_eq!(fake.opened_ids, vec![Some(b"old-\xFF\x80".to_vec())]);
    assert_eq!(fake.count("get_device"), 1);
    assert_eq!(fake.count("get_default_endpoint"), 0);
    let m = fake.monitor(monitor);
    assert_eq!(m.device_id.as_deref(), Some(&b"old-\xFF\x80"[..]));
    assert!(m.client);
    assert!(m.render);
    assert!(m.resampler);
    assert!(!m.locked);
    assert!(!m.playback_lock_held);
    assert_eq!(fake.playback_output_frames, 64);
}

#[test]
fn a_reconnect_preserves_an_empty_snapshot() {
    let mut fake = Fake::new();
    fake.device_id = Some(b"global-device");
    fake.monitoring_lock_held = true;
    let source = fake.add_source(Source::default());
    let monitor = MonitorHost::new_monitor(&mut fake);
    {
        let m = fake.monitor_mut(monitor);
        m.source = Some(source);
        m.device_id = Some(Vec::new());
    }

    call(&mut fake, monitor, source);

    assert_eq!(fake.opened_ids, vec![Some(Vec::new())]);
    assert_eq!(fake.count("get_device"), 1);
    assert_eq!(fake.count("get_default_endpoint"), 0);
    assert_eq!(fake.monitor(monitor).device_id.as_deref(), Some(&b""[..]));
}

#[test]
fn a_reconnect_without_a_snapshot_does_not_read_the_global() {
    let mut fake = Fake::new();
    fake.device_id = Some(b"global-device");
    fake.monitoring_lock_held = true;
    let source = fake.add_source(Source::default());
    let monitor = MonitorHost::new_monitor(&mut fake);
    fake.monitor_mut(monitor).source = Some(source);

    call(&mut fake, monitor, source);

    assert_eq!(fake.opened_ids, vec![None]);
    assert_eq!(fake.count("get_device"), 1);
    assert_eq!(fake.count("get_default_endpoint"), 0);
    let m = fake.monitor(monitor);
    assert_eq!(m.device_id, None);
    assert!(m.client);
    assert!(m.render);
    assert!(m.resampler);
    assert!(!m.locked);
    assert!(!m.playback_lock_held);
    assert_eq!(fake.playback_output_frames, 64);
}

#[test]
fn a_reconnect_leaves_an_ignored_monitor_closed_under_monitoring_lock() {
    let mut fake = Fake::new();
    fake.monitoring_lock_held = true;
    let source = fake.add_source(Source::default());
    let monitor = MonitorHost::new_monitor(&mut fake);
    {
        let m = fake.monitor_mut(monitor);
        m.source = Some(source);
        m.device_id = Some(b"default".to_vec());
        m.ignore = true;
    }

    call(&mut fake, monitor, source);

    assert!(fake.trace.is_empty());
    assert!(fake.opened_ids.is_empty());
    let m = fake.monitor(monitor);
    assert!(!m.client);
    assert!(!m.locked);
    assert!(!m.playback_lock_held);
}

#[test]
fn a_failed_reset_to_a_new_device_retries_that_device() {
    let mut fake = Fake::new();
    fake.device_id = Some(b"device-A");
    let source = fake.add_source(Source::default());
    let monitor = wasapi_monitor::create(&mut fake, source).expect("the device is there");
    call(&mut fake, monitor, source);
    assert_eq!(fake.playback_output_frames, 64);

    // The stream is lost and dropped for a reconnect.
    fake.playback_padding = E_FAIL;
    call(&mut fake, monitor, source);
    assert!(!fake.monitor(monitor).client);

    // The user picks device B, which cannot be opened yet: the failed reset
    // stores B on the existing monitor and restarts its retry wait.
    fake.device_id = Some(b"device-B");
    fake.device = E_FAIL;
    wasapi_monitor::reset(&mut fake, monitor);

    let m = fake.monitor(monitor);
    assert_eq!(m.device_id.as_deref(), Some(&b"device-B"[..]));
    assert!(!m.client);
    assert_eq!(
        m.retry,
        Retry {
            wait_ns: SECOND,
            at_ns: fake.playback_now_ns + SECOND,
        }
    );

    // Device B is back: the next packet after the wait opens B, not A.
    fake.device = 0;
    fake.playback_padding = 0;
    fake.opened_ids.clear();
    fake.playback_now_ns += SECOND;
    call(&mut fake, monitor, source);

    assert_eq!(fake.opened_ids, vec![Some(b"device-B".to_vec())]);
    assert_eq!(fake.count("get_default_endpoint"), 0);
    let m = fake.monitor(monitor);
    assert!(m.client);
    assert!(m.render);
    assert!(!m.stream_lost);
    assert_eq!(m.retry, Retry::NONE);
    assert_eq!(fake.playback_output_frames, 64);
    assert_eq!(fake.plays_again_logs, 1);
}

#[test]
fn the_device_padding_moves_the_front_packet_back() {
    // 24000 frames at 48 kHz is 500 ms of audio still to play: the packet's
    // front is 500 ms behind its timestamp, so a packet 400 ms ahead of the
    // video drags instead of rushing.
    let (mut fake, source, monitor) = setup(Scenario::Play);
    fake.monitor_mut(monitor).source_has_video = true;
    fake.source_mut(source).last_frame_ts = 1_000_000_000;
    let playback = wasapi_playback::Host::create_playback(&mut fake, monitor);

    assert!(wasapi_playback::process_audio_delay(
        &mut fake,
        monitor,
        playback,
        1_400_000_000,
        24_000
    ));

    // The same packet with no padding rushes, so it is held.
    let (mut fake, source, monitor) = setup(Scenario::Play);
    fake.monitor_mut(monitor).source_has_video = true;
    fake.source_mut(source).last_frame_ts = 1_000_000_000;
    let playback = wasapi_playback::Host::create_playback(&mut fake, monitor);

    assert!(!wasapi_playback::process_audio_delay(
        &mut fake,
        monitor,
        playback,
        1_400_000_000,
        0
    ));
    assert_eq!(fake.monitor(monitor).delay_buffer.len(), 1);
}

#[test]
fn the_sync_offset_is_added_in_the_unsigned_timestamp_domain() {
    for (sync_offset, expected) in [(1_i64, 1_000_000_001_u64), (-1, 999_999_999)] {
        let (mut fake, source, monitor) = setup(Scenario::Play);
        // A video timestamp just past the packet's: the packet is far enough
        // ahead to be held, so its queued timestamp can be read back.
        fake.monitor_mut(monitor).source_has_video = true;
        fake.source_mut(source).last_frame_ts = 1_000_000;
        fake.source_mut(source).sync_offset = sync_offset;

        call(&mut fake, monitor, source);

        let m = fake.monitor(monitor);
        assert_eq!(
            m.delay_buffer.front().map(|packet| packet.ts),
            Some(expected)
        );
    }
}

#[test]
fn close_float_matches_the_c_bound() {
    // `fabsf(f1 - f2) <= precision`: inclusive at the bound, either sign.
    assert!(close_float(0.0, EPSILON, EPSILON));
    assert!(close_float(0.0, -EPSILON, EPSILON));
    assert!(!close_float(0.0, 2.0 * EPSILON, EPSILON));
    // The next float past EPSILON is already outside.
    assert!(!close_float(
        0.0,
        f32::from_bits(EPSILON.to_bits() + 1),
        EPSILON
    ));
    // 1 + 5e-5 rounds to a float less than EPSILON above 1.
    assert!(close_float(1.0, 1.0 + 5e-5, EPSILON));
    assert!(!close_float(0.5, 1.0, EPSILON));
}
