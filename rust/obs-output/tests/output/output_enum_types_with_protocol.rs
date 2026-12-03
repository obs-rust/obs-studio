//! Tier 1: a 1:1 port of the enum cases of
//! `test/cmocka/test_output_protocols.c` and `test_output_protocol_null.c`
//! against the safe core
//! [`obs_output::protocols::enumerate_with_protocol`], plus the read order
//! the C body implies.
//!
//! The C calls `obs_enum_output_types_with_protocol(protocol, data, enum_cb)`
//! over the live `obs->output_types`; the core takes the protocol bytes and
//! closures for the live reads, so the outputs below stand in for the darray
//! and the callback captures its own `data`. The C's NULL protocol and NULL
//! callback are the core's `None`; the C crashes on the NULL callback, which
//! is the one intentional difference kept here.

use obs_output::protocols::enumerate_with_protocol;
use obs_output::video_checks::{
    OBS_OUTPUT_AUDIO, OBS_OUTPUT_ENCODED, OBS_OUTPUT_SERVICE, OBS_OUTPUT_VIDEO,
};
use std::cell::{Cell, RefCell};

const SERVICE: u32 = OBS_OUTPUT_VIDEO | OBS_OUTPUT_AUDIO | OBS_OUTPUT_ENCODED | OBS_OUTPUT_SERVICE;
const PLAIN: u32 = OBS_OUTPUT_VIDEO | OBS_OUTPUT_AUDIO | OBS_OUTPUT_ENCODED;

#[derive(Clone, Copy)]
struct Output {
    id: &'static str,
    protocols: Option<&'static [u8]>,
    flags: u32,
}

impl Output {
    const fn service(id: &'static str, protocols: Option<&'static [u8]>) -> Self {
        Self {
            id,
            protocols,
            flags: SERVICE,
        }
    }

    const fn plain(id: &'static str, protocols: Option<&'static [u8]>) -> Self {
        Self {
            id,
            protocols,
            flags: PLAIN,
        }
    }
}

/// The outputs `test_output_protocols.c` registers, in registration order.
fn cmocka_outputs() -> Vec<Output> {
    vec![
        Output::service("proto_dup", Some(b"RTMP;RTMP")),
        Output::service("proto_rtmp_rtmps", Some(b"RTMP;RTMPS")),
        Output::service("proto_srt", Some(b"SRT")),
        Output::service("proto_empty_segments", Some(b";RTMP;;")),
        Output::service("proto_prefix", Some(b"RTMPX")),
        Output::service("proto_lower", Some(b"rtmp")),
        Output::service("proto_trailing", Some(b"HLS;")),
        Output::service("proto_space", Some(b"WHIP; RIST")),
        Output::service("proto_empty", Some(b"")),
        // Not a service output: neither registered nor enumerated.
        Output::plain("proto_plain", Some(b"RTMP;PLAINONLY")),
    ]
}

/// The registered protocols `test_output_protocols.c` pins, in order.
const REGISTERED: [&[u8]; 8] = [
    b"RTMP", b"RTMPS", b"SRT", b"RTMPX", b"rtmp", b"HLS", b"WHIP", b" RIST",
];

fn registered(protocol: &[u8]) -> bool {
    REGISTERED.iter().any(|known| *known == protocol)
}

#[derive(Default)]
struct Reads {
    registered: Cell<usize>,
    count: Cell<usize>,
    flags: RefCell<Vec<usize>>,
    protocols: RefCell<Vec<usize>>,
    ids: RefCell<Vec<usize>>,
    calls: RefCell<Vec<&'static str>>,
    data: Cell<u64>,
}

/// Runs the walk over `outputs`, recording every live read the core makes.
///
/// `reenter` is registered by the first callback, as an output plugin may do
/// from its enumeration callback. `stop_after` is the C helper's stop
/// position: 0 never stops, n stops after the n-th callback returned false.
fn run<F>(
    protocol: Option<&[u8]>,
    outputs: &RefCell<Vec<Output>>,
    is_registered: F,
    stop_after: usize,
    reenter: Option<Output>,
) -> Reads
where
    F: Fn(&[u8]) -> bool,
{
    let reads = Reads::default();
    let data = 0x5eed_u64;
    reads.data.set(data);
    enumerate_with_protocol(
        protocol,
        |value| {
            reads.registered.set(reads.registered.get().wrapping_add(1));
            is_registered(value)
        },
        || {
            reads.count.set(reads.count.get().wrapping_add(1));
            outputs.borrow().len()
        },
        |index| {
            reads.flags.borrow_mut().push(index);
            outputs.borrow()[index].flags
        },
        |index| {
            reads.protocols.borrow_mut().push(index);
            outputs.borrow()[index].protocols
        },
        |index| {
            reads.ids.borrow_mut().push(index);
            outputs.borrow()[index].id
        },
        Some(|id: &'static str| {
            assert_eq!(reads.data.get(), data, "data is unchanged per callback");
            let first = reads.calls.borrow().is_empty();
            reads.calls.borrow_mut().push(id);
            if first {
                if let Some(output) = reenter {
                    outputs.borrow_mut().push(output);
                }
            }
            stop_after == 0 || reads.calls.borrow().len() < stop_after
        }),
    );
    reads
}

