//! Tier 1: `obs_output::output_stop::plan`, the `StopPlan` of
//! `obs_output_actual_stop()`.
//!
//! The plan is one pure decision over the ten flags the C reads where it
//! makes each decision. These tests pin every branch explicitly, then the
//! full 2^10 input matrix against the specification, including #3739 (an
//! encoded output that never got a packet ends its capture) and #3799 (a
//! second stop while the end thread runs must not signal stop again: the
//! captured `data_active` is false, so there is no second end).

use obs_output::output_stop::{StopPlan, plan};

/// The plan flattened to the hidden C struct's fields: `(refuse,
/// end_delay, call_stop, end_capture, reconnect_finish)`.
fn flat(plan: StopPlan) -> (bool, bool, bool, bool, bool) {
    match plan {
        StopPlan::Refuse => (true, false, false, false, false),
        StopPlan::Stop {
            end_delay,
            call_stop,
            end_capture,
            reconnect_finish,
        } => (false, end_delay, call_stop, end_capture, reconnect_finish),
    }
}

/// The behavior the C's branches encode, written independently.
#[allow(clippy::too_many_arguments)]
fn expected(
    stopping: bool,
    force: bool,
    active: bool,
    data_active: bool,
    delay_active: bool,
    delay_capturing: bool,
    delivered_packet: bool,
    was_reconnecting: bool,
    stop_encoded: bool,
    has_context_data: bool,
) -> (bool, bool, bool, bool, bool) {
    if stopping && !force {
        return (true, false, false, false, false);
    }
    let end_delay = force && delay_active;
    let call_stop = if end_delay { delay_capturing } else { true };
    let plugin_stop = has_context_data && call_stop;
    let end_capture =
        plugin_stop && stop_encoded && !delay_active && !delivered_packet && data_active;
    let reconnect_finish = if plugin_stop {
        was_reconnecting && stopping && !active
    } else {
        was_reconnecting
    };
    (false, end_delay, call_stop, end_capture, reconnect_finish)
}

#[allow(clippy::too_many_arguments)]
fn check(
    stopping: bool,
    force: bool,
    active: bool,
    data_active: bool,
    delay_active: bool,
    delay_capturing: bool,
    delivered_packet: bool,
    was_reconnecting: bool,
    stop_encoded: bool,
    has_context_data: bool,
) {
    let got = flat(plan(
        stopping,
        force,
        active,
        data_active,
        delay_active,
        delay_capturing,
        delivered_packet,
        was_reconnecting,
        stop_encoded,
        has_context_data,
    ));
    let want = expected(
        stopping,
        force,
        active,
        data_active,
        delay_active,
        delay_capturing,
        delivered_packet,
        was_reconnecting,
        stop_encoded,
        has_context_data,
    );
    assert_eq!(
        got, want,
        "stopping={stopping} force={force} active={active} data_active={data_active} \
         delay_active={delay_active} delay_capturing={delay_capturing} \
         delivered_packet={delivered_packet} was_reconnecting={was_reconnecting} \
         stop_encoded={stop_encoded} has_context_data={has_context_data}"
    );
}

