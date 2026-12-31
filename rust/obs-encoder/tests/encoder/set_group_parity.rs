//! Tier 3: the Rust `obs_encoder_set_group()` against the original C
//! (`obs-encoder-set-group.c.h`, compiled as `oracle_obs_encoder_set_group`
//! with the fixture's reference pair) over recording fixture groups and
//! encoders. Both sides use the production field adapter and the real
//! `obs_encoder_active`, `obs_encoder_get_name` and
//! `obs_encoder_group_num_started` exports.
//!
//! Compared: the return value, every encoder's group and reference count,
//! both groups' membership and order, and every log line's level and exact
//! text. The fixed cases mirror `test_encoder_set_group.c`,
//! `test_encoder_group_move.c` and `test_encoder_group_null.c`; the property
//! test sweeps arbitrary small fixtures. No intentional differences. The
//! oracle swaps the process-wide log handler, so every run and probe holds the
//! encoder test binary's `LOG_HANDLER` mutex.
use core::ffi::{c_char, c_int, c_long, c_uint, c_void};
use obs_c_oracle as _;
use obs_encoder::ffi::set_group::obs_encoder_set_group;
use proptest::prelude::*;
use std::ffi::CStr;

type SetGroup = unsafe extern "C" fn(*mut c_void, *mut c_void) -> bool;

unsafe extern "C" {
    fn oracle_encoder_set_group_reset(
        encoders: c_int,
        groups: c_int,
        group_of: *const c_int,
        active: *const bool,
        refs: *const c_long,
        started: *const u32,
        names: *const *const c_char,
    );
    fn oracle_encoder_set_group_original(encoder: c_int, group: c_int);
    fn oracle_encoder_set_group_probe(candidate: SetGroup, encoder: c_int, group: c_int) -> c_uint;
    fn oracle_encoder_set_group_last_result() -> bool;
    fn oracle_encoder_set_group_last_encoder_group(encoder: c_int) -> c_int;
    fn oracle_encoder_set_group_last_refs(encoder: c_int) -> c_long;
    fn oracle_encoder_set_group_last_group_count(group: c_int) -> c_int;
    fn oracle_encoder_set_group_last_group_member(group: c_int, index: c_int) -> c_int;
    fn oracle_encoder_set_group_last_log_count() -> c_uint;
    fn oracle_encoder_set_group_last_log_level(index: c_uint) -> c_int;
    fn oracle_encoder_set_group_last_log_text(index: c_uint) -> *const c_char;
    fn oracle_encoder_set_group_layout(out: *mut usize);

    /* The production adapter, reached by the mutants below. */
    fn obs_encoder_set_group_release(encoder: *mut c_void);
    fn oracle_encoder_set_group_push_again(group: *mut c_void, encoder: *mut c_void);
    fn blog(level: c_int, format: *const c_char, ...);
}

const MAX_ENCODERS: usize = 4;
const MAX_GROUPS: usize = 3;

/// Every probe captures log lines through the process-wide log handler. The
/// encoder `LOG_HANDLER` mutex only orders this module's tests; other modules
/// of the shared test binary swap the same handler under their own locks, and
/// a swap between the original and the candidate run loses a line on one side
/// only (diff bit 32). Run each test alone in a child process, as the other
/// log-capturing encoder parity tests do.
macro_rules! isolate {
    ($name:literal) => {
        if !super::isolated(concat!(module_path!(), "::", $name)) {
            return;
        }
    };
}

#[derive(Clone, Debug)]
struct Case {
    encoders: usize,
    groups: usize,
    group_of: [i32; MAX_ENCODERS],
    active: [bool; MAX_ENCODERS],
    refs: [c_long; MAX_ENCODERS],
    started: [u32; MAX_GROUPS],
    names: [Option<&'static str>; MAX_ENCODERS],
    encoder: i32,
    group: i32,
}

impl Case {
    fn new(encoders: usize, groups: usize) -> Self {
        Self {
            encoders,
            groups,
            group_of: [-1; MAX_ENCODERS],
            active: [false; MAX_ENCODERS],
            refs: [0; MAX_ENCODERS],
            started: [0; MAX_GROUPS],
            names: [Some("encoder"), None, None, None],
            encoder: if encoders == 0 { -1 } else { 0 },
            group: if groups == 0 { -1 } else { 0 },
        }
    }

