//! Tier 3: the untouched
//! `libobs/obs-output-enum-types-with-protocol.c.h` against the Rust shim on
//! one fixture real core, through the production field adapters.
//!
//! The probe runs the original and a candidate over the same outputs, the
//! same registered protocol list and the same stopping callback. It compares
//! the borrowed id pointers (identity and bytes), the callback's data
//! pointer, the stop position and the fixture byte for byte after the call,
//! including an output the callback registers during the walk. Mutants of
//! the walk run through the same probe and must be caught. The one
//! intentional difference (a NULL callback returns before any read, where
//! the C dereferences it) is checked on the shim only.
#![allow(unsafe_code)]

use core::ffi::{CStr, c_char, c_void};
use obs_c_oracle::output_enum_types_with_protocol::{
    Callback, Enumerate, Output, oracle_output_enum_types_with_protocol_check,
};
use obs_output::ffi::output_enum_types_with_protocol::obs_enum_output_types_with_protocol;
use obs_output::protocols::count_matches;
use obs_output::video_checks::{
    OBS_OUTPUT_AUDIO, OBS_OUTPUT_ENCODED, OBS_OUTPUT_SERVICE, OBS_OUTPUT_VIDEO,
};
use proptest::prelude::*;
use std::ffi::CString;

const SERVICE: u32 = OBS_OUTPUT_VIDEO | OBS_OUTPUT_AUDIO | OBS_OUTPUT_ENCODED | OBS_OUTPUT_SERVICE;
const PLAIN: u32 = OBS_OUTPUT_VIDEO | OBS_OUTPUT_AUDIO | OBS_OUTPUT_ENCODED;

/// One fixture output: id bytes, optional protocols bytes, flags.
type Spec = (Vec<u8>, Option<Vec<u8>>, u32);

struct Fixture {
    outputs: Vec<Output>,
    registered: Vec<*mut c_char>,
    reentry: Option<Output>,
    // The C strings all pointers above borrow. Moving the vector does not
    // move their heap buffers.
    _strings: Vec<CString>,
}

fn intern(strings: &mut Vec<CString>, bytes: &[u8]) -> *const c_char {
    strings.push(CString::new(bytes).expect("fixture text has no NUL"));
    strings.last().expect("just pushed").as_ptr()
}

fn make_output(strings: &mut Vec<CString>, spec: &Spec) -> Output {
    let id = intern(strings, &spec.0);
    let protocols = match &spec.1 {
        Some(protocols) => intern(strings, protocols),
        None => core::ptr::null(),
    };
    Output {
        id,
        protocols,
        flags: spec.2,
    }
}

impl Fixture {
    fn new(specs: &[Spec], registered: &[Vec<u8>], reentry: Option<&Spec>) -> Self {
        let mut strings = Vec::new();
        let outputs: Vec<_> = specs
            .iter()
            .map(|spec| make_output(&mut strings, spec))
            .collect();
        let registered: Vec<_> = registered
            .iter()
            .map(|name| intern(&mut strings, name).cast_mut())
            .collect();
        let reentry = reentry.map(|spec| make_output(&mut strings, spec));
        Self {
            outputs,
            registered,
            reentry,
            _strings: strings,
        }
    }
}

/// Runs the probe with `candidate` and, when given, checks the original's
/// observed ids against `expected`.
fn probe_with(
    candidate: Enumerate,
    fixture: &Fixture,
    protocol: &[u8],
    stop_after: usize,
    expected: Option<&[&str]>,
) -> bool {
    let protocol = CString::new(protocol).expect("protocol has no NUL");
    let mut observed: [*const c_char; 256] = [core::ptr::null(); 256];
    let mut observed_num = 0usize;
    // SAFETY: the fixture and its strings stay alive for the whole call; the
    // probe binds its thread-local real core to them and restores it.
    let equal = unsafe {
        oracle_output_enum_types_with_protocol_check(
            candidate,
            protocol.as_ptr(),
            fixture.outputs.as_ptr(),
            fixture.outputs.len(),
            fixture
                .reentry
                .as_ref()
                .map_or(core::ptr::null(), |output| output as *const Output),
            fixture.registered.as_ptr().cast_mut(),
            fixture.registered.len(),
            stop_after,
            observed.as_mut_ptr(),
            observed.len(),
            &mut observed_num,
        )
    };
    if !equal {
        return false;
    }
    let Some(expected) = expected else {
        return true;
    };
    if observed_num != expected.len() {
        return false;
    }
    expected.iter().enumerate().all(|(index, id)| {
        // SAFETY: the original recorded ids borrowed from the live fixture.
        let bytes = unsafe { CStr::from_ptr(observed[index]) };
        bytes.to_bytes() == id.as_bytes()
    })
}