fn expected_calls(reads: &Reads) -> Vec<&'static str> {
    reads.calls.borrow().clone()
}

#[test]
fn mirrors_cmocka_order_and_duplicates() {
    let outputs = RefCell::new(cmocka_outputs());
    let cases: &[(&[u8], &[&str])] = &[
        // Characterized, not endorsed: "RTMP;RTMP" lists one output twice.
        (
            b"RTMP",
            &[
                "proto_dup",
                "proto_dup",
                "proto_rtmp_rtmps",
                "proto_empty_segments",
            ],
        ),
        (b"RTMPS", &["proto_rtmp_rtmps"]),
        (b"SRT", &["proto_srt"]),
        (b"HLS", &["proto_trailing"]),
        (b"WHIP", &["proto_space"]),
        (b" RIST", &["proto_space"]),
    ];
    for (protocol, expected) in cases {
        let reads = run(Some(*protocol), &outputs, registered, 0, None);
        assert_eq!(
            expected_calls(&reads).as_slice(),
            *expected,
            "protocol {}",
            String::from_utf8_lossy(protocol)
        );
        assert_eq!(reads.registered.get(), 1);
    }
}

#[test]
fn mirrors_cmocka_whole_names() {
    let outputs = RefCell::new(cmocka_outputs());
    for (protocol, expected) in [
        (b"RTMPX".as_slice(), vec!["proto_prefix"]),
        (b"rtmp", vec!["proto_lower"]),
    ] {
        let reads = run(Some(protocol), &outputs, registered, 0, None);
        assert_eq!(expected_calls(&reads), expected);
    }
}

#[test]
fn mirrors_cmocka_unregistered() {
    let outputs = RefCell::new(cmocka_outputs());
    for protocol in [
        b"FOO".as_slice(),
        b"",
        b"Rtmp",
        b"RIST",
        b"PLAINONLY",
        b"RTMP;RTMPS",
        b";",
    ] {
        let reads = run(Some(protocol), &outputs, registered, 0, None);
        assert!(
            expected_calls(&reads).is_empty(),
            "protocol {:?} enumerated",
            String::from_utf8_lossy(protocol)
        );
        // The gate ran once; nothing else was read.
        assert_eq!(reads.registered.get(), 1);
        assert_eq!(reads.count.get(), 0);
        assert!(reads.flags.borrow().is_empty());
        assert!(reads.protocols.borrow().is_empty());
        assert!(reads.ids.borrow().is_empty());
    }
}

#[test]
fn mirrors_cmocka_early_stop() {
    let outputs = RefCell::new(cmocka_outputs());
    let all = [
        "proto_dup",
        "proto_dup",
        "proto_rtmp_rtmps",
        "proto_empty_segments",
    ];
    for stop_after in 1..=all.len() {
        let reads = run(Some(b"RTMP"), &outputs, registered, stop_after, None);
        assert_eq!(
            expected_calls(&reads).as_slice(),
            &all[..stop_after],
            "stop after {stop_after}"
        );
    }
    // Past the last match the walk is over: no difference.
    let reads = run(Some(b"RTMP"), &outputs, registered, all.len() + 1, None);
    assert_eq!(expected_calls(&reads).as_slice(), &all);

    let reads = run(Some(b"RTMPS"), &outputs, registered, 1, None);
    assert_eq!(expected_calls(&reads), ["proto_rtmp_rtmps"]);
}

#[test]
fn gate_false_reads_nothing() {
    let outputs = RefCell::new(cmocka_outputs());
    let reads = run(Some(b"RTMP"), &outputs, |_| false, 0, None);
    assert_eq!(reads.registered.get(), 1);
    assert!(expected_calls(&reads).is_empty());
    assert_eq!(reads.count.get(), 0);
    assert!(reads.flags.borrow().is_empty());
    assert!(reads.protocols.borrow().is_empty());
    assert!(reads.ids.borrow().is_empty());
}

