//! Tier 1 tests for `obs_audio_monitoring::wasapi_monitor`: the eight
//! lifecycle functions of `libobs/audio-monitoring/win32/wasapi-output.c.h`.
//!
//! Each test drives the fake host (`wasapi_fake.rs`) and asserts the C's
//! branch order, its log lines and the state it leaves in `struct
//! audio_monitor`. The Tier 3 parity test compares the same scenarios against
//! the unchanged C original.

use obs_audio_monitoring::pulse_monitor::DO_NOT_SELF_MONITOR;
use obs_audio_monitoring::wasapi_monitor::{
    self, Host, Log, MAX_MONITOR_CREATE_ATTEMPTS, MixFormat, SOURCE_VIDEO,
};
use obs_audio_monitoring::wasapi_retry::Retry;

use super::wasapi_fake::{Fake, Source};

/// The C's `FAILED(hr)` side: any negative HRESULT.
const E_FAIL: i32 = -1;

/// A source that is not self-monitoring and has no video.
fn plain_source(fake: &mut Fake) -> usize {
    fake.add_source(Source::default())
}

/// A monitor whose device could not be opened at create time is kept: it is
/// registered with its callback, has no WASAPI objects, and waits one second
/// before its next try (#8012).
fn assert_waiting(fake: &Fake, monitor: usize, source: usize) {
    let m = fake.monitor(monitor);
    assert!(!m.ignore);
    assert!(!m.client);
    assert!(!m.render);
    assert!(!m.resampler);
    assert!(m.stream_lost);
    assert_eq!(m.retry, Retry::first(fake.playback_now_ns));
    assert_eq!(fake.registered, vec![monitor]);
    assert_eq!(fake.monitors.len(), 1);
    assert!(fake.source(source).callback);
}

#[test]
fn create_without_a_device_id_is_refused() {
    let mut fake = Fake::new();
    fake.device_id = None;
    let source = plain_source(&mut fake);

    assert_eq!(wasapi_monitor::create(&mut fake, source), None);

    assert_eq!(fake.count("create_enumerator"), 0);
    assert!(fake.registered.is_empty());
    assert!(!fake.source(source).callback);
    // `fail:` -> audio_monitor_free() on the stack struct: the callback is
    // removed whether or not it was ever added, then the resampler, the queue
    // and the buffer, and the C returns NULL.
    assert_eq!(
        fake.trace,
        vec![
            "log",
            "remove_callback",
            "resampler_destroy",
            "deque_free",
            "buffer_free"
        ]
    );
    assert_eq!(fake.logs.len(), 1);
    assert_eq!(fake.logs[0].1, Log::NoDeviceId);
    assert_eq!(fake.logs[0].0, "source");
}

#[test]
fn create_registers_and_opens_the_device_in_c_order() {
    let mut fake = Fake::new();
    let source = plain_source(&mut fake);

    let monitor = wasapi_monitor::create(&mut fake, source).expect("init succeeds");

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
            "add_callback",
        ]
    );
    assert_eq!(fake.registered, vec![monitor]);
    assert!(fake.source(source).callback);

    let m = fake.monitor(monitor);
    assert_eq!(m.source, Some(source));
    assert!(m.client);
    assert!(m.render);
    assert!(m.resampler);
    assert_eq!(m.sample_rate, 48_000);
    assert_eq!(m.channels, 2);
    assert!(!m.source_has_video);
    assert!(!m.ignore);
    assert!(!m.locked);
    assert!(fake.logs.is_empty());
}

#[test]
fn the_default_id_uses_get_default_endpoint_and_any_other_uses_get_device() {
    let mut fake = Fake::new();
    fake.device_id = Some(b"speaker-id");
    let source = plain_source(&mut fake);

    wasapi_monitor::create(&mut fake, source).expect("init succeeds");

    assert_eq!(&fake.trace[..2], &["create_enumerator", "get_device"]);
    assert_eq!(fake.count("get_device"), 1);
    assert_eq!(fake.count("get_default_endpoint"), 0);
}

#[test]
fn init_stores_the_source_and_refuses_without_an_id() {
    let mut fake = Fake::new();
    fake.device_id = None;
    let monitor = wasapi_monitor::Host::new_monitor(&mut fake);
    let source = plain_source(&mut fake);

    assert!(!wasapi_monitor::init(&mut fake, monitor, source));

    assert_eq!(fake.monitor(monitor).source, Some(source));
    assert_eq!(fake.logs.len(), 1);
    assert_eq!(fake.logs[0].1, Log::NoDeviceId);
    assert_eq!(fake.count("create_enumerator"), 0);
    assert!(!fake.monitor(monitor).client);
}

