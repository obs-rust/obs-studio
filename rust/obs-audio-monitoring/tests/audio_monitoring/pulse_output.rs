//! Tier 1 tests for `obs_audio_monitoring::pulse_output` over [`Fake`].

use super::pulse_output_fake::*;
use obs_audio_monitoring::pulse_format::{SAMPLE_FLOAT32LE, SAMPLE_INVALID, SAMPLE_S16LE};
use obs_audio_monitoring::pulse_monitor::{CONTEXT_FAILED, DO_NOT_SELF_MONITOR};
use obs_audio_monitoring::pulse_output::{
    self, Audio, Host, SERVER_LOST_FIRST_DELAY_MS, SERVER_LOST_MAX_DELAY_MS, STREAM_LOST_RETRY_NS,
    Timing,
};
use obs_audio_monitoring::pulse_stream_flags::{
    INVALID_INDEX, SUBSCRIPTION_EVENT_CHANGE, SUBSCRIPTION_EVENT_NEW, SUBSCRIPTION_EVENT_REMOVE,
};

fn monitor_with_audio(f: &mut Fake) -> M {
    f.add_monitor(Monitor {
        bytes_per_frame: 4,
        samples_per_sec: 48_000,
        format: SAMPLE_S16LE,
        ..Monitor::default()
    })
}

#[test]
fn bytes_per_sec_multiplies_frame_size() {
    let mut f = Fake::new();
    let m = monitor_with_audio(&mut f);
    assert_eq!(pulse_output::bytes_per_sec(&mut f, m), 192_000);
    f.mm(m).bytes_per_frame = 6;
    assert_eq!(pulse_output::bytes_per_sec(&mut f, m), 288_000);
}

#[test]
fn drop_backlog_without_timing_or_corrupt_timing_does_nothing() {
    let mut f = Fake::new();
    let m = monitor_with_audio(&mut f);
    f.mm(m).queued_size = 4096;
    pulse_output::drop_backlog(&mut f, m);
    assert!(f.trace.is_empty());

    f.mm(m).timing = Some(Timing {
        valid: true,
        write_index_corrupt: true,
        ..Timing::default()
    });
    pulse_output::drop_backlog(&mut f, m);
    assert!(f.trace.is_empty());
}

#[test]
fn drop_backlog_drops_excess_from_unwritten_and_rewind() {
    let mut f = Fake::new();
    let m = monitor_with_audio(&mut f);
    f.mm(m).queued_size = 1_000;
    f.mm(m).attr_tlength = 3_840;
    f.mm(m).timing = Some(Timing {
        valid: true,
        write_index: 500_000,
        read_index: 0,
        playing: true,
        age_usec: 1_000_000,
        has_attr: true,
        attr_tlength: 3_840,
        ..Timing::default()
    });

    pulse_output::drop_backlog(&mut f, m);

    assert!(f.trace.contains(&"deque_pop".to_string()));
    assert_eq!(f.m(m).queued_size, 0);
    assert!(f.m(m).rewind > 0);
    assert!(f.logs.iter().any(|l| l.starts_with("dropped:")));
}

#[test]
fn do_stream_write_writes_queued_audio() {
    let mut f = Fake::new();
    let m = monitor_with_audio(&mut f);
    f.mm(m).queued_size = 1024;
    f.write_more = true;
    f.begin_write = true;

    pulse_output::do_stream_write(&mut f, m);

    assert!(f.trace.contains(&"context_lock".to_string()));
    assert!(f.trace.contains(&"playback_lock".to_string()));
    assert!(f.trace.contains(&"write_data".to_string()));
    assert!(f.trace.contains(&"playback_unlock".to_string()));
    assert!(f.trace.contains(&"context_unlock".to_string()));
    assert_eq!(f.m(m).queued_size, 0);
    assert!(!f.context_locked);
    assert!(!f.playback_locked);
}

#[test]
fn do_stream_write_grows_uncorks_and_stops_on_short_write() {
    let mut f = Fake::new();
    let m = monitor_with_audio(&mut f);
    f.mm(m).queued_size = 1024;
    f.grow = true;
    f.stream_corked = true;
    f.uncork = true;
    f.write_more = true;
    f.write_short = true;

    pulse_output::do_stream_write(&mut f, m);

    assert!(f.trace.contains(&"grow_buffer_attr".to_string()));
    assert!(f.trace.contains(&"set_buffer_attr".to_string()));
    assert!(f.trace.contains(&"stream_cork".to_string()));
    assert!(f.trace.contains(&"cancel_write".to_string()));
    assert!(!f.stream_corked);
    assert_eq!(f.m(m).queued_size, 1024);
}

#[test]
fn on_audio_playback_resamples_volumes_and_counts() {
    let mut f = Fake::new();
    let m = monitor_with_audio(&mut f);
    let s = f.add_source(SourceData {
        activate_refs: 1,
        user_volume: 0.5,
        ..SourceData::default()
    });
    let data = [1u8; 40];
    let mut planes: [&[u8]; 8] = [&[]; 8];
    planes[0] = &data;
    let audio = Audio {
        data: planes,
        frames: 10,
    };

    pulse_output::on_audio_playback(&mut f, m, s, &audio);

    assert_eq!(f.m(m).packets, 1);
    assert_eq!(f.m(m).frames, 10);
    assert!(f.trace.contains(&"playback_volume".to_string()));
    assert!(f.trace.contains(&"playback_push".to_string()));
    assert!(!f.playback_locked);
}