#[test]
fn null_protocol_reads_nothing() {
    let outputs = RefCell::new(cmocka_outputs());
    let reads = run(None, &outputs, registered, 0, None);
    // A NULL protocol is not a registered protocol: the gate has nothing to
    // ask and no output is read.
    assert_eq!(reads.registered.get(), 0);
    assert_eq!(reads.count.get(), 0);
    assert!(expected_calls(&reads).is_empty());
    assert!(reads.flags.borrow().is_empty());
    assert!(reads.protocols.borrow().is_empty());
    assert!(reads.ids.borrow().is_empty());
}

#[test]
fn null_callback_reads_nothing() {
    let outputs = RefCell::new(cmocka_outputs());
    let reads = Reads::default();
    enumerate_with_protocol(
        Some(b"RTMP"),
        |value| {
            reads.registered.set(reads.registered.get().wrapping_add(1));
            registered(value)
        },
        || {
            reads.count.set(reads.count.get().wrapping_add(1));
            outputs.borrow().len()
        },
        |index| {
            reads.flags.borrow_mut().push(index);
            outputs.borrow()[index].flags
        },
        |index| {
            reads.protocols.borrow_mut().push(index);
            outputs.borrow()[index].protocols
        },
        |index| {
            reads.ids.borrow_mut().push(index);
            outputs.borrow()[index].id
        },
        None::<fn(&'static str) -> bool>,
    );
    // Intentional difference: the C dereferences the NULL callback.
    assert_eq!(reads.registered.get(), 0);
    assert_eq!(reads.count.get(), 0);
    assert!(reads.flags.borrow().is_empty());
    assert!(reads.protocols.borrow().is_empty());
    assert!(reads.ids.borrow().is_empty());
}

#[test]
fn null_and_empty_protocol_lists_match_nothing() {
    let outputs = RefCell::new(vec![
        Output::service("proto_null", None),
        Output::service("proto_empty", Some(b"")),
    ]);
    for protocol in [b"RTMP".as_slice(), b""] {
        let reads = run(Some(protocol), &outputs, |_| true, 0, None);
        assert!(
            expected_calls(&reads).is_empty(),
            "protocol {:?}",
            String::from_utf8_lossy(protocol)
        );
        // Both entries are service outputs, so their lists were read and
        // counted as no match.
        assert_eq!(reads.protocols.borrow().as_slice(), &[0, 1]);
    }
}

#[test]
fn non_service_protocols_are_never_read() {
    let outputs = RefCell::new(vec![
        Output::plain("proto_plain", Some(b"RTMP")),
        Output::service("proto_service", Some(b"SRT")),
    ]);
    let reads = run(Some(b"RTMP"), &outputs, registered, 0, None);
    // Only the service entry was examined; the plain one's matching list was
    // not even read.
    assert_eq!(reads.protocols.borrow().as_slice(), &[1]);
    assert_eq!(reads.flags.borrow().as_slice(), &[0, 1]);
    assert!(expected_calls(&reads).is_empty());

    let outputs = RefCell::new(vec![
        Output::plain("proto_plain", Some(b"RTMP")),
        Output::service("proto_service", Some(b"RTMP")),
    ]);
    let reads = run(Some(b"RTMP"), &outputs, registered, 0, None);
    assert_eq!(reads.protocols.borrow().as_slice(), &[1]);
    assert_eq!(expected_calls(&reads), ["proto_service"]);
}

#[test]
fn callback_can_register_an_output_during_the_walk() {
    let outputs = RefCell::new(vec![Output::service("proto_first", Some(b"RTMP"))]);
    let reads = run(
        Some(b"RTMP"),
        &outputs,
        registered,
        0,
        Some(Output::service("proto_late", Some(b"RTMP"))),
    );
    // The C re-reads `.num` on every iteration, so the late output is visited.
    assert_eq!(expected_calls(&reads), ["proto_first", "proto_late"]);
    assert!(reads.count.get() >= 2);
    assert_eq!(reads.protocols.borrow().as_slice(), &[0, 1]);
    assert_eq!(reads.ids.borrow().as_slice(), &[0, 1]);

    // A late plain output is not a service output: never read.
    let outputs = RefCell::new(vec![Output::service("proto_first", Some(b"RTMP"))]);
    let reads = run(
        Some(b"RTMP"),
        &outputs,
        registered,
        0,
        Some(Output::plain("proto_plain_late", Some(b"RTMP"))),
    );
    assert_eq!(expected_calls(&reads), ["proto_first"]);
    assert_eq!(reads.protocols.borrow().as_slice(), &[0]);

    // Stopping on the first match also stops before the late output.
    let outputs = RefCell::new(vec![Output::service("proto_first", Some(b"RTMP"))]);
    let reads = run(
        Some(b"RTMP"),
        &outputs,
        registered,
        1,
        Some(Output::service("proto_late", Some(b"RTMP"))),
    );
    assert_eq!(expected_calls(&reads), ["proto_first"]);
}