#[test]
fn set_device_id_replaces_the_snapshot_and_preserves_null_empty_and_raw_bytes() {
    let mut fake = Fake::new();
    let monitor = wasapi_monitor::Host::new_monitor(&mut fake);

    wasapi_monitor::Host::set_device_id(&mut fake, monitor, Some(b"first\xFF\x80"));
    assert_eq!(
        fake.monitor(monitor).device_id.as_deref(),
        Some(&b"first\xFF\x80"[..])
    );
    wasapi_monitor::Host::set_device_id(&mut fake, monitor, Some(b""));
    assert_eq!(fake.monitor(monitor).device_id.as_deref(), Some(&b""[..]));
    wasapi_monitor::Host::set_device_id(&mut fake, monitor, None);
    assert_eq!(fake.monitor(monitor).device_id, None);

    fake.device_id = Some(b"speaker-id");
    assert!(wasapi_monitor::init_wasapi(&mut fake, monitor));
    assert_eq!(
        fake.monitor(monitor).device_id.as_deref(),
        Some(&b"speaker-id"[..])
    );
    fake.device_id = Some(b"other-device");
    assert_eq!(
        fake.monitor(monitor).device_id.as_deref(),
        Some(&b"speaker-id"[..]),
        "the monitor keeps its own snapshot, not the changed global"
    );
}

#[test]
fn init_and_free_store_and_clear_the_snapshot_in_every_outcome() {
    let mut fake = Fake::new();
    let source = plain_source(&mut fake);

    let refused = wasapi_monitor::Host::new_monitor(&mut fake);
    wasapi_monitor::Host::set_device_id(&mut fake, refused, Some(b"old"));
    fake.device_id = None;
    assert!(!wasapi_monitor::init(&mut fake, refused, source));
    assert_eq!(fake.monitor(refused).device_id, None);
    wasapi_monitor::free(&mut fake, refused);
    assert_eq!(fake.monitor(refused).device_id, None);

    let ignored_source = fake.add_source(Source {
        output_flags: DO_NOT_SELF_MONITOR,
        settings_device_id: Some(b""),
        ..Source::default()
    });
    let ignored = wasapi_monitor::Host::new_monitor(&mut fake);
    wasapi_monitor::Host::set_device_id(&mut fake, ignored, Some(b"old"));
    fake.device_id = Some(b"");
    assert!(wasapi_monitor::init(&mut fake, ignored, ignored_source));
    assert!(fake.monitor(ignored).ignore);
    assert_eq!(fake.monitor(ignored).device_id.as_deref(), Some(&b""[..]));
    wasapi_monitor::free(&mut fake, ignored);
    assert_eq!(fake.monitor(ignored).device_id, None);
    assert!(fake.monitor(ignored).ignore);

    let failed = wasapi_monitor::Host::new_monitor(&mut fake);
    wasapi_monitor::Host::set_device_id(&mut fake, failed, Some(b"old"));
    fake.device_id = Some(b"device-\xFF");
    fake.enumerator = E_FAIL;
    assert!(!wasapi_monitor::init(&mut fake, failed, source));
    assert_eq!(
        fake.monitor(failed).device_id.as_deref(),
        Some(&b"device-\xFF"[..])
    );
    wasapi_monitor::free(&mut fake, failed);
    assert_eq!(fake.monitor(failed).device_id, None);
}

#[test]
fn create_keeps_the_snapshot_when_the_open_fails_and_refuses_without_one() {
    let mut fake = Fake::new();
    fake.initialize_stream = false;
    let source = plain_source(&mut fake);
    let monitor = wasapi_monitor::create(&mut fake, source).expect("the monitor waits");
    assert_waiting(&fake, monitor, source);
    assert_eq!(
        fake.monitor(monitor).device_id.as_deref(),
        Some(&b"default"[..])
    );

    let mut fake = Fake::new();
    fake.device_id = None;
    let source = plain_source(&mut fake);
    assert_eq!(wasapi_monitor::create(&mut fake, source), None);
    assert!(fake.monitors.is_empty());
}

#[test]
fn reset_stores_empty_and_raw_ids_and_a_failed_reset_stores_the_current_id() {
    let mut fake = Fake::new();
    fake.device_id = Some(b"old-device");
    let source = plain_source(&mut fake);
    let monitor = wasapi_monitor::create(&mut fake, source).expect("init succeeds");
    fake.change_device_at("get_device", Some(b"new-\xFF"));

    wasapi_monitor::reset(&mut fake, monitor);

    assert_eq!(
        fake.monitor(monitor).device_id.as_deref(),
        Some(&b"new-\xFF"[..])
    );

    fake.device_id = Some(b"");
    wasapi_monitor::reset(&mut fake, monitor);
    assert_eq!(fake.monitor(monitor).device_id.as_deref(), Some(&b""[..]));

    // A reset that fails still leaves the monitor holding the current device
    // id, so the playback path's next retry opens that device (#8045).
    fake.device_id = Some(b"later\x80");
    fake.enumerator = E_FAIL;
    wasapi_monitor::reset(&mut fake, monitor);
    let m = fake.monitor(monitor);
    assert_eq!(
        m.device_id.as_deref(),
        Some(&b"later\x80"[..]),
        "a failed reset stores the current id on the existing monitor"
    );
    assert!(m.client, "the failed reset does not replace the monitor");
    assert_eq!(fake.monitors.len(), 1);
    assert_eq!(fake.registered, vec![monitor]);
}