#[test]
fn on_audio_playback_skips_when_locked_or_idle() {
    let mut f = Fake::new();
    let m = monitor_with_audio(&mut f);
    let s = f.add_source(SourceData {
        activate_refs: 1,
        user_volume: 1.0,
        ..SourceData::default()
    });
    f.playback_locked = true;
    let mut planes: [&[u8]; 8] = [&[]; 8];
    let data = [0u8; 8];
    planes[0] = &data;
    let audio = Audio {
        data: planes,
        frames: 2,
    };

    pulse_output::on_audio_playback(&mut f, m, s, &audio);
    assert_eq!(f.m(m).packets, 0);

    f.playback_locked = false;
    f.playback_idle = true;
    pulse_output::on_audio_playback(&mut f, m, s, &audio);
    assert_eq!(f.m(m).packets, 0);
}

#[test]
fn server_info_logs_and_signals() {
    let mut f = Fake::new();
    let info = f.add_info(InfoData {
        name: Some(b"pulse".to_vec()),
        version: Some(b"17".to_vec()),
        ..InfoData::default()
    });
    pulse_output::server_info(&mut f, Some(info));
    assert!(f.logs.iter().any(|l| l.starts_with("server:")));
    assert!(f.trace.contains(&"context_signal".to_string()));

    pulse_output::server_info(&mut f, None);
    assert!(f.logs.iter().any(|l| l.contains("None")));
}

#[test]
fn sink_info_adopts_supported_format_and_channels() {
    let mut f = Fake::new();
    let m = monitor_with_audio(&mut f);
    let info = f.add_info(InfoData {
        format: SAMPLE_S16LE,
        rate: 48_000,
        channels: 2,
        index: 7,
        ..InfoData::default()
    });
    f.sink_format_override = Some(SAMPLE_FLOAT32LE);

    pulse_output::sink_info(&mut f, m, Some(info), 0);

    assert_eq!(f.m(m).format, SAMPLE_FLOAT32LE);
    assert_eq!(f.m(m).sink_idx, 7);
    assert_eq!(f.m(m).samples_per_sec, 48_000);
    assert!(f.logs.iter().any(|l| l.starts_with("format:")));
    assert!(f.trace.contains(&"context_signal".to_string()));
}

#[test]
fn sink_info_error_and_end_signal_only() {
    let mut f = Fake::new();
    let m = monitor_with_audio(&mut f);
    pulse_output::sink_info(&mut f, m, None, -1);
    assert_eq!(f.m(m).format, SAMPLE_INVALID);
    assert!(f.logs.is_empty());

    pulse_output::sink_info(&mut f, m, None, 1);
    assert!(f.logs.is_empty());
    assert_eq!(f.trace.iter().filter(|t| *t == "context_signal").count(), 2);
}

#[test]
fn stop_playback_disconnects_and_clears_counts() {
    let mut f = Fake::new();
    let m = f.add_monitor(Monitor {
        stream: true,
        device: Some(b"dev".to_vec()),
        packets: 4,
        frames: 100,
        ..Monitor::default()
    });

    pulse_output::stop_playback(&mut f, m);

    assert!(!f.m(m).stream);
    assert_eq!(f.m(m).packets, 0);
    assert_eq!(f.m(m).frames, 0);
    assert!(f.trace.contains(&"stream_disconnect".to_string()));
    assert!(f.logs.iter().any(|l| l.starts_with("stopped:")));
    assert!(f.logs.contains(&"counts:4:100".to_string()));
    assert!(
        !f.trace
            .contains(&"stream_disconnect_when_ready".to_string())
    );
}

/// libpulse refuses to disconnect a stream the server is still creating. It
/// must end once it exists, or it stays on the server (#7639). The callback
/// goes in under the same lock as the refused call, so the stream cannot
/// become ready in between.
#[test]
fn stop_playback_ends_a_stream_that_is_still_connecting() {
    let mut f = Fake::new();
    let m = f.add_monitor(Monitor {
        stream: true,
        ..Monitor::default()
    });
    f.stream_connecting.push(m);

    pulse_output::stop_playback(&mut f, m);

    assert!(!f.m(m).stream);
    assert_eq!(
        f.trace,
        [
            "context_lock",
            "stream_disconnect",
            "stream_disconnect_when_ready",
            "context_unlock",
            "stream_clear_write_callback",
            "context_lock",
            "stream_unref",
            "context_unlock",
        ]
    );
}

#[test]
fn init_opens_context_stream_and_registers_callback() {
    let mut f = Fake::new();
    let s = f.add_source(SourceData::default());
    let m = f.add_monitor(Monitor::default());
    // The fake's get_sink_info does not run a callback, so place the sink
    // format on the monitor as the C callback would before init checks it.
    f.mm(m).format = SAMPLE_S16LE;

    assert!(pulse_output::init(&mut f, m, s));
    assert!(f.trace.contains(&"create_stream".to_string()));
    assert!(f.trace.contains(&"connect_playback".to_string()));
    assert!(f.logs.iter().any(|l| l.starts_with("started:")));
    assert_eq!(f.m(m).sink_idx, 0);
    assert_eq!(f.monitoring_snapshots, 1);
    assert_eq!(f.device_current_checks, 0);
    assert_eq!(f.monitors_lock_depth, 0);
}

#[test]
fn init_rejects_missing_monitoring_device_and_failed_connection() {
    let mut f = Fake::new();
    let s = f.add_source(SourceData::default());
    let m = f.add_monitor(Monitor::default());
    f.monitoring_id = None;
    assert!(!pulse_output::init(&mut f, m, s));
    assert!(f.logs.is_empty());

    let mut f = Fake::new();
    let s = f.add_source(SourceData::default());
    let m = f.add_monitor(Monitor::default());
    f.mm(m).format = SAMPLE_S16LE;
    f.connect = -1;
    assert!(!pulse_output::init(&mut f, m, s));
    assert!(f.logs.contains(&"no_connect".to_string()));
    assert!(!f.m(m).stream);
}

