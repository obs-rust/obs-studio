//! Tier 3 parity for the `wasapi_playback` core (#6800, unit C): the safe Rust
//! core against the unchanged `libobs/audio-monitoring/win32/wasapi-output.c.h`
//! over the same fake COM host (oracle/wasapi_output_windows.c).
//!
//! Both sides record the same step vocabulary and the same fields, so the two
//! traces must be identical call for call and the monitor and the written
//! frames must agree field for field. One test runs every scenario in order:
//! the oracle keeps its state in file-scope statics, so no two scenarios may
//! run at once — and neither may this test and the lifecycle or probe parity
//! tests, which drive the same statics through [`lock_oracle()`].

#![cfg(windows)]

use std::ffi::CStr;

use obs_audio_monitoring::wasapi_playback::StreamCall;
use obs_c_oracle::wasapi_output as oracle;

use super::wasapi_fake::{Fake, MonitorId};
use super::wasapi_monitor_parity::{c_trace, lock_oracle};
use super::wasapi_playback::{Scenario, call, setup};

/// What one playback call left behind, as either side sees it: the monitor's
/// delay state and stream, and the frames the device was handed. The oracle
/// records the sample sum as an `int64_t`, which is exact for the ramp the
/// scenarios write.
#[derive(Debug, PartialEq, Eq)]
struct State {
    queue_size: i64,
    queue_front_ts: i64,
    last_recv_time: i64,
    prev_video_ts: i64,
    time_since_prev: i64,
    has_client: bool,
    has_render: bool,
    has_resampler: bool,
    buf_size: i64,
    output_frames: i64,
    output_checksum: i64,
    stream_lost: bool,
    retry_wait: i64,
    retry_at: i64,
}

/// The fields of the monitor and of the call the oracle recorded.
fn c_state() -> State {
    // SAFETY: `which` is one of the module's own field constants.
    let field = |which: usize| unsafe { oracle::oracle_wasapi_playback_field(which) };
    State {
        queue_size: field(oracle::PLAYBACK_QUEUE_SIZE),
        queue_front_ts: field(oracle::PLAYBACK_QUEUE_FRONT_TS),
        last_recv_time: field(oracle::PLAYBACK_LAST_RECV_TIME),
        prev_video_ts: field(oracle::PLAYBACK_PREV_VIDEO_TS),
        time_since_prev: field(oracle::PLAYBACK_TIME_SINCE_PREV),
        has_client: field(oracle::PLAYBACK_HAS_CLIENT) != 0,
        has_render: field(oracle::PLAYBACK_HAS_RENDER) != 0,
        has_resampler: field(oracle::PLAYBACK_HAS_RESAMPLER) != 0,
        buf_size: field(oracle::PLAYBACK_BUF_SIZE),
        output_frames: field(oracle::PLAYBACK_OUTPUT_FRAMES),
        output_checksum: field(oracle::PLAYBACK_OUTPUT_CHECKSUM),
        stream_lost: field(oracle::PLAYBACK_STREAM_LOST) != 0,
        retry_wait: field(oracle::PLAYBACK_RETRY_WAIT),
        retry_at: field(oracle::PLAYBACK_RETRY_AT),
    }
}

/// The same fields of the fake host's monitor and of the fake's call.
fn fake_state(fake: &Fake, monitor: MonitorId) -> State {
    let m = fake.monitor(monitor);
    State {
        queue_size: m
            .delay_buffer
            .iter()
            .map(|packet| packet.size())
            .sum::<usize>() as i64,
        queue_front_ts: m.delay_buffer.front().map_or(0, |packet| packet.ts) as i64,
        last_recv_time: m.last_recv_time as i64,
        prev_video_ts: m.prev_video_ts as i64,
        time_since_prev: m.time_since_prev as i64,
        has_client: m.client,
        has_render: m.render,
        has_resampler: m.resampler,
        buf_size: m.buf.len() as i64,
        output_frames: i64::from(fake.playback_output_frames),
        output_checksum: fake.playback_output_checksum as i64,
        stream_lost: m.stream_lost,
        retry_wait: m.retry.wait_ns as i64,
        retry_at: m.retry.at_ns as i64,
    }
}

/// The warning the shipped C logs for a lost stream.
fn line((call, hr): (StreamCall, i32)) -> String {
    let name = match call {
        StreamCall::GetCurrentPadding => "GetCurrentPadding",
        StreamCall::GetBuffer => "GetBuffer",
        StreamCall::ReleaseBuffer => "ReleaseBuffer",
    };
    format!(
        "[audio monitoring: 'source'] on_audio_playback: Lost the stream, reopening it: \
         {name} failed: {hr:08X}"
    )
}

/// Runs a scenario on the core and on the C and asserts they agree.
fn agree(scenario: Scenario) {
    let (mut fake, source, monitor) = setup(scenario);
    call(&mut fake, monitor, source);
    let trace: Vec<String> = fake.trace.iter().map(|event| (*event).to_owned()).collect();
    let state = fake_state(&fake, monitor);

    // SAFETY: the driver builds its own host, and the scenarios only run one
    // at a time under the caller's ORACLE_LOCK.
    unsafe { oracle::oracle_wasapi_playback_run(scenario.as_i32()) };

    assert_eq!(
        c_trace(),
        trace,
        "scenario {scenario:?}: the call order differs"
    );
    assert_eq!(c_state(), state, "scenario {scenario:?}: the state differs");
    if let Some(log) = fake.playback_logs.last() {
        // SAFETY: the oracle's log buffer is NUL-terminated.
        let c_log = unsafe { CStr::from_ptr(oracle::oracle_wasapi_probe_log()) };
        assert_eq!(
            c_log.to_string_lossy(),
            line(*log),
            "scenario {scenario:?}: the log differs"
        );
    }
}

#[test]
fn the_c_and_the_core_agree_on_every_playback_scenario() {
    let _oracle = lock_oracle();
    for scenario in Scenario::ALL {
        agree(scenario);
    }
}