#[test]
fn an_ignored_monitor_does_nothing() {
    let mut fake = Fake::new();
    let source = fake.add_source(Source {
        output_flags: DO_NOT_SELF_MONITOR,
        settings_device_id: Some(b"default"),
        ..Source::default()
    });

    let monitor = wasapi_monitor::create(&mut fake, source).expect("init succeeds");

    // The C records the match, marks the monitor ignored and returns true
    // without touching WASAPI; init_final() then returns at once.
    assert_eq!(fake.trace, vec!["self_monitor_matches"]);
    let m = fake.monitor(monitor);
    assert!(m.ignore);
    assert!(!m.client);
    assert!(!m.render);
    assert!(!m.resampler);
    assert!(!m.locked);
    assert_eq!(fake.registered, vec![monitor]);
    assert!(!fake.source(source).callback);

    fake.clear_trace();
    wasapi_monitor::free(&mut fake, monitor);
    assert!(fake.trace.is_empty(), "free() returns at once when ignored");
}

#[test]
fn a_self_monitoring_source_on_another_device_opens_wasapi() {
    let mut fake = Fake::new();
    let source = Source {
        output_flags: DO_NOT_SELF_MONITOR,
        settings_device_id: Some(b"another-device"),
        ..Source::default()
    };
    let source = fake.add_source(source);

    let monitor = wasapi_monitor::create(&mut fake, source).expect("init succeeds");

    assert_eq!(fake.trace[0], "self_monitor_matches");
    assert_eq!(fake.trace[1], "create_enumerator");
    assert!(!fake.monitor(monitor).ignore);
    assert!(fake.monitor(monitor).client);
    assert!(fake.source(source).callback);
}

#[test]
fn init_final_records_video_and_adds_the_callback() {
    let mut fake = Fake::new();
    let source = fake.add_source(Source {
        output_flags: SOURCE_VIDEO,
        ..Source::default()
    });
    let monitor = wasapi_monitor::Host::new_monitor(&mut fake);
    wasapi_monitor::Host::set_source(&mut fake, monitor, source);

    wasapi_monitor::init_final(&mut fake, monitor);

    assert!(fake.monitor(monitor).source_has_video);
    assert!(fake.source(source).callback);
    assert_eq!(fake.trace, vec!["add_callback"]);
}

#[test]
fn init_failure_after_the_resampler_tears_down_in_c_order() {
    let mut fake = Fake::new();
    fake.buffer_size = E_FAIL;
    let source = plain_source(&mut fake);

    let monitor = wasapi_monitor::create(&mut fake, source).expect("the monitor waits");

    let tail = fake.trace_from("buffer_size");
    assert_eq!(
        tail,
        &[
            "buffer_size",
            "log",
            "finish_init",
            "remove_callback",
            "stop",
            "release_client",
            "resampler_destroy",
            "deque_free",
            "buffer_free",
            "now_ns",
            "add_callback",
        ]
    );
    assert_eq!(fake.logs.len(), 1);
    assert_eq!(fake.logs[0].1, Log::GetBufferSize { hr: E_FAIL });
    // The resampler existed, so the client was stopped and released, and the
    // monitor is kept without any of it.
    assert_eq!(fake.count("release_render"), 0);
    assert_waiting(&fake, monitor, source);
}

#[test]
fn a_failed_stream_initialization_stops_before_the_resampler() {
    let mut fake = Fake::new();
    fake.initialize_stream = false;
    let source = plain_source(&mut fake);

    let monitor = wasapi_monitor::create(&mut fake, source).expect("the monitor waits");

    // The C's `if (!low_latency_initialized)` block fails before the
    // resampler and the render client exist; only the client is left to free.
    assert_eq!(
        fake.trace_from("initialize_stream"),
        &[
            "initialize_stream",
            "finish_init",
            "remove_callback",
            "stop",
            "release_client",
            "resampler_destroy",
            "deque_free",
            "buffer_free",
            "now_ns",
            "add_callback",
        ]
    );
    assert_eq!(fake.count("output_info"), 0);
    assert_eq!(fake.count("resampler_create"), 0);
    assert!(fake.logs.is_empty());
    assert_waiting(&fake, monitor, source);
}

#[test]
fn a_failed_resampler_tears_down_before_the_buffer_size() {
    let mut fake = Fake::new();
    fake.resampler = false;
    let source = plain_source(&mut fake);

    let monitor = wasapi_monitor::create(&mut fake, source).expect("the monitor waits");

    // audio_resampler_create() returning NULL is the C's silent `goto fail`.
    assert_eq!(
        fake.trace_from("resampler_create"),
        &[
            "resampler_create",
            "finish_init",
            "remove_callback",
            "stop",
            "release_client",
            "resampler_destroy",
            "deque_free",
            "buffer_free",
            "now_ns",
            "add_callback",
        ]
    );
    assert_eq!(fake.count("buffer_size"), 0);
    assert!(fake.logs.is_empty());
    assert_waiting(&fake, monitor, source);
}