#[test]
fn init_self_monitor_checks_feedback_without_opening_context() {
    let mut f = Fake::new();
    let settings = f.add_settings(b"dev.monitor");
    let s = f.add_source(SourceData {
        output_flags: DO_NOT_SELF_MONITOR,
        settings: Some(settings),
        ..SourceData::default()
    });
    let m = f.add_monitor(Monitor::default());

    assert!(pulse_output::init(&mut f, m, s));
    assert!(f.m(m).ignore);
    assert!(f.logs.iter().any(|l| l.starts_with("feedback:")));
    assert!(!f.trace.contains(&"init_context".to_string()));
    assert!(!f.trace.contains(&"create_stream".to_string()));
}

#[test]
fn sink_event_callbacks_queue_only_new_or_remove_events() {
    let mut f = Fake::new();
    f.create_queue();
    pulse_output::on_sink_event(&mut f, SUBSCRIPTION_EVENT_NEW, 3);
    assert!(f.trace.contains(&"queue_sink_event".to_string()));
    assert_eq!(f.events.len(), 1);

    let before = f.trace.len();
    pulse_output::on_sink_event(&mut f, SUBSCRIPTION_EVENT_CHANGE, 3);
    assert_eq!(f.trace.len(), before);
    assert_eq!(f.events.len(), 1);
    let _ = SUBSCRIPTION_EVENT_REMOVE;
}

#[test]
fn handle_sink_event_resets_matching_monitor_and_frees_event() {
    let mut f = Fake::new();
    let s = f.add_source(SourceData::default());
    let m = f.add_monitor(Monitor {
        source: Some(s),
        stream: true,
        sink_idx: 5,
        device: Some(b"dev".to_vec()),
        ..Monitor::default()
    });
    f.mm(m).fallback = false;
    // The fake's dispatch decision is reset_on_sink_event from pulse_stream_flags.
    f.reset_on_sink_event = true;
    f.mm(m).format = SAMPLE_S16LE;
    f.registered.push(m);

    let event = f.event_new(SUBSCRIPTION_EVENT_REMOVE, 5);
    pulse_output::handle_sink_event(&mut f, event);

    assert!(f.trace.contains(&"install_monitor".to_string()));
    assert!(f.events.is_empty());
    assert_eq!(f.registered, vec![m]);
    assert_eq!(f.monitors_max_lock_depth, 1);
    assert_eq!(f.monitors_lock_depth, 0);
    assert!(!f.monitors_locked);
}

#[test]
fn sink_events_stopped_reflects_queue_state() {
    let mut f = Fake::new();
    assert!(pulse_output::sink_events_stopped(&mut f));
    f.create_queue();
    assert!(!pulse_output::sink_events_stopped(&mut f));
}

#[test]
fn handle_server_lost_retries_and_backs_off() {
    let mut f = Fake::new();
    f.create_queue();
    let m = monitor_with_audio(&mut f);
    f.registered.push(m);
    f.server_lost = true;
    f.delay = SERVER_LOST_FIRST_DELAY_MS;
    f.context_good = true;

    pulse_output::handle_server_lost(&mut f);

    assert!(!f.server_lost);
    assert_eq!(f.delay, SERVER_LOST_FIRST_DELAY_MS);
    assert!(f.logs.contains(&"server_lost".to_string()));
    assert!(f.trace.contains(&"reset_audio_monitoring".to_string()));
    assert!(f.trace.contains(&"sleep_ms".to_string()));
}

#[test]
fn handle_server_lost_doubles_delay_capped() {
    let mut f = Fake::new();
    f.create_queue();
    f.server_lost = true;
    f.delay = SERVER_LOST_MAX_DELAY_MS / 2;
    f.context_good = false;

    pulse_output::handle_server_lost(&mut f);

    assert_eq!(f.delay, SERVER_LOST_MAX_DELAY_MS);
}

#[test]
fn on_context_failed_queues_reconnect_once() {
    let mut f = Fake::new();
    f.create_queue();
    pulse_output::on_context_failed(&mut f);
    assert!(f.server_lost);
    assert!(f.trace.contains(&"queue_server_lost".to_string()));

    let before = f.trace.iter().filter(|t| *t == "queue_server_lost").count();
    pulse_output::on_context_failed(&mut f);
    let after = f.trace.iter().filter(|t| *t == "queue_server_lost").count();
    assert_eq!(before, after);
}

/// A registered monitor that plays, over a fake with a sink event queue.
/// `obs_reset_audio_monitoring()` for one listed monitor: noted under the
/// monitors' lock, opened again once it is released (#7981).
fn reset_listed(f: &mut Fake, m: M) {
    f.monitors_lock();
    pulse_output::reset(f, m);
    f.monitors_unlock();
    pulse_output::reset_finish(f);
}

fn playing_monitor(f: &mut Fake) -> M {
    if f.queue.is_none() {
        f.create_queue();
    }
    let source = f.add_source(SourceData::default());
    let m = f.add_monitor(Monitor {
        source: Some(source),
        stream: true,
        device: Some(b"dev".to_vec()),
        bytes_per_frame: 4,
        samples_per_sec: 48_000,
        format: SAMPLE_S16LE,
        queued_size: 1024,
        ..Monitor::default()
    });
    f.registered.push(m);
    m
}

fn steps(f: &Fake, name: &str) -> usize {
    f.trace.iter().filter(|step| *step == name).count()
}