#[test]
fn plan_refuses_a_stop_already_stopping() {
    // stopping && !force: nothing, whatever the rest says
    for active in [false, true] {
        for data_active in [false, true] {
            for delay_active in [false, true] {
                for delay_capturing in [false, true] {
                    for delivered_packet in [false, true] {
                        for was_reconnecting in [false, true] {
                            for stop_encoded in [false, true] {
                                for has_context_data in [false, true] {
                                    assert_eq!(
                                        plan(
                                            true,
                                            false,
                                            active,
                                            data_active,
                                            delay_active,
                                            delay_capturing,
                                            delivered_packet,
                                            was_reconnecting,
                                            stop_encoded,
                                            has_context_data,
                                        ),
                                        StopPlan::Refuse
                                    );
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    // a forced stop of a stopping output goes on
    assert_ne!(
        plan(
            true, true, true, true, false, false, false, false, true, true
        ),
        StopPlan::Refuse
    );
}

#[test]
fn plan_forced_delay_ends_the_delayed_capture() {
    for delay_capturing in [false, true] {
        let got = flat(plan(
            false,
            true,
            true,
            true,
            true,
            delay_capturing,
            false,
            false,
            true,
            true,
        ));
        // forced and delayed: end the delay, and the plugin's stop only if
        // the delay was capturing
        assert_eq!(got.0, false);
        assert_eq!(got.1, true);
        assert_eq!(got.2, delay_capturing);
        // delay_active is still the captured value: #3739 needs it cleared,
        // which the caller does before it asks again after the plugin stop
        assert_eq!(got.3, false);
        assert_eq!(got.4, false);
    }

    // not forced: the delay is left alone and the plugin stop runs
    let got = flat(plan(
        false, false, true, true, true, true, false, false, true, true,
    ));
    assert_eq!(got, (false, false, true, false, false));

    // forced without a delay: the plugin stop runs
    let got = flat(plan(
        false, true, true, true, false, true, false, false, true, true,
    ));
    assert_eq!(got, (false, false, true, false, false));
}

#[test]
fn plan_without_context_data_finishes_a_reconnect() {
    // context.data == false && was_reconnecting: finish, with no `stopping`
    // or `active` test (the C's `else if`)
    for stopping in [false, true] {
        for force in [false, true] {
            for active in [false, true] {
                for delay_active in [false, true] {
                    let got = flat(plan(
                        stopping,
                        force,
                        active,
                        true,
                        delay_active,
                        true,
                        false,
                        true,
                        true,
                        false,
                    ));
                    if stopping && !force {
                        assert_eq!(got.0, true);
                    } else {
                        let want = !(force && delay_active);
                        // without a context, the else-if only tests
                        // was_reconnecting; a forced delay clears it
                        assert_eq!(got.4, want);
                    }
                }
            }
        }
    }

    // with context data but no plugin stop (forced, not capturing), the
    // else-if runs too; was_reconnecting is false with a delay active
    let got = flat(plan(
        false, true, true, true, true, false, false, false, true, true,
    ));
    assert_eq!(got.4, false);
}

#[test]
fn plan_with_context_data_finishes_a_reconnect_only_when_stopped_and_inactive() {
    // #3739's sibling: after info.stop, was_reconnecting && stopping && !active
    for stopping in [false, true] {
        for active in [false, true] {
            for was_reconnecting in [false, true] {
                let got = flat(plan(
                    stopping,
                    false,
                    active,
                    true,
                    false,
                    false,
                    true,
                    was_reconnecting,
                    true,
                    true,
                ));
                assert_eq!(got.4, was_reconnecting && stopping && !active);
            }
        }
    }
}

#[test]
fn plan_ends_the_capture_of_a_packetless_encoded_output() {
    // #3739: encoded, no delay, no delivered packet, data still active
    let got = flat(plan(
        false, false, true, true, false, false, false, false, true, true,
    ));
    assert_eq!(got.3, true);

    // each guard alone disables it
    for (data_active, stop_encoded, delivered_packet, delay_active) in [
        (false, true, false, false),
        (true, false, false, false),
        (true, true, true, false),
        (true, true, false, true),
    ] {
        let got = flat(plan(
            false,
            false,
            true,
            data_active,
            delay_active,
            false,
            delivered_packet,
            false,
            stop_encoded,
            true,
        ));
        assert_eq!(got.3, false);
    }

    // no context data, no plugin stop: no end capture
    let got = flat(plan(
        false, false, true, true, false, false, false, false, true, false,
    ));
    assert_eq!(got.3, false);
}

#[test]
fn plan_does_not_signal_stop_twice() {
    // #3799: the second stop runs while the end thread has already cleared
    // data_active; the #3739 guard (data_active) keeps the plan from ending
    // the capture, so no second signal. The reconnect finish is also off:
    // the first stop was not a reconnect.
    let got = flat(plan(
        true, true, true, false, false, false, false, false, true, true,
    ));
    assert_eq!(got.3, false);
    assert_eq!(got.4, false);

    // a second stop of a reconnecting output that its plugin already
    // stopped (stopping set by info.stop, output inactive) does not signal
    // again: `stopping` is false in the C's event sense
    let got = flat(plan(
        false, true, false, false, false, false, true, true, true, true,
    ));
    assert_eq!(got.4, false);
}

#[test]
fn plan_full_matrix() {
    // all 2^10 inputs, in the C's argument order
    for bits in 0..1024u32 {
        let bit = |n: u32| bits & (1 << n) != 0;
        check(
            bit(0), // stopping
            bit(1), // force
            bit(2), // active
            bit(3), // data_active
            bit(4), // delay_active
            bit(5), // delay_capturing
            bit(6), // delivered_packet
            bit(7), // was_reconnecting
            bit(8), // stop_encoded
            bit(9), // has_context_data
        );
    }
}
