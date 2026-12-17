//! Tier 1 tests for `obs_audio_monitoring::pulse_enum_devices`: the
//! PulseAudio monitor's device enumeration,
//! `libobs/audio-monitoring/pulse/pulseaudio-enum-devices.c.h`, and its
//! availability answer, `pulseaudio-monitoring-available.c.h` (#7058).
//!
//! Each test drives the fake host (`pulse_enum_fake.rs`) and asserts the C's
//! branch order, the strings the callback was given and what it answered. The
//! Tier 3 parity test compares the same scenarios against the unchanged C
//! original.

use obs_audio_monitoring::pulse_enum_devices;

use super::pulse_enum_fake::Fake;

#[test]
fn two_sinks_are_reported_in_order_then_the_end_of_the_list() {
    let mut fake = Fake::new();

    pulse_enum_devices::enumerate_devices(&mut fake);

    assert_eq!(
        fake.trace,
        vec![
            "init",
            "get_sink_info_list",
            "callback:Speakers:alsa_output.speakers",
            "signal",
            "callback:Headphones:alsa_output.headphones",
            "signal",
            "signal",
            "unref",
        ]
    );
    assert_eq!(
        fake.callbacks,
        vec![
            (
                Some("Speakers".to_owned()),
                Some("alsa_output.speakers".to_owned()),
            ),
            (
                Some("Headphones".to_owned()),
                Some("alsa_output.headphones".to_owned()),
            ),
        ]
    );
    assert!(fake.cont);
}

#[test]
fn a_false_callback_answer_stops_the_callbacks_but_every_event_signals() {
    let mut fake = Fake::new();
    fake.callback_continue = false;

    pulse_enum_devices::enumerate_devices(&mut fake);

    assert_eq!(
        fake.trace,
        vec![
            "init",
            "get_sink_info_list",
            "callback:Speakers:alsa_output.speakers",
            "signal",
            "signal",
            "signal",
            "unref",
        ]
    );
    assert_eq!(fake.callbacks.len(), 1);
    assert!(!fake.cont);
}

#[test]
fn no_sinks_reports_only_the_end_of_the_list() {
    let mut fake = Fake::new();
    fake.sinks.clear();

    pulse_enum_devices::enumerate_devices(&mut fake);

    assert_eq!(
        fake.trace,
        vec!["init", "get_sink_info_list", "signal", "unref"]
    );
    assert!(fake.callbacks.is_empty());
}

#[test]
fn a_request_that_delivers_no_events_just_initializes_and_unrefs() {
    let mut fake = Fake::new();
    fake.delivers_events = false;

    pulse_enum_devices::enumerate_devices(&mut fake);

    assert_eq!(fake.trace, vec!["init", "get_sink_info_list", "unref"]);
    assert!(fake.callbacks.is_empty());
}

#[test]
fn the_end_of_the_list_only_signals() {
    let mut fake = Fake::new();

    pulse_enum_devices::output_info(&mut fake, true, None, None);

    assert_eq!(fake.trace, vec!["signal"]);
    assert!(fake.callbacks.is_empty());
    assert!(fake.cont);
}

#[test]
fn the_end_of_the_list_ignores_any_strings() {
    let mut fake = Fake::new();

    pulse_enum_devices::output_info(&mut fake, true, Some(c"Old"), Some(c"ignored"));

    assert_eq!(fake.trace, vec!["signal"]);
    assert!(fake.callbacks.is_empty());
}

#[test]
fn a_false_answer_on_a_sink_event_skips_the_next_callback_but_not_its_signal() {
    let mut fake = Fake::new();
    fake.callback_continue = false;

    pulse_enum_devices::output_info(&mut fake, false, Some(c"First"), Some(c"one"));
    assert!(!fake.cont);

    pulse_enum_devices::output_info(&mut fake, false, Some(c"Second"), Some(c"two"));

    assert_eq!(fake.trace, vec!["callback:First:one", "signal", "signal"]);
    assert_eq!(
        fake.callbacks,
        vec![(Some("First".to_owned()), Some("one".to_owned()))]
    );
}

#[test]
fn a_sink_event_with_null_strings_hands_both_nulls_to_the_callback() {
    let mut fake = Fake::new();

    pulse_enum_devices::output_info(&mut fake, false, None, None);

    assert_eq!(fake.trace, vec!["callback:(null):(null)", "signal"]);
    assert_eq!(fake.callbacks, vec![(None, None)]);
}

#[test]
fn the_backend_is_always_available() {
    assert!(pulse_enum_devices::available());
}