#[test]
fn a_failed_stream_drops_its_audio_and_queues_one_pass_per_interval() {
    let mut f = Fake::new();
    let m = playing_monitor(&mut f);
    f.uncork = true;
    f.write_more = true;
    f.stream_failed.push(m);

    pulse_output::do_stream_write(&mut f, m);
    assert_eq!(steps(&f, "queue_stream_lost"), 1);
    assert_eq!(f.m(m).queued_size, 0, "audio nothing will play");
    assert_eq!(steps(&f, "stream_cork"), 0);
    assert_eq!(steps(&f, "write_data"), 0);
    assert!(!f.context_locked && !f.playback_locked && !f.sink_locked);

    // Audio arrives every few milliseconds; the server is not asked as often.
    f.now += STREAM_LOST_RETRY_NS - 1;
    pulse_output::do_stream_write(&mut f, m);
    assert_eq!(steps(&f, "queue_stream_lost"), 1);
    f.now += 1;
    pulse_output::do_stream_write(&mut f, m);
    assert_eq!(steps(&f, "queue_stream_lost"), 2);
}

#[test]
fn a_connecting_stream_keeps_its_audio_and_queues_nothing() {
    let mut f = Fake::new();
    let m = playing_monitor(&mut f);
    f.stream_connecting.push(m);

    pulse_output::do_stream_write(&mut f, m);

    assert_eq!(steps(&f, "queue_stream_lost"), 0);
    assert_eq!(f.m(m).queued_size, 1024);
    assert!(!f.context_locked && !f.playback_locked);
}

#[test]
fn a_failed_stream_after_the_queue_stopped_queues_nothing() {
    let mut f = Fake::new();
    let m = playing_monitor(&mut f);
    f.stream_failed.push(m);
    pulse_output::do_stream_write(&mut f, m);
    assert_ne!(f.stream_lost_retry, 0);

    pulse_output::sink_events_stop(&mut f);
    assert_eq!(f.stream_lost_retry, 0, "the next queue starts afresh");
    pulse_output::do_stream_write(&mut f, m);
    assert_eq!(steps(&f, "queue_stream_lost"), 1);
}

#[test]
fn the_pass_opens_only_failed_streams_again() {
    let mut f = Fake::new();
    let failed = playing_monitor(&mut f);
    let playing = playing_monitor(&mut f);
    let ignored = f.add_monitor(Monitor {
        ignore: true,
        ..Monitor::default()
    });
    f.registered.push(ignored);
    f.stream_failed.push(failed);
    f.mm(playing).packets = 7;

    pulse_output::handle_stream_lost(&mut f);

    assert_eq!(steps(&f, "install_monitor"), 1);
    assert_eq!(f.logs[0], format!("stream_lost:{:?}", Some(b"dev")));
    assert!(f.stream_failed.is_empty());
    assert_eq!(f.m(playing).packets, 7, "the other monitor is untouched");
    assert!(f.m(ignored).ignore);
    assert!(!f.context_locked && !f.monitors_locked);

    // Another audio packet asked too: nothing is left to do.
    pulse_output::handle_stream_lost(&mut f);
    assert_eq!(steps(&f, "install_monitor"), 1);
}

#[test]
fn a_failed_stream_without_a_replacement_is_tried_again() {
    let mut f = Fake::new();
    let m = playing_monitor(&mut f);
    f.stream_failed.push(m);
    // libpulse takes the context away from a failed stream.
    f.stream_state = None;
    f.sink_ok = false;

    pulse_output::handle_stream_lost(&mut f);
    assert_eq!(steps(&f, "install_monitor"), 0);
    assert!(!f.m(m).ignore, "an ignored monitor would stay silent");
    assert!(f.m(m).stream);

    pulse_output::do_stream_write(&mut f, m);
    assert_eq!(steps(&f, "queue_stream_lost"), 1);
    f.sink_ok = true;
    pulse_output::handle_stream_lost(&mut f);
    assert_eq!(steps(&f, "install_monitor"), 1);
}

#[test]
fn a_lost_server_is_left_to_the_reconnect_pass() {
    let mut f = Fake::new();
    let m = playing_monitor(&mut f);
    f.stream_failed.push(m);
    f.context_good = false;

    pulse_output::handle_stream_lost(&mut f);

    assert_eq!(steps(&f, "new_monitor"), 0);
    assert!(f.logs.is_empty());
}

#[test]
fn sink_events_start_and_stop_manage_queue() {
    let mut f = Fake::new();
    pulse_output::sink_events_start(&mut f);
    assert!(f.trace.contains(&"create_queue".to_string()));
    assert!(f.trace.contains(&"set_failed_callback".to_string()));
    assert!(f.trace.contains(&"subscribe_sinks".to_string()));
    assert!(!pulse_output::sink_events_stopped(&mut f));

    f.server_lost = true;
    f.delay = 1234;
    pulse_output::sink_events_stop(&mut f);
    assert!(pulse_output::sink_events_stopped(&mut f));
    assert!(!f.server_lost);
    assert_eq!(f.delay, SERVER_LOST_FIRST_DELAY_MS);
    assert!(f.trace.contains(&"destroy_queue".to_string()));
}

#[test]
fn init_final_adds_callback_unless_ignored() {
    let mut f = Fake::new();
    let m = f.add_monitor(Monitor::default());
    pulse_output::init_final(&mut f, m);
    assert!(f.trace.contains(&"add_capture_callback".to_string()));

    let ignored = f.add_monitor(Monitor {
        ignore: true,
        ..Monitor::default()
    });
    let before = f.trace.len();
    pulse_output::init_final(&mut f, ignored);
    assert_eq!(f.trace.len(), before);
}