fn probe(fixture: &Fixture, protocol: &[u8], stop_after: usize, expected: &[&str]) -> bool {
    probe_with(
        obs_enum_output_types_with_protocol,
        fixture,
        protocol,
        stop_after,
        Some(expected),
    )
}

fn specs(list: &[(&str, Option<&str>, u32)]) -> Vec<Spec> {
    list.iter()
        .map(|(id, protocols, flags)| {
            (
                id.as_bytes().to_vec(),
                protocols.map(|protocols| protocols.as_bytes().to_vec()),
                *flags,
            )
        })
        .collect()
}

fn cmocka_specs() -> Vec<Spec> {
    specs(&[
        ("proto_dup", Some("RTMP;RTMP"), SERVICE),
        ("proto_rtmp_rtmps", Some("RTMP;RTMPS"), SERVICE),
        ("proto_srt", Some("SRT"), SERVICE),
        ("proto_empty_segments", Some(";RTMP;;"), SERVICE),
        ("proto_prefix", Some("RTMPX"), SERVICE),
        ("proto_lower", Some("rtmp"), SERVICE),
        ("proto_trailing", Some("HLS;"), SERVICE),
        ("proto_space", Some("WHIP; RIST"), SERVICE),
        ("proto_empty", Some(""), SERVICE),
        ("proto_plain", Some("RTMP;PLAINONLY"), PLAIN),
    ])
}

fn cmocka_registered() -> Vec<Vec<u8>> {
    [
        "RTMP", "RTMPS", "SRT", "RTMPX", "rtmp", "HLS", "WHIP", " RIST",
    ]
    .iter()
    .map(|name| name.as_bytes().to_vec())
    .collect()
}

fn characterized() -> Vec<(&'static [u8], usize, Vec<&'static str>)> {
    vec![
        (
            b"RTMP",
            0,
            vec![
                "proto_dup",
                "proto_dup",
                "proto_rtmp_rtmps",
                "proto_empty_segments",
            ],
        ),
        (b"RTMPS", 0, vec!["proto_rtmp_rtmps"]),
        (b"SRT", 0, vec!["proto_srt"]),
        (b"HLS", 0, vec!["proto_trailing"]),
        (b"WHIP", 0, vec!["proto_space"]),
        (b" RIST", 0, vec!["proto_space"]),
        (b"RTMPX", 0, vec!["proto_prefix"]),
        (b"rtmp", 0, vec!["proto_lower"]),
        // Unregistered protocols, an unregistered whole list and the
        // separator itself: the gate returns before any output is read.
        (b"FOO", 0, vec![]),
        (b"", 0, vec![]),
        (b"Rtmp", 0, vec![]),
        (b"RIST", 0, vec![]),
        (b"PLAINONLY", 0, vec![]),
        (b"RTMP;RTMPS", 0, vec![]),
        (b";", 0, vec![]),
        // Early stops, including between the two matches of one entry.
        (b"RTMP", 1, vec!["proto_dup"]),
        (b"RTMP", 2, vec!["proto_dup", "proto_dup"]),
        (
            b"RTMP",
            3,
            vec!["proto_dup", "proto_dup", "proto_rtmp_rtmps"],
        ),
        (b"RTMPS", 1, vec!["proto_rtmp_rtmps"]),
    ]
}

#[test]
fn characterized_matrix_matches_c() {
    let fixture = Fixture::new(&cmocka_specs(), &cmocka_registered(), None);
    for (protocol, stop_after, expected) in characterized() {
        assert!(
            probe(&fixture, protocol, stop_after, &expected),
            "protocol {:?} stop {stop_after}",
            String::from_utf8_lossy(protocol)
        );
    }
}

#[test]
fn empty_protocol_matches_the_segments_a_separator_ends() {
    let fixture = Fixture::new(
        &specs(&[
            ("proto_dup", Some(";;"), SERVICE),
            ("proto_mid", Some(";RTMP;;"), SERVICE),
            ("proto_trailing", Some("HLS;"), SERVICE),
            ("proto_empty", Some(""), SERVICE),
            ("proto_null", None, SERVICE),
        ]),
        &[Vec::new()],
        None,
    );
    assert!(probe(
        &fixture,
        b"",
        0,
        &["proto_dup", "proto_dup", "proto_mid", "proto_mid"]
    ));
}