#[test]
fn a_failed_render_client_leaves_nothing_to_release() {
    let mut fake = Fake::new();
    fake.render_client = E_FAIL;
    let source = plain_source(&mut fake);

    let monitor = wasapi_monitor::create(&mut fake, source).expect("the monitor waits");

    assert_eq!(
        fake.trace_from("get_render_client"),
        &[
            "get_render_client",
            "log",
            "finish_init",
            "remove_callback",
            "stop",
            "release_client",
            "resampler_destroy",
            "deque_free",
            "buffer_free",
            "now_ns",
            "add_callback",
        ]
    );
    assert_eq!(fake.logs[0].1, Log::GetRenderClient { hr: E_FAIL });
    assert_eq!(fake.count("release_render"), 0);
    assert_eq!(fake.count("start"), 0);
    assert_waiting(&fake, monitor, source);
}

#[test]
fn a_failed_start_releases_the_render_client_it_got() {
    let mut fake = Fake::new();
    fake.start = E_FAIL;
    let source = plain_source(&mut fake);

    let monitor = wasapi_monitor::create(&mut fake, source).expect("the monitor waits");

    assert_eq!(
        fake.trace_from("start"),
        &[
            "start",
            "log",
            "finish_init",
            "remove_callback",
            "stop",
            "release_client",
            "release_render",
            "resampler_destroy",
            "deque_free",
            "buffer_free",
            "now_ns",
            "add_callback",
        ]
    );
    assert_eq!(fake.logs[0].1, Log::Start { hr: E_FAIL });
    assert_waiting(&fake, monitor, source);
}

#[test]
fn a_failed_activate_leaves_no_client_to_stop() {
    let mut fake = Fake::new();
    fake.activate = E_FAIL;
    let source = plain_source(&mut fake);

    let monitor = wasapi_monitor::create(&mut fake, source).expect("the monitor waits");

    assert_eq!(
        fake.trace_from("activate"),
        &[
            "activate",
            "release_device",
            "log",
            "finish_init",
            "remove_callback",
            "resampler_destroy",
            "deque_free",
            "buffer_free",
            "now_ns",
            "add_callback",
        ]
    );
    assert_eq!(fake.logs[0].1, Log::Activate { hr: E_FAIL });
    assert_eq!(fake.count("stop"), 0);
    assert_eq!(fake.count("release_client"), 0);
    assert_waiting(&fake, monitor, source);
}

#[test]
fn a_failed_mix_format_logs_after_the_device_is_released() {
    let mut fake = Fake::new();
    fake.mix_format_hr = E_FAIL;
    let source = plain_source(&mut fake);

    let monitor = wasapi_monitor::create(&mut fake, source).expect("the monitor waits");

    assert_eq!(
        fake.trace_from("activate"),
        &[
            "activate",
            "release_device",
            "get_mix_format",
            "log",
            "finish_init",
            "remove_callback",
            "stop",
            "release_client",
            "resampler_destroy",
            "deque_free",
            "buffer_free",
            "now_ns",
            "add_callback",
        ]
    );
    assert_eq!(fake.logs[0].1, Log::GetMixFormat { hr: E_FAIL });
    assert_waiting(&fake, monitor, source);
}

#[test]
fn no_speaker_layout_fails_after_storing_the_device_format() {
    let mut fake = Fake::new();
    fake.mix_format = MixFormat {
        sample_rate: 48_000,
        channels: 2,
        channel_mask: 0x3F,
    };
    let monitor = wasapi_monitor::Host::new_monitor(&mut fake);
    let source = plain_source(&mut fake);
    wasapi_monitor::Host::set_source(&mut fake, monitor, source);

    assert!(!wasapi_monitor::init_wasapi(&mut fake, monitor));

    // The C stores the device format, then computes the layout and fails.
    assert_eq!(fake.monitor(monitor).sample_rate, 48_000);
    assert_eq!(fake.monitor(monitor).channels, 2);
    assert!(!fake.monitor(monitor).resampler);
    assert_eq!(
        fake.trace_from("output_info"),
        &["output_info", "log", "finish_init"]
    );
    assert_eq!(
        fake.logs[0].1,
        Log::NoSpeakerLayout {
            channels: 2,
            channel_mask: 0x3F
        }
    );
    assert_eq!(fake.count("resampler_create"), 0);
}

#[test]
fn reset_frees_the_old_client_before_installing_the_new_one() {
    let mut fake = Fake::new();
    let source = plain_source(&mut fake);
    let monitor = wasapi_monitor::create(&mut fake, source).expect("init succeeds");
    fake.clear_trace();

    wasapi_monitor::reset(&mut fake, monitor);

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
            "remove_callback",
            "stop",
            "release_client",
            "release_render",
            "resampler_destroy",
            "deque_free",
            "buffer_free",
            "add_callback",
        ]
    );
    let release = fake.position("release_client").expect("the old client");
    let add = fake.position("add_callback").expect("the new callback");
    assert!(release < add, "the old client goes before the new callback");

    // `*monitor = new_monitor`: the same shell, the new state, one entry in
    // obs->audio.monitors, and the second shell is gone.
    assert_eq!(fake.registered, vec![monitor]);
    assert_eq!(fake.monitors.len(), 1);
    let m = fake.monitor(monitor);
    assert!(m.client);
    assert!(m.render);
    assert!(m.resampler);
    assert_eq!(m.sample_rate, 48_000);
    assert_eq!(m.device_id, Some(b"default".to_vec()));
    assert!(!m.locked);
    assert!(fake.source(source).callback);
}