#[test]
fn free_releases_stream_resampler_and_device() {
    let mut f = Fake::new();
    let m = f.add_monitor(Monitor {
        source: Some(S(1)),
        stream: true,
        device: Some(b"dev".to_vec()),
        ..Monitor::default()
    });
    pulse_output::free(&mut f, m);
    assert!(f.trace.contains(&"remove_capture_callback".to_string()));
    assert!(f.trace.contains(&"destroy_resampler".to_string()));
    assert!(f.trace.contains(&"deque_free".to_string()));
    assert!(f.trace.contains(&"unref_context".to_string()));
    assert!(f.trace.contains(&"free_device".to_string()));
    assert_eq!(f.m(m).device, None);

    let ignored = f.add_monitor(Monitor {
        ignore: true,
        ..Monitor::default()
    });
    let before = f.trace.len();
    pulse_output::free(&mut f, ignored);
    assert_eq!(f.trace.len(), before);
}

#[test]
fn create_registers_and_destroy_stops_last_queue() {
    let mut f = Fake::new();
    let s = f.add_source(SourceData::default());
    let m = pulse_output::create(&mut f, s).expect("create");
    assert_eq!(f.registered, vec![m]);
    assert!(f.trace.contains(&"add_capture_callback".to_string()));

    pulse_output::destroy(&mut f, Some(m));
    assert!(f.registered.is_empty());
    assert!(f.trace.contains(&"destroy_queue".to_string()));
    assert!(f.trace.contains(&"release_monitor".to_string()));
    assert_eq!(f.m(m).device, None);
}

/// #7905: the last monitor and its queue can leave while a new one opens.
#[test]
fn a_monitor_that_replaces_the_last_one_has_a_queue() {
    let mut f = Fake::new();
    let s = f.add_source(SourceData::default());
    f.last_one_leaves_before_register = true;
    let m = pulse_output::create(&mut f, s).expect("create");
    assert!(!pulse_output::sink_events_stopped(&mut f));

    // A monitor registered after this one has left finds no queue, and one
    // registered before it keeps the queue: both decided under one lock.
    pulse_output::destroy(&mut f, Some(m));
    assert_eq!(steps(&f, "take_queue under the monitors lock"), 1);
    assert_eq!(steps(&f, "take_queue"), 0);
    assert_eq!(steps(&f, "destroy_queue"), 1);
}

/// #7931: no sink event reaches a monitor before it is listed, so it looks
/// once whether its sink (index 0 here) changed since it opened.
#[test]
fn a_listed_monitor_looks_for_a_missed_sink_event() {
    for (found, reopened) in [
        (None, 0),                // the server did not answer
        (Some(0), 0),             // the same sink
        (Some(5), 1),             // unplugged and plugged again
        (Some(INVALID_INDEX), 1), // gone
    ] {
        let mut f = Fake::new();
        let s = f.add_source(SourceData::default());
        f.found_sink = found;
        let m = pulse_output::create(&mut f, s).expect("create");
        assert_eq!(f.looked_up, Some(b"dev".to_vec()));
        assert_eq!(steps(&f, "install_monitor"), reopened, "{found:?}");
        // One capture callback is left, whatever was opened again.
        assert_eq!(steps(&f, "add_capture_callback"), 1 + reopened);
        assert_eq!(steps(&f, "remove_capture_callback"), reopened);
        assert_eq!(f.registered, vec![m]);
        assert!(!f.monitors_locked);
    }
}

/// #7931: the lookup holds no lock, so its answer may come too late.
#[test]
fn a_late_answer_reopens_nothing_else() {
    type Meanwhile = fn(&mut Fake, M);

    fn destroyed(f: &mut Fake, m: M) {
        pulse_output::destroy(f, Some(m));
    }
    fn replaced_at_the_same_address(f: &mut Fake, m: M) {
        destroyed(f, m);
        let other = f.new_monitor();
        f.monitors[m.0 as usize] = f.m(other).clone();
        f.registered.push(m);
    }
    fn reset(f: &mut Fake, m: M) {
        reset_listed(f, m);
    }
    let cases: [(Meanwhile, usize, usize); 3] = [
        (destroyed, 0, 0),
        (replaced_at_the_same_address, 0, 1),
        (reset, 1, 1),
    ];
    for (case, (meanwhile, reopened, listed)) in cases.into_iter().enumerate() {
        let mut f = Fake::new();
        let s = f.add_source(SourceData::default());
        f.found_sink = Some(5);
        f.during_find_sink = Some(meanwhile);
        pulse_output::create(&mut f, s);
        assert!(f.during_find_sink.is_none());
        assert_eq!(steps(&f, "install_monitor"), reopened, "case {case}");
        assert_eq!(f.registered.len(), listed, "case {case}");
        assert!(!f.monitors_locked);
    }
}

/// #7981: a sink event or a lost stream opens a listed monitor again without
/// the monitors' lock, since the server may not answer. Its new stream is
/// installed only if the same opening is still listed then.
#[test]
fn a_reopen_asks_the_server_without_the_lock() {
    type Meanwhile = Option<fn(&mut Fake, M)>;

    fn destroyed(f: &mut Fake, m: M) {
        pulse_output::destroy(f, Some(m));
    }
    fn reset(f: &mut Fake, m: M) {
        reset_listed(f, m);
    }
    // What happens meanwhile, the streams installed, the monitors listed and
    // the source references taken (the reset takes one of its own).
    let cases: [(Meanwhile, usize, usize, usize); 3] = [
        (None, 1, 1, 1),
        (Some(destroyed), 0, 0, 1),
        // The reset installs its own stream; the late one is closed.
        (Some(reset), 1, 1, 2),
    ];
    for lost in [false, true] {
        for (case, (meanwhile, installed, listed, refs)) in cases.into_iter().enumerate() {
            let mut f = Fake::new();
            let m = playing_monitor(&mut f);
            f.during_sink_info = meanwhile;
            if lost {
                f.stream_failed.push(m);
                pulse_output::handle_stream_lost(&mut f);
            } else {
                f.mm(m).sink_idx = 5;
                f.reset_on_sink_event = true;
                let event = f.event_new(SUBSCRIPTION_EVENT_REMOVE, 5);
                pulse_output::handle_sink_event(&mut f, event);
                assert!(f.events.is_empty());
            }
            let what = format!("lost {lost}, case {case}");
            assert_eq!(f.sink_info_locked.first(), Some(&false), "{what}");
            assert_eq!(steps(&f, "install_monitor"), installed, "{what}");
            assert_eq!(f.registered.len(), listed, "{what}");
            // Each source reference is given back.
            assert_eq!(steps(&f, "source_get_ref"), refs, "{what}");
            assert_eq!(steps(&f, "source_release"), refs, "{what}");
            assert!(!f.monitors_locked, "{what}");
        }
    }
}