    fn name(mut self, index: usize, name: &'static str) -> Self {
        self.names[index] = Some(name);
        self
    }

    fn in_group(mut self, encoder: usize, group: i32) -> Self {
        self.group_of[encoder] = group;
        self
    }

    fn refs(mut self, encoder: usize, refs: c_long) -> Self {
        self.refs[encoder] = refs;
        self
    }

    fn started(mut self, group: usize, started: u32) -> Self {
        self.started[group] = started;
        self
    }

    fn active(mut self, encoder: usize) -> Self {
        self.active[encoder] = true;
        self
    }

    fn call(mut self, encoder: i32, group: i32) -> Self {
        self.encoder = encoder;
        self.group = group;
        self
    }

    fn configure(&self) -> Vec<std::ffi::CString> {
        let names: Vec<_> = self
            .names
            .iter()
            .map(|name| std::ffi::CString::new(name.unwrap_or("")).unwrap())
            .collect();
        let pointers: Vec<*const c_char> = names.iter().map(|name| name.as_ptr()).collect();
        let group_of: Vec<c_int> = self.group_of.iter().map(|&group| group as c_int).collect();
        let refs: Vec<c_long> = self.refs.to_vec();
        // SAFETY: all arrays have the sizes the oracle reads and stay alive
        // for the run; the pointer array borrows the names above.
        unsafe {
            oracle_encoder_set_group_reset(
                self.encoders as c_int,
                self.groups as c_int,
                group_of.as_ptr(),
                self.active.as_ptr(),
                refs.as_ptr(),
                self.started.as_ptr(),
                pointers.as_ptr(),
            );
        }
        names
    }

    fn run(&self) -> Observed {
        // The oracle swaps the process-wide log handler; serialize the runs.
        let _guard = super::LOG_HANDLER.lock().unwrap_or_else(|e| e.into_inner());
        let names = self.configure();
        // SAFETY: the fixture is configured and the call is single-threaded.
        unsafe { oracle_encoder_set_group_original(self.encoder, self.group) };
        let observed = self.observe();
        drop(names);
        observed
    }

    fn observe(&self) -> Observed {
        let mut observed = Observed {
            // SAFETY: the oracle owns the last-run snapshot on this thread.
            result: unsafe { oracle_encoder_set_group_last_result() },
            encoder_group: Vec::new(),
            refs: Vec::new(),
            group_count: Vec::new(),
            group_members: Vec::new(),
            logs: Vec::new(),
        };
        for encoder in 0..self.encoders {
            // SAFETY: the index is inside the configured fixture.
            observed
                .encoder_group
                .push(unsafe { oracle_encoder_set_group_last_encoder_group(encoder as c_int) });
            // SAFETY: the same live snapshot as the group getter above.
            observed
                .refs
                .push(unsafe { oracle_encoder_set_group_last_refs(encoder as c_int) });
        }
        for group in 0..self.groups {
            // SAFETY: the index is inside the configured fixture.
            let count = unsafe { oracle_encoder_set_group_last_group_count(group as c_int) };
            observed.group_count.push(count);
            let mut members = Vec::new();
            for index in 0..count {
                // SAFETY: the count bounds the member index in the snapshot.
                members.push(unsafe {
                    oracle_encoder_set_group_last_group_member(group as c_int, index)
                });
            }
            observed.group_members.push(members);
        }
        // SAFETY: the getters bound the index by the captured count.
        let logs = unsafe { oracle_encoder_set_group_last_log_count() };
        for index in 0..logs {
            // SAFETY: the count bounds both log getters.
            let level = unsafe { oracle_encoder_set_group_last_log_level(index) };
            // SAFETY: the returned line is NUL-terminated and lives in the
            // oracle's last-run snapshot.
            let text = unsafe { CStr::from_ptr(oracle_encoder_set_group_last_log_text(index)) }
                .to_str()
                .unwrap()
                .to_owned();
            observed.logs.push((level, text));
        }
        observed
    }