#[test]
fn reset_failure_keeps_the_old_monitor() {
    let mut fake = Fake::new();
    let source = plain_source(&mut fake);
    let monitor = wasapi_monitor::create(&mut fake, source).expect("init succeeds");
    fake.clear_trace();
    fake.enumerator = E_FAIL;

    wasapi_monitor::reset(&mut fake, monitor);

    assert_eq!(
        fake.trace,
        vec![
            "create_enumerator",
            "log",
            "remove_callback",
            "resampler_destroy",
            "deque_free",
            "buffer_free",
        ]
    );
    assert_eq!(fake.logs[0].1, Log::CreateEnumerator { hr: E_FAIL });
    // The old monitor keeps playing; nothing installed the failed one, and the
    // failed init never added a second callback.
    assert_eq!(fake.count("add_callback"), 0);
    assert_eq!(fake.count("stop"), 0);
    assert_eq!(fake.monitors.len(), 1);
    let m = fake.monitor(monitor);
    assert!(m.client);
    assert!(m.render);
    assert!(m.resampler);
    assert_eq!(m.device_id, Some(b"default".to_vec()));
    assert!(!m.locked);
}

#[test]
fn destroy_null_is_a_no_op() {
    let mut fake = Fake::new();
    let source = plain_source(&mut fake);
    let monitor = wasapi_monitor::create(&mut fake, source).expect("init succeeds");
    fake.clear_trace();

    wasapi_monitor::destroy(&mut fake, None);

    assert!(fake.trace.is_empty());
    assert_eq!(fake.registered, vec![monitor]);
    assert_eq!(fake.monitors.len(), 1);
}

#[test]
fn destroy_frees_unregisters_and_releases_the_shell() {
    let mut fake = Fake::new();
    let source = plain_source(&mut fake);
    let monitor = wasapi_monitor::create(&mut fake, source).expect("init succeeds");
    fake.clear_trace();

    wasapi_monitor::destroy(&mut fake, Some(monitor));

    assert_eq!(
        fake.trace,
        vec![
            "remove_callback",
            "stop",
            "release_client",
            "release_render",
            "resampler_destroy",
            "deque_free",
            "buffer_free",
        ]
    );
    assert!(fake.registered.is_empty());
    assert!(fake.monitors.is_empty());
    assert!(!fake.source(source).callback);
}

#[test]
fn free_clears_the_device_id_after_removing_the_callback() {
    let mut fake = Fake::new();
    let source = plain_source(&mut fake);
    let monitor = wasapi_monitor::create(&mut fake, source).expect("init succeeds");
    fake.clear_trace();

    // The fake host panics if a live monitor's snapshot is freed while its
    // capture callback is still registered (#8045).
    wasapi_monitor::free(&mut fake, monitor);

    assert_eq!(
        fake.trace,
        vec![
            "remove_callback",
            "stop",
            "release_client",
            "release_render",
            "resampler_destroy",
            "deque_free",
            "buffer_free",
        ]
    );
    assert_eq!(fake.monitor(monitor).device_id, None);
    assert!(!fake.source(source).callback);
}