#[test]
fn an_ignored_monitor_starts_no_queue() {
    let mut f = Fake::new();
    let settings = f.add_settings(b"dev.monitor");
    let s = f.add_source(SourceData {
        output_flags: DO_NOT_SELF_MONITOR,
        settings: Some(settings),
        ..SourceData::default()
    });
    pulse_output::create(&mut f, s).expect("create");
    assert!(pulse_output::sink_events_stopped(&mut f));
}

#[test]
fn create_returns_none_when_init_fails_and_destroy_none_is_noop() {
    let mut f = Fake::new();
    let s = f.add_source(SourceData::default());
    f.monitoring_id = None;
    assert!(pulse_output::create(&mut f, s).is_none());
    assert!(f.registered.is_empty());
    assert!(f.trace.contains(&"release_monitor".to_string()));
    assert_eq!(f.monitoring_snapshots, 1);
    assert_eq!(f.device_current_checks, 1);
    assert_eq!(f.monitors_lock_depth, 0);

    let before = f.trace.len();
    pulse_output::destroy(&mut f, None);
    assert_eq!(f.trace.len(), before);
}

#[test]
fn reset_reopens_in_place_and_ignores_when_context_lost() {
    let mut f = Fake::new();
    let s = f.add_source(SourceData::default());
    let m = f.add_monitor(Monitor {
        source: Some(s),
        stream: true,
        device: Some(b"dev".to_vec()),
        format: SAMPLE_S16LE,
        ..Monitor::default()
    });
    f.registered.push(m);
    reset_listed(&mut f, m);
    assert!(f.trace.contains(&"install_monitor".to_string()));
    assert_eq!(f.m(m).source, Some(s));

    let mut f = Fake::new();
    let m = f.add_monitor(Monitor {
        source: Some(S(99)),
        stream: true,
        device: Some(b"dev".to_vec()),
        ..Monitor::default()
    });
    f.registered.push(m);
    f.monitoring_id = None;
    f.stream_state = Some(CONTEXT_FAILED);
    reset_listed(&mut f, m);
    assert!(f.m(m).ignore);
    assert!(!f.m(m).stream);
}

#[test]
fn reset_without_source_opens_nothing() {
    let mut f = Fake::new();
    let m = f.add_monitor(Monitor {
        stream: true,
        ..Monitor::default()
    });
    f.registered.push(m);
    reset_listed(&mut f, m);
    // Nothing is noted, so no new monitor is made, and none is left over.
    assert!(!f.trace.contains(&"note_reset".to_string()));
    assert_eq!(steps(&f, "new_monitor"), steps(&f, "release_monitor"));
    // The existing monitor is left untouched.
    assert!(f.m(m).stream);
}

/// #7981: `audio_monitor_reset()` runs with the monitors' lock held, so it
/// only notes the monitor; `audio_monitor_reset_finish()` opens it again
/// without the lock. A monitor stopped or reset again before its new stream
/// is installed gets that stream closed, and every source reference is given
/// back once.
#[test]
fn a_reset_asks_the_server_without_the_lock() {
    type Meanwhile = Option<fn(&mut Fake, M)>;

    fn destroyed(f: &mut Fake, m: M) {
        pulse_output::destroy(f, Some(m));
    }
    fn reset_again(f: &mut Fake, m: M) {
        reset_listed(f, m);
    }
    // What happens meanwhile, the streams installed, the monitors listed and
    // the source references taken.
    let cases: [(Meanwhile, usize, usize, usize); 3] = [
        (None, 1, 1, 1),
        (Some(destroyed), 0, 0, 1),
        // The second reset installs its own stream; the late one is closed.
        (Some(reset_again), 1, 1, 2),
    ];
    for (case, (meanwhile, installed, listed, refs)) in cases.into_iter().enumerate() {
        let mut f = Fake::new();
        let m = playing_monitor(&mut f);
        f.during_sink_info = meanwhile;

        f.monitors_lock();
        pulse_output::reset(&mut f, m);
        // Only noted: nothing asks the server yet.
        assert!(f.sink_info_locked.is_empty(), "case {case}");
        assert_eq!(steps(&f, "new_monitor"), 0, "case {case}");
        f.monitors_unlock();
        assert_eq!(f.note_locked, [true], "case {case}");

        pulse_output::reset_finish(&mut f);
        assert_eq!(f.sink_info_locked.first(), Some(&false), "case {case}");
        assert_eq!(steps(&f, "install_monitor"), installed, "case {case}");
        assert_eq!(f.registered.len(), listed, "case {case}");
        assert_eq!(steps(&f, "source_get_ref"), refs, "case {case}");
        assert_eq!(steps(&f, "source_release"), refs, "case {case}");
        assert!(f.noted_resets.is_empty(), "case {case}");
        assert!(!f.monitors_locked, "case {case}");

        // The list was taken: a second finish opens nothing.
        let before = steps(&f, "new_monitor");
        pulse_output::reset_finish(&mut f);
        assert_eq!(steps(&f, "new_monitor"), before, "case {case}");
    }
}

