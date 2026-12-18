//! Tier 3: the safe core of `libobs/obs-context-runtime.c.h` (#7091) against
//! the original C (`oracle/context_runtime.c`).
//!
//! The oracle compiles the unmodified C file over a fixture holding a real
//! `struct obs_core` (the unnamed counter) and a real uthash name table
//! (`HASH_ADD_STR` of `struct obs_context_data`), with the C reference name
//! functions of `oracle/context_names.c` underneath. For each scenario — the
//! counter, the table's names and the ordered calls — the same inputs run
//! through both sides: `dup_name`, `name_exists` (the C
//! `context_name_exists`) and `deduplicate_name` (the C
//! `obs_context_deduplicate_name`). Compared:
//!
//! - every call's result;
//! - the counter after every call;
//! - the ordered trace of the steps both sides record: 'U' for the counter
//!   address handed on, and 'E' for each lookup question with the table (the
//!   fixture's 't', anything else '?') and the name as text ("..." or '~'
//!   for NULL).
//!
//! NULL names are driven only through `dup_name`: the unmodified
//! `context_name_exists()` hands the name to `HASH_FIND_STR`, which calls
//! `strlen` on it, so a NULL name is undefined in the C (the Tier 1 cases
//! pin how the safe core forwards it).

use std::collections::HashSet;
use std::ffi::{CStr, CString, c_char, c_void};
use std::ptr;

use obs_c_oracle::context_runtime::{
    oracle_context_runtime_clear, oracle_context_runtime_counter,
    oracle_context_runtime_deduplicate, oracle_context_runtime_dup, oracle_context_runtime_exists,
    oracle_context_runtime_reset, oracle_context_runtime_taken, oracle_context_runtime_trace,
};
use obs_core::context_runtime::{Host, deduplicate_name, dup_name, name_exists};

unsafe extern "C" {
    fn bfree(ptr: *mut c_void);
}

/// Frees this thread's oracle fixture when a scenario ends, even on a panic.
struct Disarm;

impl Drop for Disarm {
    fn drop(&mut self) {
        // SAFETY: frees the fixture this thread armed; nothing uses it after
        // the scenario returns.
        unsafe { oracle_context_runtime_clear() };
    }
}

/// The fixture table's head as the safe core sees it: the C passes its own
/// `phash` through untouched, and the fake host marks it 't' as the oracle
/// marks its fixture's table.
const TABLE: usize = 0x1000;