#[test]
fn free_for_reconnect_drops_the_render_client_before_the_client() {
    let mut fake = Fake::new();
    let source = plain_source(&mut fake);
    let monitor = wasapi_monitor::create(&mut fake, source).expect("init succeeds");
    fake.clear_trace();

    wasapi_monitor::free_for_reconnect(&mut fake, monitor);

    assert_eq!(
        fake.trace,
        vec![
            "stop",
            "release_render",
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
    // The reconnect path does not touch the callback.
    assert!(fake.source(source).callback);
}

#[test]
fn a_create_whose_endpoint_cannot_be_opened_keeps_the_monitor_waiting() {
    let mut fake = Fake::new();
    fake.default_endpoint = E_FAIL;
    let source = plain_source(&mut fake);

    let monitor = wasapi_monitor::create(&mut fake, source).expect("the monitor waits");

    assert_eq!(
        fake.trace_from("get_default_endpoint"),
        &[
            "get_default_endpoint",
            "log",
            "finish_init",
            "remove_callback",
            "resampler_destroy",
            "deque_free",
            "buffer_free",
            "now_ns",
            "add_callback",
        ]
    );
    assert_eq!(fake.logs.len(), 1);
    assert_eq!(fake.logs[0].1, Log::GetDevice { hr: E_FAIL });
    assert_eq!(
        fake.monitor(monitor).retry,
        Retry {
            wait_ns: 1_000_000_000,
            at_ns: fake.playback_now_ns + 1_000_000_000,
        }
    );
    assert_waiting(&fake, monitor, source);
}

#[test]
fn a_failed_create_for_an_explicit_endpoint_keeps_that_endpoint() {
    let mut fake = Fake::new();
    fake.device_id = Some(b"speaker-id");
    fake.device = E_FAIL;
    let source = plain_source(&mut fake);

    let monitor = wasapi_monitor::create(&mut fake, source).expect("the monitor waits");

    // The chosen endpoint is the only one tried: no fallback to the default
    // endpoint (#8011).
    assert_eq!(fake.count("get_device"), 1);
    assert_eq!(fake.count("get_default_endpoint"), 0);
    assert_eq!(fake.logs.len(), 1);
    assert_eq!(fake.logs[0].1, Log::GetDevice { hr: E_FAIL });
    assert_waiting(&fake, monitor, source);

    // It comes back: a reset opens it at once, still the chosen one.
    fake.device = 0;
    fake.playback_now_ns += 2_000_000_000;
    fake.clear_trace();
    wasapi_monitor::reset(&mut fake, monitor);

    assert!(fake.trace.starts_with(&["create_enumerator", "get_device"]));
    assert_eq!(fake.count("get_device"), 1);
    assert_eq!(fake.count("get_default_endpoint"), 0);
    let m = fake.monitor(monitor);
    assert!(m.client);
    assert!(m.render);
    assert!(m.resampler);
    assert!(!m.stream_lost);
    assert_eq!(m.retry, Retry::NONE);
}

#[test]
fn a_reset_opens_a_waiting_monitor_and_clears_its_wait() {
    let mut fake = Fake::new();
    fake.default_endpoint = E_FAIL;
    let source = plain_source(&mut fake);
    let monitor = wasapi_monitor::create(&mut fake, source).expect("the monitor waits");
    fake.clear_trace();
    fake.default_endpoint = 0;
    fake.playback_now_ns += 2_000_000_000;

    wasapi_monitor::reset(&mut fake, monitor);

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
            "remove_callback",
            "resampler_destroy",
            "deque_free",
            "buffer_free",
            "add_callback",
        ]
    );
    assert!(fake.logs.is_empty());
    assert_eq!(fake.registered, vec![monitor]);
    assert_eq!(fake.monitors.len(), 1);
    assert!(fake.source(source).callback);
    let m = fake.monitor(monitor);
    assert!(m.client);
    assert!(m.render);
    assert!(m.resampler);
    assert!(!m.stream_lost);
    assert_eq!(m.retry, Retry::NONE);
}

#[test]
fn a_failed_reset_while_waiting_restarts_the_wait() {
    let mut fake = Fake::new();
    fake.default_endpoint = E_FAIL;
    let source = plain_source(&mut fake);
    let monitor = wasapi_monitor::create(&mut fake, source).expect("the monitor waits");
    fake.clear_trace();
    fake.playback_now_ns += 5_000_000_000;

    wasapi_monitor::reset(&mut fake, monitor);

    // The second monitor is a fresh init, so its failure is logged; the wait
    // of the kept monitor starts again at one second from now.
    assert_eq!(
        fake.trace,
        vec![
            "create_enumerator",
            "get_default_endpoint",
            "log",
            "finish_init",
            "now_ns",
            "remove_callback",
            "resampler_destroy",
            "deque_free",
            "buffer_free",
        ]
    );
    assert_eq!(fake.logs.len(), 1);
    assert_eq!(fake.logs[0].1, Log::GetDevice { hr: E_FAIL });
    assert_waiting(&fake, monitor, source);
}

#[test]
fn destroying_a_waiting_monitor_removes_its_callback_and_frees_it() {
    let mut fake = Fake::new();
    fake.default_endpoint = E_FAIL;
    let source = plain_source(&mut fake);
    let monitor = wasapi_monitor::create(&mut fake, source).expect("the monitor waits");
    fake.clear_trace();

    wasapi_monitor::destroy(&mut fake, Some(monitor));

    assert_eq!(
        fake.trace,
        vec![
            "remove_callback",
            "resampler_destroy",
            "deque_free",
            "buffer_free",
        ]
    );
    assert!(fake.registered.is_empty());
    assert!(fake.monitors.is_empty());
    assert!(!fake.source(source).callback);
}

const FULL_INIT: &[&str] = &[
    "create_enumerator",
    "get_device",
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
];

const FREE_OPENED: &[&str] = &[
    "remove_callback",
    "stop",
    "release_client",
    "release_render",
    "resampler_destroy",
    "deque_free",
    "buffer_free",
];

const FREE_UNOPENED: &[&str] = &[
    "remove_callback",
    "resampler_destroy",
    "deque_free",
    "buffer_free",
];

#[test]
fn monitoring_device_id_preserves_null_and_empty() {
    let mut fake = Fake::new();
    fake.device_id = None;
    assert_eq!(Host::monitoring_device_id(&mut fake), None);

    fake.device_id = Some(b"");
    assert_eq!(Host::monitoring_device_id(&mut fake), Some(Vec::new()));
}