/// #7981: a sink event opens the monitor again for the old device and waits
/// for the server; the device changes meanwhile, and its reset is noted. The
/// older reopen gets its answer first: the reset gave the monitor a new
/// opening, so that stream is closed, and the reset's reopen installs the new
/// device.
#[test]
fn a_device_change_wins_over_an_older_reopen() {
    fn device_changed(f: &mut Fake, m: M) {
        f.monitoring_id = Some(b"new".to_vec());
        f.monitors_lock();
        pulse_output::reset(f, m);
        f.monitors_unlock();
    }
    for lost in [false, true] {
        let mut f = Fake::new();
        f.monitoring_id = Some(b"old".to_vec());
        let m = playing_monitor(&mut f);
        let before = f.m(m).opening;
        f.during_sink_info = Some(device_changed);
        if lost {
            f.stream_failed.push(m);
            pulse_output::handle_stream_lost(&mut f);
        } else {
            f.mm(m).sink_idx = 5;
            f.reset_on_sink_event = true;
            let event = f.event_new(SUBSCRIPTION_EVENT_REMOVE, 5);
            pulse_output::handle_sink_event(&mut f, event);
        }
        let what = format!("lost {lost}");
        assert_ne!(f.m(m).opening, before, "{what}: the reset renumbers");
        // The older reopen's stream, for the old device, is not installed.
        assert_eq!(steps(&f, "install_monitor"), 0, "{what}");

        pulse_output::reset_finish(&mut f);
        assert_eq!(steps(&f, "install_monitor"), 1, "{what}");
        assert_eq!(f.m(m).device.as_deref(), Some(&b"new"[..]), "{what}");
        assert_eq!(f.registered, [m], "{what}");
        assert_eq!(steps(&f, "source_get_ref"), 2, "{what}");
        assert_eq!(steps(&f, "source_release"), 2, "{what}");
        assert!(!f.monitors_locked, "{what}");
    }
}

#[test]
fn snapshot_preserves_null_and_empty_device_ids() {
    let mut f = Fake::new();
    let s = f.add_source(SourceData::default());
    f.monitoring_id = None;
    assert!(pulse_output::create(&mut f, s).is_none());
    assert_eq!(f.monitoring_snapshots, 1);
    assert_eq!(f.device_current_checks, 1);
    assert!(f.registered.is_empty());
    assert_eq!(f.monitors_lock_depth, 0);

    let mut f = Fake::new();
    let s = f.add_source(SourceData::default());
    f.monitoring_id = Some(Vec::new());
    f.default_device = Some(b"fallback-sink".to_vec());
    let m = pulse_output::create(&mut f, s).expect("empty id is a device");
    assert_eq!(f.m(m).device, Some(Vec::new()));
    assert_eq!(f.looked_up, Some(Vec::new()));
    assert_eq!(f.registered, vec![m]);
    assert_eq!(f.monitoring_snapshots, 1);
    assert_eq!(f.registration_checks, 1);
    assert_eq!(f.registration_rejections, 0);
    assert_eq!(f.monitors_max_lock_depth, 2);
    assert_eq!(f.monitors_lock_depth, 0);
    assert!(!f.monitors_locked);
    assert!(
        f.logs
            .iter()
            .any(|l| l.starts_with("started:") && l.ends_with(":false"))
    );
}

#[test]
fn empty_device_id_does_not_match_null_at_registration() {
    fn clear_device(f: &mut Fake) {
        f.monitoring_id = None;
    }
    let mut f = Fake::new();
    let s = f.add_source(SourceData::default());
    f.monitoring_id = Some(Vec::new());
    f.during_duplicate = Some(clear_device);
    assert!(pulse_output::create(&mut f, s).is_none());
    assert_eq!(f.monitoring_snapshots, 2);
    assert_eq!(f.registration_checks, 1);
    assert_eq!(f.registration_rejections, 1);
    assert_eq!(f.device_current_checks, 1);
    assert!(f.registered.is_empty());
    assert_eq!(f.monitors_lock_depth, 0);
}

#[test]
fn change_during_open_retries_and_registers_current_device() {
    fn switch_device(f: &mut Fake) {
        if f.monitoring_id.as_deref() == Some(b"dev") {
            f.monitoring_id = Some(b"new".to_vec());
        }
    }
    let mut f = Fake::new();
    let s = f.add_source(SourceData::default());
    f.during_connect = Some(switch_device);
    let m = pulse_output::create(&mut f, s).expect("retry registers");
    assert_eq!(f.monitoring_snapshots, 2);
    assert_eq!(f.registration_checks, 2);
    assert_eq!(f.registration_rejections, 1);
    assert_eq!(f.registered, vec![m]);
    assert_eq!(f.m(m).device, Some(b"new".to_vec()));
    assert_eq!(steps(&f, "connect_playback"), 2);
    assert_eq!(steps(&f, "add_capture_callback"), 1);
    assert!(
        f.logs
            .contains(&format!("started:{:?}:false", Some(&b"new"[..])))
    );
    assert_eq!(f.monitors_max_lock_depth, 2);
    assert_eq!(f.monitors_lock_depth, 0);
    assert!(!f.monitors_locked);
}

#[test]
fn change_during_failed_open_retries_without_keeping_stale_monitor() {
    fn change_and_fail_once(f: &mut Fake) {
        if f.monitoring_id.as_deref() == Some(b"dev") {
            f.monitoring_id = Some(b"new".to_vec());
            f.connect = -1;
        } else {
            f.connect = 0;
        }
    }
    let mut f = Fake::new();
    let s = f.add_source(SourceData::default());
    f.during_connect = Some(change_and_fail_once);
    let m = pulse_output::create(&mut f, s).expect("retry opens");
    assert_eq!(f.monitoring_snapshots, 2);
    assert_eq!(f.device_current_checks, 1);
    assert_eq!(f.registration_checks, 1);
    assert_eq!(f.registration_rejections, 0);
    assert_eq!(f.registered, vec![m]);
    assert_eq!(f.m(m).device, Some(b"new".to_vec()));
    assert_eq!(steps(&f, "new_monitor"), 2);
    assert_eq!(steps(&f, "release_monitor"), 2);
    assert!(f.logs.contains(&"no_connect".to_string()));
    assert_eq!(f.monitors_lock_depth, 0);
    assert!(!f.monitors_locked);
}

