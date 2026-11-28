//! Tier 3: the original C `obs_source_init_audio_hotkeys()` and the Rust
//! core over the production adapters, on a noise-filled real-header source
//! and core (oracle/source_audio_hotkeys.c). Both reach the same recording
//! stand-ins for the two hotkey registrations and the callback getters; the
//! Rust side reaches them through the adapters, which read and write the
//! real fields. Compares every registration in order with its arguments and
//! which fields were already stored, the four fields after, and every other
//! byte of the source and the core, over a grid and a proptest; and rejects
//! mutants. The field reads are not traced (they change nothing), so their
//! order is checked by Tier 1 alone. No intentional differences.
use core::ffi::c_void;
use core::ptr::NonNull;
use obs_source::audio_hotkeys::{
    AudioHotkeys, Description, INVALID_ID, Key, OBS_SOURCE_AUDIO, OBS_SOURCE_TYPE_INPUT, Pair,
    Push, init_audio_hotkeys,
};
use obs_source::ffi::source_audio_hotkeys::{Libobs, Source};
use proptest::prelude::*;

const EVENTS: usize = 8;
const NULL: i64 = 0xfe;

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
struct Case {
    flags: u32,
    kind: i32,
    noise: u8,
    null_descriptions: u8,
    ids: [u64; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
struct Outcome {
    events: u32,
    trace: [[i64; 9]; EVENTS],
    keys: [u64; 4],
    untouched: bool,
}

impl Outcome {
    /// The registrations in order: "P1 1:1 2:2 12 11 0" is a pair on the
    /// source, names 1 and 2 with descriptions 1 and 2, callbacks 1 and 2,
    /// both data the source (11), no field stored before it (`-` is NULL).
    fn calls(&self) -> String {
        let arg = |v: i64| {
            if v == NULL {
                "-".to_owned()
            } else {
                v.to_string()
            }
        };
        let pair = |v: i64| format!("{}{}", arg(v / 16), arg(v % 16));
        self.trace
            .iter()
            .take(usize::try_from(self.events).unwrap())
            .map(|e| {
                let kind = char::from(u8::try_from(e[0]).unwrap());
                if kind == 'P' {
                    format!(
                        "P{} {}:{} {}:{} {} {} {}",
                        arg(e[1]),
                        arg(e[2]),
                        arg(e[3]),
                        arg(e[4]),
                        arg(e[5]),
                        pair(e[6]),
                        pair(e[7]),
                        e[8]
                    )
                } else {
                    format!(
                        "{kind}{} {}:{} {} {} {}",
                        arg(e[1]),
                        arg(e[2]),
                        arg(e[3]),
                        arg(e[6]),
                        arg(e[7]),
                        e[8]
                    )
                }
            })
            .collect::<Vec<_>>()
            .join(" | ")
    }
}

type InitFn = unsafe extern "C" fn(*mut c_void);

unsafe extern "C" {
    fn oracle_source_audio_hotkeys_original() -> InitFn;
    fn oracle_source_audio_hotkeys_run(init: InitFn, case: *const Case, out: *mut Outcome) -> bool;
    fn oracle_source_audio_hotkeys_set_key_reaches() -> bool;
}

/// The Rust core over the production adapters.
unsafe extern "C" fn ported(source: *mut c_void) {
    init_audio_hotkeys(&mut Libobs, Source::from_raw(NonNull::new(source).unwrap()));
}

/// Runs one side; panics when the oracle could not build the fixture or an
/// adapter does not reach its field.
fn run(init: InitFn, case: &Case) -> Outcome {
    let mut out = Outcome::default();
    // SAFETY: the case and the outcome are valid for the call; the oracle
    // hands `init` its own fixture source.
    let valid = unsafe { oracle_source_audio_hotkeys_run(init, case, &mut out) };
    assert!(valid, "the oracle fixture or an adapter failed: {case:?}");
    out
}

/// The original's outcome, when `init` agrees with it.
fn check_with(init: InitFn, case: &Case) -> Option<Outcome> {
    // SAFETY: returns the oracle's original function.
    let original = run(unsafe { oracle_source_audio_hotkeys_original() }, case);
    let other = run(init, case);
    (other == original).then_some(original)
}

fn check(case: &Case) -> Outcome {
    check_with(ported, case)
        .unwrap_or_else(|| panic!("the Rust port disagrees with the original C: {case:?}"))
}

/// A public audio input whose registrations answer 10, 11, 12, 13.
fn base() -> Case {
    Case {
        flags: OBS_SOURCE_AUDIO,
        kind: OBS_SOURCE_TYPE_INPUT,
        noise: 0xa5,
        null_descriptions: 0,
        ids: [10, 11, 12, 13],
    }
}

const INVALID: u64 = u64::MAX;

// --- mutants ------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq)]
enum Change {
    NoTypeCheck,
    NoInvalidStores,
    MonitorFirst,
    SwappedDescriptions,
    StoreAtTheEnd,
    PushCallbacksSwapped,
}

fn mutant(change: Change, source: *mut c_void) {
    let mut h = Libobs;
    let s = Source::from_raw(NonNull::new(source).unwrap());
    // Rebuild the core's steps with one change, through the real adapters.
    let audio = h.output_flags(s) & OBS_SOURCE_AUDIO != 0;
    if !audio || (change != Change::NoTypeCheck && h.source_type(s) != OBS_SOURCE_TYPE_INPUT) {
        if change != Change::NoInvalidStores {
            for key in [
                Key::MuteUnmute,
                Key::MonitorOnOff,
                Key::PushToMute,
                Key::PushToTalk,
            ] {
                h.set_key(s, key, INVALID_ID);
            }
        }
        return;
    }
    let mut stored = Vec::new();
    let mut store = |h: &mut Libobs, key: Key, id: usize| {
        if change == Change::StoreAtTheEnd {
            stored.push((key, id));
        } else {
            h.set_key(s, key, id);
        }
    };
    let mute = |h: &mut Libobs| {
        let (a, b) = (Description::Mute, Description::Unmute);
        let (a, b) = if change == Change::SwappedDescriptions {
            (b, a)
        } else {
            (a, b)
        };
        let d = [h.description(a), h.description(b)];
        h.register_pair(s, Pair::MuteUnmute, [c"libobs.mute", c"libobs.unmute"], d)
    };
    let monitor = |h: &mut Libobs| {
        let d = [
            h.description(Description::MonitorOn),
            h.description(Description::MonitorOff),
        ];
        h.register_pair(
            s,
            Pair::MonitorOnOff,
            [c"libobs.monitor-on", c"libobs.monitor-off"],
            d,
        )
    };
    if change == Change::MonitorFirst {
        let id = monitor(&mut h);
        store(&mut h, Key::MonitorOnOff, id);
        let id = mute(&mut h);
        store(&mut h, Key::MuteUnmute, id);
    } else {
        let id = mute(&mut h);
        store(&mut h, Key::MuteUnmute, id);
        let id = monitor(&mut h);
        store(&mut h, Key::MonitorOnOff, id);
    }
    let (ptm, ptt) = if change == Change::PushCallbacksSwapped {
        (Push::ToTalk, Push::ToMute)
    } else {
        (Push::ToMute, Push::ToTalk)
    };
    let d = h.description(Description::PushToMute);
    let id = h.register(s, ptm, c"libobs.push-to-mute", d);
    store(&mut h, Key::PushToMute, id);
    let d = h.description(Description::PushToTalk);
    let id = h.register(s, ptt, c"libobs.push-to-talk", d);
    store(&mut h, Key::PushToTalk, id);
    for (key, id) in stored {
        h.set_key(s, key, id);
    }
}

macro_rules! mutant {
    ($name:ident, $change:expr) => {
        unsafe extern "C" fn $name(source: *mut c_void) {
            mutant($change, source);
        }
    };
}

mutant!(m_no_type_check, Change::NoTypeCheck);
mutant!(m_no_invalid_stores, Change::NoInvalidStores);
mutant!(m_monitor_first, Change::MonitorFirst);
mutant!(m_swapped_descriptions, Change::SwappedDescriptions);
mutant!(m_store_at_the_end, Change::StoreAtTheEnd);
mutant!(m_push_swapped, Change::PushCallbacksSwapped);

// --- cases --------------------------------------------------------------

fn pinned() {
    // The four registrations, in order, each stored before the next.
    let out = check(&base());
    assert_eq!(
        out.calls(),
        "P1 1:1 2:2 12 11 0 | P1 3:3 4:4 34 11 1 | S1 5:5 5 1 3 | S1 6:6 6 1 7"
    );
    assert_eq!(out.keys, [10, 11, 12, 13]);
    assert!(out.untouched);

    // NULL descriptions are passed on.
    let mut c = base();
    c.null_descriptions = 0b0011_1111;
    assert_eq!(
        check(&c).calls(),
        "P1 1:- 2:- 12 11 0 | P1 3:- 4:- 34 11 1 | S1 5:- 5 1 3 | S1 6:- 6 1 7"
    );

    // Not audio, or not an input: nothing registered, all four invalid.
    for (flags, kind) in [(0, OBS_SOURCE_TYPE_INPUT), (OBS_SOURCE_AUDIO, 1)] {
        let mut c = base();
        c.flags = flags;
        c.kind = kind;
        let out = check(&c);
        assert_eq!(out.calls(), "");
        assert_eq!(out.keys, [INVALID; 4]);
        assert!(out.untouched);
    }

    // A failed registration's ID is stored as it is.
    let mut c = base();
    c.ids = [INVALID, 0, INVALID, 1];
    assert_eq!(check(&c).keys, [INVALID, 0, INVALID, 1]);
}

fn grid() -> Vec<Case> {
    let mut cases = Vec::new();
    for flags in [
        0,
        1,
        OBS_SOURCE_AUDIO,
        OBS_SOURCE_AUDIO | 1,
        !0,
        !OBS_SOURCE_AUDIO,
    ] {
        for kind in [-1, 0, 1, 2, 3, 4, i32::MAX, i32::MIN] {
            for noise in [0x00, 0xa5, 0xff] {
                for null_descriptions in [0, 0b0000_1100, 0b0011_1111] {
                    cases.push(Case {
                        flags,
                        kind,
                        noise,
                        null_descriptions,
                        ids: [1, 2, 3, 4],
                    });
                }
            }
        }
    }
    cases
}

fn grid_and_mutants() {
    assert!(
        // SAFETY: the oracle builds and frees its own source.
        unsafe { oracle_source_audio_hotkeys_set_key_reaches() },
        "set_key writes another field"
    );
    let cases = grid();
    for c in &cases {
        assert!(check(c).untouched);
    }
    let mutants: [(&str, InitFn); 6] = [
        ("no type check", m_no_type_check),
        ("no invalid stores", m_no_invalid_stores),
        ("monitor pair first", m_monitor_first),
        ("mute descriptions swapped", m_swapped_descriptions),
        ("stores at the end", m_store_at_the_end),
        ("push callbacks swapped", m_push_swapped),
    ];
    for (name, init) in mutants {
        assert!(
            cases.iter().any(|c| check_with(init, c).is_none()),
            "the mutant '{name}' agreed with the original C"
        );
    }
}

fn random_cases() {
    let mut runner = proptest::test_runner::TestRunner::new(ProptestConfig {
        cases: obs_c_oracle::parity::cases(512),
        failure_persistence: None,
        ..ProptestConfig::default()
    });
    runner
        .run(
            &(
                prop_oneof![Just(OBS_SOURCE_AUDIO), any::<u32>()],
                prop_oneof![Just(OBS_SOURCE_TYPE_INPUT), any::<i32>()],
                any::<u8>(),
                0u8..64,
                proptest::array::uniform4(any::<u64>()),
            ),
            |(flags, kind, noise, null_descriptions, ids)| {
                let c = Case {
                    flags,
                    kind,
                    noise,
                    null_descriptions,
                    ids,
                };
                prop_assert!(check(&c).untouched);
                Ok(())
            },
        )
        .unwrap();
}

#[test]
fn audio_hotkeys_match_c() {
    pinned();
    grid_and_mutants();
    random_cases();
}