#[test]
fn an_empty_device_id_is_opened_as_an_explicit_device() {
    let mut fake = Fake::new();
    fake.device_id = Some(b"");
    let source = plain_source(&mut fake);

    let monitor = wasapi_monitor::create(&mut fake, source).expect("init succeeds");

    let mut expected = FULL_INIT.to_vec();
    expected.push("add_callback");
    assert_eq!(fake.trace, expected);
    assert_eq!(fake.opened_ids, vec![Some(Vec::new())]);
    assert!(fake.monitor(monitor).client);
    assert_eq!(fake.registered, vec![monitor]);
}

#[test]
fn self_monitor_matches_the_owned_snapshot_not_the_changed_global() {
    let mut fake = Fake::new();
    let source = fake.add_source(Source {
        output_flags: DO_NOT_SELF_MONITOR,
        settings_device_id: Some(b"default"),
        ..Source::default()
    });
    let monitor = Host::new_monitor(&mut fake);
    fake.change_device_at("self_monitor", Some(b"another-device"));

    assert!(wasapi_monitor::init(&mut fake, monitor, source));

    assert!(fake.monitor(monitor).ignore);
    assert_eq!(fake.trace, vec!["self_monitor_matches"]);
    assert_eq!(fake.count("create_enumerator"), 0);
    assert_eq!(fake.device_id, Some(&b"another-device"[..]));
}

#[test]
fn init_wasapi_opens_the_snapshot_taken_before_the_device_changes() {
    let mut fake = Fake::new();
    fake.device_id = Some(b"speaker-id");
    let source = plain_source(&mut fake);
    let monitor = Host::new_monitor(&mut fake);
    Host::set_source(&mut fake, monitor, source);
    fake.change_device_at("get_device", Some(b"new-device"));

    assert!(wasapi_monitor::init_wasapi(&mut fake, monitor));

    assert_eq!(fake.opened_ids, vec![Some(b"speaker-id".to_vec())]);
    assert_eq!(fake.count("get_device"), 1);
    assert!(fake.monitor(monitor).client);
    assert_eq!(fake.device_id, Some(&b"new-device"[..]));
}

#[test]
fn create_retries_and_plays_on_the_new_device_after_a_change_during_start() {
    let mut fake = Fake::new();
    fake.device_id = Some(b"speaker-id");
    let source = plain_source(&mut fake);
    fake.change_device_at("start", Some(b"new-device"));

    let monitor = wasapi_monitor::create(&mut fake, source).expect("the retry succeeds");

    let mut expected = FULL_INIT.to_vec();
    expected.extend_from_slice(FREE_OPENED);
    expected.extend_from_slice(FULL_INIT);
    expected.push("add_callback");
    assert_eq!(fake.trace, expected);
    assert_eq!(
        fake.opened_ids,
        vec![Some(b"speaker-id".to_vec()), Some(b"new-device".to_vec()),]
    );
    assert_eq!(fake.count("create_enumerator"), 2);
    assert_eq!(fake.registered, vec![monitor]);
    assert_eq!(fake.monitors.len(), 1);
    assert!(fake.monitor(monitor).client);
    assert!(fake.source(source).callback);
    assert!(fake.logs.is_empty());
}

#[test]
fn create_retries_after_a_stale_open_failure_without_setting_a_retry_wait() {
    let mut fake = Fake::new();
    fake.device_id = Some(b"speaker-id");
    fake.endpoint_results.push_back(E_FAIL);
    let source = plain_source(&mut fake);
    fake.change_device_at("get_device", Some(b"new-device"));

    let monitor = wasapi_monitor::create(&mut fake, source).expect("the retry succeeds");

    let mut expected = vec!["create_enumerator", "get_device", "log", "finish_init"];
    expected.extend_from_slice(FREE_UNOPENED);
    expected.extend_from_slice(FULL_INIT);
    expected.push("add_callback");
    assert_eq!(fake.trace, expected);
    assert_eq!(fake.logs.len(), 1);
    assert_eq!(fake.logs[0].1, Log::GetDevice { hr: E_FAIL });
    assert_eq!(fake.opened_ids, vec![Some(b"new-device".to_vec())]);
    assert_eq!(fake.count("now_ns"), 0);
    let m = fake.monitor(monitor);
    assert!(m.client);
    assert!(!m.stream_lost);
    assert_eq!(m.retry, Retry::NONE);
    assert_eq!(fake.registered, vec![monitor]);
}

#[test]
fn create_is_bounded_when_registration_keeps_going_stale() {
    const IDS: [&[u8]; 9] = [
        b"device-00",
        b"device-01",
        b"device-02",
        b"device-03",
        b"device-04",
        b"device-05",
        b"device-06",
        b"device-07",
        b"device-08",
    ];
    let mut fake = Fake::new();
    fake.device_id = Some(IDS[0]);
    let source = plain_source(&mut fake);
    for id in &IDS[1..] {
        fake.change_device_at("get_device", Some(id));
    }

    assert_eq!(wasapi_monitor::create(&mut fake, source), None);

    assert_eq!(fake.count("create_enumerator"), MAX_MONITOR_CREATE_ATTEMPTS);
    assert_eq!(fake.count("get_device"), MAX_MONITOR_CREATE_ATTEMPTS);
    assert_eq!(fake.count("remove_callback"), MAX_MONITOR_CREATE_ATTEMPTS);
    assert_eq!(fake.count("add_callback"), 0);
    assert!(fake.registered.is_empty());
    assert!(fake.monitors.is_empty());
    assert!(!fake.source(source).callback);
    assert_eq!(fake.device_id, Some(IDS[MAX_MONITOR_CREATE_ATTEMPTS]));
}