#[test]
fn failed_open_with_unchanged_device_is_not_retried() {
    let mut f = Fake::new();
    let s = f.add_source(SourceData::default());
    f.connect = -1;
    assert!(pulse_output::create(&mut f, s).is_none());
    assert_eq!(f.monitoring_snapshots, 1);
    assert_eq!(f.device_current_checks, 1);
    assert_eq!(f.registration_checks, 0);
    assert_eq!(steps(&f, "new_monitor"), 1);
    assert_eq!(steps(&f, "release_monitor"), 1);
    assert_eq!(f.logs.iter().filter(|l| *l == "no_connect").count(), 1);
    assert!(f.registered.is_empty());
    assert_eq!(f.monitors_lock_depth, 0);
}

#[test]
fn create_gives_up_after_bounded_attempts_when_registration_keeps_changing() {
    fn keep_changing(f: &mut Fake) {
        f.monitoring_id = Some(format!("dev-{}", f.monitoring_snapshots).into_bytes());
    }
    let mut f = Fake::new();
    let s = f.add_source(SourceData::default());
    f.during_duplicate = Some(keep_changing);
    assert!(pulse_output::create(&mut f, s).is_none());
    assert_eq!(f.monitoring_snapshots, 8);
    assert_eq!(f.registration_checks, 8);
    assert_eq!(f.registration_rejections, 8);
    assert!(f.registered.is_empty());
    assert_eq!(steps(&f, "new_monitor"), 8);
    assert_eq!(steps(&f, "connect_playback"), 8);
    assert_eq!(steps(&f, "add_capture_callback"), 0);
    assert_eq!(steps(&f, "remove_capture_callback"), 8);
    assert_eq!(f.monitors_max_lock_depth, 2);
    assert_eq!(f.monitors_lock_depth, 0);
    assert!(!f.monitors_locked);
}

#[test]
fn create_gives_up_after_bounded_attempts_when_failed_open_keeps_changing() {
    fn keep_failing(f: &mut Fake) {
        f.monitoring_id = Some(format!("dev-{}", f.monitoring_snapshots).into_bytes());
        f.connect = -1;
    }
    let mut f = Fake::new();
    let s = f.add_source(SourceData::default());
    f.during_connect = Some(keep_failing);
    assert!(pulse_output::create(&mut f, s).is_none());
    assert_eq!(f.monitoring_snapshots, 8);
    assert_eq!(f.device_current_checks, 8);
    assert_eq!(f.registration_checks, 0);
    assert_eq!(steps(&f, "new_monitor"), 8);
    assert_eq!(steps(&f, "release_monitor"), 8);
    assert_eq!(f.logs.iter().filter(|l| *l == "no_connect").count(), 8);
    assert!(f.registered.is_empty());
    assert_eq!(f.monitors_lock_depth, 0);
    assert!(!f.monitors_locked);
}

#[test]
fn init_snapshots_once_and_keeps_id_when_global_changes_during_open() {
    fn switch_device(f: &mut Fake) {
        if f.monitoring_id.as_deref() == Some(b"dev") {
            f.monitoring_id = Some(b"new".to_vec());
        }
    }
    let mut f = Fake::new();
    let s = f.add_source(SourceData::default());
    let m = f.add_monitor(Monitor {
        format: SAMPLE_S16LE,
        ..Monitor::default()
    });
    f.during_connect = Some(switch_device);
    assert!(pulse_output::init(&mut f, m, s));
    assert_eq!(f.monitoring_snapshots, 1);
    assert_eq!(f.device_current_checks, 0);
    assert_eq!(f.m(m).device, Some(b"dev".to_vec()));
    assert_eq!(f.monitoring_id, Some(b"new".to_vec()));
    assert!(
        f.logs
            .contains(&format!("started:{:?}:false", Some(&b"dev"[..])))
    );
    assert_eq!(f.monitors_lock_depth, 0);
}

#[test]
fn create_fallback_lookup_uses_snapshot_instead_of_default_device() {
    let mut f = Fake::new();
    f.monitoring_id = Some(b"chosen".to_vec());
    f.default_device = Some(b"fallback-sink".to_vec());
    f.new_monitor_format = SAMPLE_INVALID;
    f.fallback_format = Some(SAMPLE_S16LE);
    f.sink_named = true;
    f.found_sink = Some(INVALID_INDEX);
    let s = f.add_source(SourceData::default());
    let m = pulse_output::create(&mut f, s).expect("fallback create");
    assert!(f.m(m).fallback);
    assert_eq!(f.m(m).device, Some(b"fallback-sink".to_vec()));
    assert_eq!(f.m(m).format, SAMPLE_S16LE);
    assert_eq!(f.looked_up.as_deref(), Some(&b"chosen"[..]));
    assert_eq!(f.monitoring_snapshots, 1);
    assert_eq!(f.registration_checks, 1);
    assert_eq!(f.registered, vec![m]);
    assert!(f.logs.iter().any(|l| l.starts_with("fallback:")));
    assert!(
        f.logs
            .iter()
            .any(|l| l.starts_with("started:") && l.ends_with(":true"))
    );
    assert_eq!(f.monitors_lock_depth, 0);
    assert!(!f.monitors_locked);
}