enum Call {
    /// `dup_name(name, private)`.
    Dup(Option<&'static [u8]>, bool),
    /// `name_exists(TABLE, name)`.
    Exists(&'static [u8]),
    /// `deduplicate_name(TABLE, name)`.
    Dedup(&'static [u8]),
}

struct Scenario {
    what: &'static str,
    counter: i64,
    taken: &'static [&'static [u8]],
    calls: &'static [Call],
}

const SCENARIOS: &[Scenario] = &[
    Scenario {
        what: "dup_name: NULL, empty, plain, private NULL and the counter across 9999",
        counter: 9998,
        taken: &[],
        calls: &[
            Call::Dup(None, false),
            Call::Dup(Some(b""), false),
            Call::Dup(Some(b"A"), false),
            Call::Dup(None, true),
            Call::Dup(None, false),
            Call::Dup(Some(b""), true),
        ],
    },
    Scenario {
        what: "dup_name: a negative counter and a private context's NULL name",
        counter: -5,
        taken: &[],
        calls: &[
            Call::Dup(None, true),
            Call::Dup(None, false),
            Call::Dup(Some(b"X"), true),
        ],
    },
    Scenario {
        what: "dup_name: a taken name is still copied, never deduplicated",
        counter: 3,
        taken: &[b"A", b"A 2"],
        calls: &[
            Call::Dup(Some(b"A"), false),
            Call::Dup(Some(b"A 2"), true),
            Call::Dup(None, false),
        ],
    },
    Scenario {
        what: "name_exists: an empty table answers false",
        counter: 0,
        taken: &[],
        calls: &[Call::Exists(b"A"), Call::Exists(b""), Call::Exists(b"A 2")],
    },
    Scenario {
        what: "name_exists: exact bytes in the table, not prefixes",
        counter: 0,
        taken: &[b"A", b"A 2", b"B", b""],
        calls: &[
            Call::Exists(b"A"),
            Call::Exists(b"A 2"),
            Call::Exists(b"A 3"),
            Call::Exists(b"B"),
            Call::Exists(b"B 2"),
            Call::Exists(b""),
            Call::Exists(b"a"),
        ],
    },
    Scenario {
        what: "deduplicate_name: free names ask once and return NULL",
        counter: 0,
        taken: &[b"B", b"B 2"],
        calls: &[Call::Dedup(b"A"), Call::Dedup(b""), Call::Dedup(b"B 3")],
    },
    Scenario {
        what: "deduplicate_name: starts at suffix 2 and returns the first free one",
        counter: 0,
        taken: &[b"A", b"A 2", b"A 4"],
        calls: &[Call::Dedup(b"A")],
    },
    Scenario {
        what: "deduplicate_name: asks from suffix 2 again on the next call (no hints)",
        counter: 0,
        taken: &[b"A", b"A 2"],
        calls: &[Call::Dedup(b"A"), Call::Dedup(b"A"), Call::Dedup(b"A")],
    },
    Scenario {
        what: "deduplicate_name: a run of taken suffixes",
        counter: 0,
        taken: &[b"N", b"N 2", b"N 3", b"N 4", b"N 5"],
        calls: &[Call::Dedup(b"N"), Call::Dedup(b"N")],
    },
    Scenario {
        what: "deduplicate_name: an empty name and a suffix-like name",
        counter: 0,
        taken: &[b"", b" 2", b"A 2", b"A 2 2"],
        calls: &[Call::Dedup(b""), Call::Dedup(b"A 2"), Call::Dedup(b"A")],
    },
    Scenario {
        what: "deduplicate_name: percent sequences and non-UTF-8 bytes go through verbatim",
        counter: 0,
        taken: &[b"%s %d %n %%", b"\xff\xfe\x80"],
        calls: &[
            Call::Dedup(b"%s %d %n %%"),
            Call::Dedup(b"\xff\xfe\x80"),
            Call::Exists(b"\xff\xfe\x80"),
            Call::Dedup(b"%s %d %n %% 2"),
        ],
    },
    Scenario {
        what: "mixed calls share one counter and leave the table unchanged",
        counter: 7,
        taken: &[b"A", b"A 2"],
        calls: &[
            Call::Dup(None, false),
            Call::Exists(b"A"),
            Call::Dedup(b"A"),
            Call::Dup(Some(b""), true),
            Call::Exists(b"A 3"),
            Call::Dedup(b"B"),
            Call::Dup(None, false),
        ],
    },
];

/// The safe core's [`Host`] in the parity test: a fake table of the taken
/// names, the unnamed counter, and the same ordered trace the oracle records.
struct RustHost {
    table: usize,
    taken: HashSet<Vec<u8>>,
    counter: i64,
    trace: Vec<u8>,
}

impl RustHost {
    fn new(taken: &[&[u8]], counter: i64) -> Self {
        Self {
            table: TABLE,
            taken: taken.iter().map(|name| name.to_vec()).collect(),
            counter,
            trace: Vec::new(),
        }
    }

    /// `rt_text`: `~` for NULL, else the bytes between `"` and `"`.
    fn text(&mut self, name: Option<&[u8]>) {
        match name {
            None => self.trace.push(b'~'),
            Some(bytes) => {
                self.trace.push(b'"');
                self.trace.extend_from_slice(bytes);
                self.trace.push(b'"');
            }
        }
    }
}

impl Host for RustHost {
    fn unnamed_index(&mut self) -> &mut i64 {
        self.trace.push(b'U');
        &mut self.counter
    }

    fn exists(&mut self, table: usize, name: Option<&[u8]>) -> bool {
        self.trace.push(b'E');
        self.trace
            .push(if table == self.table { b't' } else { b'?' });
        self.text(name);
        match name {
            None => false,
            Some(bytes) => self.taken.contains(bytes),
        }
    }
}

/// Takes a name the oracle returned: its bytes, then `bfree`.
fn take(raw: *mut c_char) -> Option<Vec<u8>> {
    if raw.is_null() {
        return None;
    }
    // SAFETY: the oracle returns a NUL-terminated `bmalloc`'d name.
    let bytes = unsafe { CStr::from_ptr(raw) }.to_bytes().to_vec();
    // SAFETY: the same allocation, freed once.
    unsafe { bfree(raw.cast()) };
    Some(bytes)
}

fn check_scenario(scenario: &Scenario) {
    let what = scenario.what;
    // SAFETY: arms this thread's fixture with a fresh table and trace.
    unsafe { oracle_context_runtime_reset(scenario.counter) };
    let _disarm = Disarm;

    for name in scenario.taken {
        let c_name = CString::new(*name).expect("no NUL");
        // SAFETY: `c_name` outlives the call; the fixture copies the bytes.
        unsafe { oracle_context_runtime_taken(c_name.as_ptr()) };
    }

    let mut host = RustHost::new(scenario.taken, scenario.counter);
    for (i, call) in scenario.calls.iter().enumerate() {
        match call {
            Call::Dup(name, private) => {
                let (name, private) = (*name, *private);
                let c_name = name.map(|bytes| CString::new(bytes).expect("no NUL"));
                let name_ptr = match &c_name {
                    Some(c_name) => c_name.as_ptr(),
                    None => ptr::null(),
                };
                // SAFETY: `name_ptr` is NULL or `c_name`, alive for the call.
                let raw = unsafe { oracle_context_runtime_dup(name_ptr, private) };
                let oracle = take(raw);
                let rust = dup_name(&mut host, name, private);
                assert_eq!(rust, oracle, "dup {i} of {what}");
            }
            Call::Exists(name) => {
                let c_name = CString::new(*name).expect("no NUL");
                // SAFETY: `c_name` outlives the call.
                let oracle = unsafe { oracle_context_runtime_exists(c_name.as_ptr()) };
                let rust = name_exists(&mut host, TABLE, Some(*name));
                assert_eq!(rust, oracle, "exists {i} of {what}");
            }
            Call::Dedup(name) => {
                let c_name = CString::new(*name).expect("no NUL");
                // SAFETY: `c_name` outlives the call.
                let raw = unsafe { oracle_context_runtime_deduplicate(c_name.as_ptr()) };
                let oracle = take(raw);
                let rust = deduplicate_name(&mut host, TABLE, Some(*name));
                assert_eq!(rust, oracle, "dedup {i} of {what}");
            }
        }
        // SAFETY: the fixture stays armed until `_disarm` drops.
        let oracle_counter = unsafe { oracle_context_runtime_counter() };
        assert_eq!(host.counter, oracle_counter, "counter {i} of {what}");
    }

    // SAFETY: the fixture stays armed until `_disarm` drops; the trace is
    // NUL-terminated.
    let oracle_trace = unsafe { CStr::from_ptr(oracle_context_runtime_trace()) }.to_bytes();
    assert_eq!(host.trace.as_slice(), oracle_trace, "trace of {what}");
}

#[test]
fn parity_every_scenario() {
    for scenario in SCENARIOS {
        check_scenario(scenario);
    }
}