#[test]
fn reset_retries_and_installs_the_new_device_after_a_change_during_open() {
    let mut fake = Fake::new();
    fake.device_id = Some(b"speaker-id");
    let source = plain_source(&mut fake);
    let monitor = wasapi_monitor::create(&mut fake, source).expect("init succeeds");
    fake.clear_trace();
    fake.opened_ids.clear();
    fake.change_device_at("get_device", Some(b"new-device"));

    wasapi_monitor::reset(&mut fake, monitor);

    let mut expected = FULL_INIT.to_vec();
    expected.extend_from_slice(FULL_INIT);
    expected.extend_from_slice(FREE_OPENED);
    expected.extend_from_slice(FREE_OPENED);
    expected.push("add_callback");
    assert_eq!(fake.trace, expected);
    assert_eq!(
        fake.opened_ids,
        vec![Some(b"speaker-id".to_vec()), Some(b"new-device".to_vec()),]
    );
    assert_eq!(fake.count("create_enumerator"), 2);
    assert_eq!(fake.registered, vec![monitor]);
    assert_eq!(fake.monitors.len(), 1);
    let m = fake.monitor(monitor);
    assert!(m.client);
    assert!(m.render);
    assert!(m.resampler);
    assert_eq!(m.device_id, Some(b"new-device".to_vec()));
    assert!(!m.locked);
    assert!(fake.source(source).callback);
}

#[test]
fn reset_retries_after_a_stale_failure_and_keeps_only_the_new_monitor() {
    let mut fake = Fake::new();
    fake.device_id = Some(b"speaker-id");
    let source = plain_source(&mut fake);
    let monitor = wasapi_monitor::create(&mut fake, source).expect("init succeeds");
    fake.clear_trace();
    fake.opened_ids.clear();
    fake.endpoint_results.push_back(E_FAIL);
    fake.change_device_at("get_device", Some(b"new-device"));

    wasapi_monitor::reset(&mut fake, monitor);

    // The stale failed candidate is freed after the retry and the unlock.
    let mut expected = vec!["create_enumerator", "get_device", "log", "finish_init"];
    expected.extend_from_slice(FULL_INIT);
    expected.extend_from_slice(FREE_UNOPENED);
    expected.extend_from_slice(FREE_OPENED);
    expected.push("add_callback");
    assert_eq!(fake.trace, expected);
    assert_eq!(fake.logs.len(), 1);
    assert_eq!(fake.logs[0].1, Log::GetDevice { hr: E_FAIL });
    assert_eq!(fake.opened_ids, vec![Some(b"new-device".to_vec())]);
    assert_eq!(fake.count("now_ns"), 0);
    assert_eq!(fake.registered, vec![monitor]);
    assert_eq!(fake.monitors.len(), 1);
    assert!(fake.monitor(monitor).client);
    assert!(fake.source(source).callback);
}

#[test]
fn reset_is_bounded_and_keeps_the_old_monitor_when_every_attempt_goes_stale() {
    const IDS: [&[u8]; 9] = [
        b"device-00",
        b"device-01",
        b"device-02",
        b"device-03",
        b"device-04",
        b"device-05",
        b"device-06",
        b"device-07",
        b"device-08",
    ];
    let mut fake = Fake::new();
    fake.device_id = Some(IDS[0]);
    let source = plain_source(&mut fake);
    let monitor = wasapi_monitor::create(&mut fake, source).expect("init succeeds");
    fake.clear_trace();
    fake.opened_ids.clear();
    for id in &IDS[1..] {
        fake.change_device_at("get_device", Some(id));
    }

    wasapi_monitor::reset(&mut fake, monitor);

    assert_eq!(fake.count("create_enumerator"), MAX_MONITOR_CREATE_ATTEMPTS);
    assert_eq!(fake.count("get_device"), MAX_MONITOR_CREATE_ATTEMPTS);
    assert_eq!(fake.count("remove_callback"), MAX_MONITOR_CREATE_ATTEMPTS);
    assert_eq!(fake.count("add_callback"), 0);
    assert_eq!(fake.count("now_ns"), 0);
    assert_eq!(fake.opened_ids.len(), MAX_MONITOR_CREATE_ATTEMPTS);
    assert_eq!(fake.registered, vec![monitor]);
    assert_eq!(fake.monitors.len(), 1);
    let m = fake.monitor(monitor);
    assert!(m.client);
    assert!(m.render);
    assert!(m.resampler);
    assert_eq!(m.device_id, Some(IDS[0].to_vec()));
    assert!(!m.stream_lost);
    assert_eq!(m.retry, Retry::NONE);
    assert!(fake.source(source).callback);
}