#[test]
fn null_and_empty_lists_match_nothing() {
    let fixture = Fixture::new(
        &specs(&[
            ("proto_null", None, SERVICE),
            ("proto_empty", Some(""), SERVICE),
        ]),
        &[b"RTMP".to_vec(), Vec::new()],
        None,
    );
    assert!(probe(&fixture, b"RTMP", 0, &[]));
    assert!(probe(&fixture, b"", 0, &[]));
}

#[test]
fn unregistered_match_is_not_delivered() {
    // A fixture may list a protocol the registry does not know (libobs never
    // does); the gate must return before the list is read.
    let fixture = Fixture::new(
        &specs(&[("proto_unregistered", Some("FOO"), SERVICE)]),
        &[b"RTMP".to_vec()],
        None,
    );
    assert!(probe(&fixture, b"FOO", 0, &[]));
}

#[test]
fn callback_can_register_an_output() {
    let first = specs(&[("proto_first", Some("RTMP"), SERVICE)]);
    let late = (b"proto_late".to_vec(), Some(b"RTMP".to_vec()), SERVICE);
    let fixture = Fixture::new(&first, &cmocka_registered(), Some(&late));
    assert!(probe(&fixture, b"RTMP", 0, &["proto_first", "proto_late"]));

    let late_plain = (b"proto_plain".to_vec(), Some(b"RTMP".to_vec()), PLAIN);
    let fixture = Fixture::new(&first, &cmocka_registered(), Some(&late_plain));
    assert!(probe(&fixture, b"RTMP", 0, &["proto_first"]));

    let late = (b"proto_late".to_vec(), Some(b"RTMP".to_vec()), SERVICE);
    let fixture = Fixture::new(&first, &cmocka_registered(), Some(&late));
    assert!(probe(&fixture, b"RTMP", 1, &["proto_first"]));
}

#[test]
fn null_callback_and_null_protocol_return_without_reads() {
    // SAFETY: both calls pass arguments the shim documents as safe: a NULL
    // callback returns before any read, and a NULL protocol is not
    // registered, so no output type is read. The C dereferences the NULL
    // callback, the one intentional difference.
    unsafe {
        obs_enum_output_types_with_protocol(core::ptr::null(), core::ptr::null_mut(), None);
    }
    let protocol = CString::new("RTMP").unwrap();
    let mut calls = 0usize;
    // SAFETY: a NULL protocol returns before the gate or any output read.
    unsafe {
        obs_enum_output_types_with_protocol(
            core::ptr::null(),
            (&mut calls as *mut usize).cast(),
            Some(count_calls),
        );
    }
    assert_eq!(calls, 0);
    // SAFETY: a non-NULL protocol with a NULL callback still returns first.
    unsafe {
        obs_enum_output_types_with_protocol(
            protocol.as_ptr(),
            (&mut calls as *mut usize).cast(),
            None,
        );
    }
    assert_eq!(calls, 0);
}

unsafe extern "C" fn count_calls(data: *mut c_void, _id: *const c_char) -> bool {
    // SAFETY: the shim passes the pointer given above.
    unsafe { *data.cast::<usize>() = data.cast::<usize>().read().wrapping_add(1) };
    true
}

#[derive(Clone, Copy)]
enum Fault {
    IgnoreGate,
    IgnoreService,
    IgnoreReentry,
    Dedupe,
    IgnoreStop,
}

unsafe extern "C" {
    fn obs_output_enum_types_with_protocol_count() -> usize;
    fn obs_output_enum_types_with_protocol_flags(index: usize) -> u32;
    fn obs_output_enum_types_with_protocol_protocols(index: usize) -> *const c_char;
    fn obs_output_enum_types_with_protocol_id(index: usize) -> *const c_char;
    fn obs_is_output_protocol_registered(protocol: *const c_char) -> bool;
}