    fn probe(&self) -> c_uint {
        // The oracle swaps the process-wide log handler; serialize the probes.
        let _guard = super::LOG_HANDLER.lock().unwrap_or_else(|e| e.into_inner());
        let names = self.configure();
        // SAFETY: same fixture and single-threaded contract as `run`.
        let diff = unsafe {
            oracle_encoder_set_group_probe(obs_encoder_set_group, self.encoder, self.group)
        };
        drop(names);
        diff
    }
}

#[derive(Debug, PartialEq, Eq)]
struct Observed {
    result: bool,
    encoder_group: Vec<c_int>,
    refs: Vec<c_long>,
    group_count: Vec<c_int>,
    group_members: Vec<Vec<c_int>>,
    logs: Vec<(c_int, String)>,
}

fn log(level: c_int, text: &str) -> (c_int, String) {
    (level, text.to_owned())
}

#[test]
fn real_header_layout() {
    let mut layout = [usize::MAX; 6];
    // SAFETY: six writable sizes.
    unsafe { oracle_encoder_set_group_layout(layout.as_mut_ptr()) };
    // The group mutex leads its struct, so it is the first lock the original
    // takes; the encoder's group pointer and atomic flag follow their owners.
    assert_eq!(layout[0], 0);
    assert!(layout[1] > layout[0]);
    assert!(layout[2] > layout[1]);
    // The encoder's back-pointer is in a different struct, so only its
    // presence after the context is asserted.
    assert!(layout[3] > 0);
    assert_eq!(layout[4], size_of::<c_long>());
    assert_eq!(layout[5], size_of::<bool>());
}

#[test]
fn test_encoder_set_group_null_encoder() {
    isolate!("test_encoder_set_group_null_encoder");
    let no_encoder = Case::new(0, 1).call(-1, -1);
    let null_message = log(400, "obs_encoder_set_group: Null 'encoder' parameter");
    assert_eq!(
        no_encoder.run(),
        Observed {
            result: false,
            encoder_group: Vec::new(),
            refs: Vec::new(),
            group_count: vec![0],
            group_members: vec![Vec::new()],
            logs: vec![null_message.clone()],
        }
    );
    let with_group = Case::new(0, 1).call(-1, 0);
    assert_eq!(
        with_group.run(),
        Observed {
            result: false,
            encoder_group: Vec::new(),
            refs: Vec::new(),
            group_count: vec![0],
            group_members: vec![Vec::new()],
            logs: vec![null_message],
        }
    );
    assert_eq!(no_encoder.probe(), 0);
    assert_eq!(with_group.probe(), 0);
}

#[test]
fn test_encoder_set_group_active_encoder_is_refused_first() {
    isolate!("test_encoder_set_group_active_encoder_is_refused_first");
    let base = Case::new(1, 2)
        .name(0, "active")
        .in_group(0, 0)
        .refs(0, 1)
        .active(0);
    let message = log(
        100,
        "obs_encoder_set_group: encoder 'active' is already active",
    );
    for (encoder, group) in [(0, 0), (0, 1), (0, -1)] {
        let case = base.clone().call(encoder, group);
        assert_eq!(
            case.run(),
            Observed {
                result: false,
                encoder_group: vec![0],
                refs: vec![1],
                group_count: vec![1, 0],
                group_members: vec![vec![0], Vec::new()],
                logs: vec![message.clone()],
            }
        );
        assert_eq!(case.probe(), 0);
    }
    let started = base.clone().started(1, 1).call(0, 1);
    assert_eq!(
        started.run(),
        Observed {
            result: false,
            encoder_group: vec![0],
            refs: vec![1],
            group_count: vec![1, 0],
            group_members: vec![vec![0], Vec::new()],
            logs: vec![message],
        }
    );
    assert_eq!(started.probe(), 0);
}

#[test]
fn test_encoder_set_group_null_group_without_a_group_is_a_noop() {
    isolate!("test_encoder_set_group_null_group_without_a_group_is_a_noop");
    let case = Case::new(1, 0).call(0, -1);
    let before = case.run();
    assert_eq!(
        before,
        Observed {
            result: true,
            encoder_group: vec![-1],
            refs: vec![0],
            group_count: Vec::new(),
            group_members: Vec::new(),
            logs: Vec::new(),
        }
    );
    assert_eq!(case.probe(), 0);
    assert_eq!(case.run(), before);
}

#[test]
fn test_encoder_set_group_join_takes_one_reference() {
    isolate!("test_encoder_set_group_join_takes_one_reference");
    let join = Case::new(1, 1).name(0, "joiner").call(0, 0);
    assert_eq!(
        join.run(),
        Observed {
            result: true,
            encoder_group: vec![0],
            refs: vec![1],
            group_count: vec![1],
            group_members: vec![vec![0]],
            logs: Vec::new(),
        }
    );
    assert_eq!(join.probe(), 0);

    let same = Case::new(1, 1).in_group(0, 0).refs(0, 1).call(0, 0);
    assert_eq!(
        same.run(),
        Observed {
            result: true,
            encoder_group: vec![0],
            refs: vec![1],
            group_count: vec![1],
            group_members: vec![vec![0]],
            logs: Vec::new(),
        }
    );
    assert_eq!(same.probe(), 0);

    let leave = Case::new(1, 1).in_group(0, 0).refs(0, 1).call(0, -1);
    assert_eq!(
        leave.run(),
        Observed {
            result: true,
            encoder_group: vec![-1],
            refs: vec![0],
            group_count: vec![0],
            group_members: vec![Vec::new()],
            logs: Vec::new(),
        }
    );
    assert_eq!(leave.probe(), 0);
}

#[test]
fn test_encoder_set_group_same_group_wins_over_started() {
    isolate!("test_encoder_set_group_same_group_wins_over_started");
    let case = Case::new(1, 1)
        .in_group(0, 0)
        .refs(0, 1)
        .started(0, 1)
        .call(0, 0);
    assert_eq!(
        case.run(),
        Observed {
            result: true,
            encoder_group: vec![0],
            refs: vec![1],
            group_count: vec![1],
            group_members: vec![vec![0]],
            logs: Vec::new(),
        }
    );
    assert_eq!(case.probe(), 0);
}

#[test]
fn test_encoder_set_group_started_destination_is_refused_before_leaving() {
    isolate!("test_encoder_set_group_started_destination_is_refused_before_leaving");
    let message = log(
        100,
        "obs_encoder_set_group: specified group has started encoders",
    );
    let from_none = Case::new(1, 2).started(1, 2).call(0, 1);
    assert_eq!(
        from_none.run(),
        Observed {
            result: false,
            encoder_group: vec![-1],
            refs: vec![0],
            group_count: vec![0, 0],
            group_members: vec![Vec::new(), Vec::new()],
            logs: vec![message.clone()],
        }
    );
    assert_eq!(from_none.probe(), 0);

    let from_idle = Case::new(1, 2)
        .in_group(0, 0)
        .refs(0, 1)
        .started(1, 2)
        .call(0, 1);
    assert_eq!(
        from_idle.run(),
        Observed {
            result: false,
            encoder_group: vec![0],
            refs: vec![1],
            group_count: vec![1, 0],
            group_members: vec![vec![0], Vec::new()],
            logs: vec![message.clone()],
        }
    );
    assert_eq!(from_idle.probe(), 0);

    let both_started = Case::new(1, 2)
        .in_group(0, 0)
        .refs(0, 1)
        .started(0, 1)
        .started(1, 2)
        .call(0, 1);
    assert_eq!(
        both_started.run(),
        Observed {
            result: false,
            encoder_group: vec![0],
            refs: vec![1],
            group_count: vec![1, 0],
            group_members: vec![vec![0], Vec::new()],
            logs: vec![message],
        }
    );
    assert_eq!(both_started.probe(), 0);
}

#[test]
fn test_encoder_set_group_started_old_group_is_refused() {
    isolate!("test_encoder_set_group_started_old_group_is_refused");
    let message = log(
        100,
        "obs_encoder_set_group: encoder 'stuck' existing group has started encoders",
    );
    for group in [-1, 1] {
        let case = Case::new(1, 2)
            .name(0, "stuck")
            .in_group(0, 0)
            .refs(0, 1)
            .started(0, 1)
            .call(0, group);
        assert_eq!(
            case.run(),
            Observed {
                result: false,
                encoder_group: vec![0],
                refs: vec![1],
                group_count: vec![1, 0],
                group_members: vec![vec![0], Vec::new()],
                logs: vec![message.clone()],
            }
        );
        assert_eq!(case.probe(), 0);
    }
    let moved = Case::new(1, 2)
        .name(0, "stuck")
        .in_group(0, 0)
        .refs(0, 1)
        .call(0, 1);
    assert_eq!(
        moved.run(),
        Observed {
            result: true,
            encoder_group: vec![1],
            refs: vec![1],
            group_count: vec![0, 1],
            group_members: vec![Vec::new(), vec![0]],
            logs: Vec::new(),
        }
    );
    assert_eq!(moved.probe(), 0);
}

#[test]
fn test_encoder_set_group_leaving_keeps_the_other_members() {
    isolate!("test_encoder_set_group_leaving_keeps_the_other_members");
    let all = Case::new(3, 1)
        .in_group(0, 0)
        .in_group(1, 0)
        .in_group(2, 0)
        .refs(0, 1)
        .refs(1, 1)
        .refs(2, 1);
    let leave = all.clone().call(1, -1);
    assert_eq!(
        leave.run(),
        Observed {
            result: true,
            encoder_group: vec![0, -1, 0],
            refs: vec![1, 0, 1],
            group_count: vec![2],
            group_members: vec![vec![0, 2]],
            logs: Vec::new(),
        }
    );
    assert_eq!(leave.probe(), 0);

    // The state after the leave above: b is out, [a, c] remain. Rejoining
    // appends at the end.
    let rejoin = Case::new(3, 1)
        .in_group(0, 0)
        .in_group(1, -1)
        .in_group(2, 0)
        .refs(0, 1)
        .refs(1, 0)
        .refs(2, 1)
        .call(1, 0);
    assert_eq!(
        rejoin.run(),
        Observed {
            result: true,
            encoder_group: vec![0, 0, 0],
            refs: vec![1, 1, 1],
            group_count: vec![3],
            group_members: vec![vec![0, 2, 1]],
            logs: Vec::new(),
        }
    );
    assert_eq!(rejoin.probe(), 0);
}

#[test]
fn test_encoder_set_group_move_between_idle_groups() {
    isolate!("test_encoder_set_group_move_between_idle_groups");
    let case = Case::new(1, 2).in_group(0, 0).refs(0, 1).call(0, 1);
    assert_eq!(
        case.run(),
        Observed {
            result: true,
            encoder_group: vec![1],
            refs: vec![1],
            group_count: vec![0, 1],
            group_members: vec![Vec::new(), vec![0]],
            logs: Vec::new(),
        }
    );
    assert_eq!(case.probe(), 0);
}

fn config() -> impl Strategy<Value = Case> {
    (
        0usize..=2,
        0usize..=2,
        prop::array::uniform4(-1i32..=2),
        prop::array::uniform4(any::<bool>()),
        prop::array::uniform4(-1i32..=2),
        prop::array::uniform3(0u32..=2),
        prop::array::uniform4(0u8..=3),
        -1i32..=2,
        -1i32..=2,
    )
        .prop_map(
            |(encoders, groups, group_of, active, refs, started, name_pick, encoder, group)| {
                let names = [Some("alpha"), Some("beta"), Some("gamma"), Some("delta")];
                let encoder = if encoders == 0 {
                    -1
                } else {
                    encoder.clamp(-1, encoders as i32 - 1)
                };
                let group = if groups == 0 {
                    -1
                } else {
                    group.clamp(-1, groups as i32 - 1)
                };
                Case {
                    encoders,
                    groups,
                    group_of,
                    active,
                    refs: refs.map(c_long::from),
                    started,
                    names: name_pick.map(|pick| names[usize::from(pick)]),
                    encoder,
                    group,
                }
            },
        )
}

proptest! {
    #![proptest_config(ProptestConfig { cases: obs_c_oracle::parity::cases(256), failure_persistence: None, ..ProptestConfig::default() })]
    fn any_case_matches_c_cases(case in config()) {
        prop_assert_eq!(case.probe(), 0, "case {:?}", case);
    }
}

#[test]
fn any_case_matches_c() {
    isolate!("any_case_matches_c");
    any_case_matches_c_cases();
}

// ---------------------------------------------------------------------------
// mutants, over the same probe

unsafe extern "C" fn always_false(_encoder: *mut c_void, _group: *mut c_void) -> bool {
    false
}

unsafe extern "C" fn always_true(_encoder: *mut c_void, _group: *mut c_void) -> bool {
    true
}

unsafe extern "C" fn extra_release(encoder: *mut c_void, group: *mut c_void) -> bool {
    // SAFETY: the probe supplies its own live fixture encoder and group.
    let result = unsafe { obs_encoder_set_group(encoder, group) };
    if result && !encoder.is_null() {
        // SAFETY: the probe's fixture release records the extra drop.
        unsafe { obs_encoder_set_group_release(encoder) };
    }
    result
}

unsafe extern "C" fn duplicate_member(encoder: *mut c_void, group: *mut c_void) -> bool {
    // SAFETY: the probe supplies its own live fixture encoder and group.
    let result = unsafe { obs_encoder_set_group(encoder, group) };
    if result && !group.is_null() {
        // SAFETY: the probe's fixture darray takes the same pointer again.
        unsafe { oracle_encoder_set_group_push_again(group, encoder) };
    }
    result
}

unsafe extern "C" fn extra_log(encoder: *mut c_void, group: *mut c_void) -> bool {
    // SAFETY: the probe supplies its own live fixture encoder and group.
    let result = unsafe { obs_encoder_set_group(encoder, group) };
    // SAFETY: a static terminated format without conversion arguments.
    unsafe { blog(100, c"obs_encoder_set_group: mutant extra line".as_ptr()) };
    result
}

#[test]
fn mutants_are_caught() {
    isolate!("mutants_are_caught");
    // A case where every branch is meaningful: a join, a move out of a
    // started group, and a destination refusal.
    let cases = [
        Case::new(1, 2).name(0, "mutant").call(0, 1),
        Case::new(1, 2)
            .name(0, "mutant")
            .in_group(0, 0)
            .refs(0, 1)
            .started(0, 1)
            .call(0, -1),
        Case::new(1, 2)
            .name(0, "mutant")
            .in_group(0, 0)
            .refs(0, 1)
            .started(1, 1)
            .call(0, 1),
    ];
    for (name, mutant) in [
        ("always_false", always_false as SetGroup),
        ("always_true", always_true),
        ("extra_release", extra_release),
        ("duplicate_member", duplicate_member),
        ("extra_log", extra_log),
    ] {
        let mut caught = false;
        for case in &cases {
            let names = case.configure();
            // SAFETY: the fixture is configured; the mutant only touches it.
            let diff = unsafe { oracle_encoder_set_group_probe(mutant, case.encoder, case.group) };
            drop(names);
            caught |= diff != 0;
        }
        assert!(caught, "{name} survived");
    }
}