/// A wrong walk over the same production adapters.
unsafe fn walk(
    fault: Fault,
    protocol: *const c_char,
    data: *mut c_void,
    callback: Option<Callback>,
) {
    let Some(callback) = callback else {
        return;
    };
    if protocol.is_null() {
        return;
    }
    if !matches!(fault, Fault::IgnoreGate)
        // SAFETY: the probe binds a live fixture core.
        && !unsafe { obs_is_output_protocol_registered(protocol) }
    {
        return;
    }
    // SAFETY: the probe binds a live fixture core.
    let protocol = unsafe { CStr::from_ptr(protocol) }.to_bytes();
    let snapshot = unsafe { obs_output_enum_types_with_protocol_count() };
    let mut index = 0usize;
    loop {
        let count = if matches!(fault, Fault::IgnoreReentry) {
            snapshot
        } else {
            // SAFETY: as above; re-read, as the C does.
            unsafe { obs_output_enum_types_with_protocol_count() }
        };
        if index >= count {
            break;
        }
        // SAFETY: the probe's fixture; the index is below the count.
        let flags = unsafe { obs_output_enum_types_with_protocol_flags(index) };
        if matches!(fault, Fault::IgnoreService) || flags & OBS_OUTPUT_SERVICE != 0 {
            // SAFETY: as above.
            let list = unsafe { obs_output_enum_types_with_protocol_protocols(index) };
            let list = if list.is_null() {
                None
            } else {
                // SAFETY: a non-NULL list is a live NUL-terminated string.
                Some(unsafe { CStr::from_ptr(list) }.to_bytes())
            };
            let mut matches = list.map_or(0, |list| count_matches(list, protocol));
            if matches!(fault, Fault::Dedupe) {
                matches = matches.min(1);
            }
            // SAFETY: as above.
            let id = unsafe { obs_output_enum_types_with_protocol_id(index) };
            for _ in 0..matches {
                // SAFETY: forwarded from the probe's callback contract.
                let keep = unsafe { callback(data, id) };
                if !keep && !matches!(fault, Fault::IgnoreStop) {
                    return;
                }
            }
        }
        index = index.wrapping_add(1);
    }
}

macro_rules! mutant {
    ($name:ident, $fault:expr) => {
        unsafe extern "C" fn $name(
            protocol: *const c_char,
            data: *mut c_void,
            callback: Option<Callback>,
        ) {
            // SAFETY: the oracle probe binds a live core fixture.
            unsafe { walk($fault, protocol, data, callback) }
        }
    };
}

mutant!(gate_ignored, Fault::IgnoreGate);
mutant!(service_ignored, Fault::IgnoreService);
mutant!(reentry_ignored, Fault::IgnoreReentry);
mutant!(deduplicated, Fault::Dedupe);
mutant!(stop_ignored, Fault::IgnoreStop);

/// True when every characterized case passes through `candidate`.
fn sweep(candidate: Enumerate) -> bool {
    let fixture = Fixture::new(&cmocka_specs(), &cmocka_registered(), None);
    let mut passes = true;
    for (protocol, stop_after, expected) in characterized() {
        passes &= probe_with(candidate, &fixture, protocol, stop_after, Some(&expected));
    }
    let first = specs(&[("proto_first", Some("RTMP"), SERVICE)]);
    let late = (b"proto_late".to_vec(), Some(b"RTMP".to_vec()), SERVICE);
    let reentering = Fixture::new(&first, &cmocka_registered(), Some(&late));
    passes &= probe_with(
        candidate,
        &reentering,
        b"RTMP",
        0,
        Some(&["proto_first", "proto_late"]),
    );
    let unregistered = Fixture::new(
        &specs(&[("proto_unregistered", Some("FOO"), SERVICE)]),
        &[b"RTMP".to_vec()],
        None,
    );
    passes &= probe_with(candidate, &unregistered, b"FOO", 0, Some(&[]));
    passes
}

#[test]
fn mutants_are_caught() {
    // The unbroken shim passes the same sweep.
    assert!(sweep(obs_enum_output_types_with_protocol));
    for (name, mutant) in [
        ("gate ignored", gate_ignored as Enumerate),
        ("service ignored", service_ignored),
        ("reentry ignored", reentry_ignored),
        ("deduplicated", deduplicated),
        ("stop ignored", stop_ignored),
    ] {
        assert!(!sweep(mutant), "mutant {name} survived");
    }
}

fn text() -> impl Strategy<Value = Vec<u8>> {
    proptest::collection::vec(prop_oneof![3 => Just(b';'), 7 => 1u8..=255u8], 0..8)
}

proptest! {
    #![proptest_config(ProptestConfig { cases: obs_c_oracle::parity::cases(256), failure_persistence: None, ..ProptestConfig::default() })]
    #[test]
    fn arbitrary_fixtures_match_c(
        outputs in proptest::collection::vec(
            (text(), prop::option::of(text()), any::<u32>()),
            0..8,
        ),
        registered in proptest::collection::vec(text(), 0..8),
        reentry in prop::option::of((text(), prop::option::of(text()), any::<u32>())),
        protocol in text(),
        stop_after in 0usize..12,
    ) {
        let fixture = Fixture::new(&outputs, &registered, reentry.as_ref());
        prop_assert!(probe_with(
            obs_enum_output_types_with_protocol,
            &fixture,
            &protocol,
            stop_after,
            None,
        ));
    }
}
