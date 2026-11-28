//! Tier 3: the original C `obs_source_default_render()` and the Rust
//! export, on a noise-filled real-header source and core
//! (oracle/source_default_render.c). Both reach the same recording
//! stand-ins for the technique lookup, the technique and pass begins and
//! ends, and the source's render; the Rust side reaches them through the
//! production adapters, which read the real fields. Compares every call in
//! order with its arguments and every byte of the source and the core, over
//! a grid of every input and a proptest; and rejects mutants. The field
//! reads are not traced (they change nothing), so their order is checked by
//! Tier 1 alone. No intentional differences.
use core::ffi::c_void;
use obs_source::default_render::DefaultRender;
use obs_source::ffi::source_default_render::{Libobs, Source, obs_source_default_render};
use proptest::prelude::*;

const EVENTS: usize = 24;
const NULL: i64 = 0xfe;

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
struct Case {
    data: bool,
    effect: bool,
    technique: bool,
    noise: u8,
    passes: u64,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Outcome {
    events: u32,
    trace: [[i64; 4]; EVENTS],
    untouched: bool,
}

impl Default for Outcome {
    fn default() -> Self {
        Self {
            events: 0,
            trace: [[0; 4]; EVENTS],
            untouched: false,
        }
    }
}

impl Outcome {
    /// The calls as kind and arguments, in order: "G1d B1 b1.0 R11 e1 E1"
    /// (`-` is NULL; `d` a lookup of "Draw").
    fn calls(&self) -> String {
        let arg = |v: i64| {
            if v == NULL {
                "-".to_owned()
            } else {
                v.to_string()
            }
        };
        self.trace
            .iter()
            .take(usize::try_from(self.events).unwrap())
            .map(|e| {
                let kind = char::from(u8::try_from(e[0]).unwrap());
                match kind {
                    'G' => format!("G{}{}", arg(e[1]), if e[2] == 1 { "d" } else { "?" }),
                    'b' => format!("b{}.{}", arg(e[1]), e[2]),
                    'R' => format!("R{}{}", arg(e[1]), arg(e[2])),
                    _ => format!("{kind}{}", arg(e[1])),
                }
            })
            .collect::<Vec<_>>()
            .join(" ")
    }
}

type RenderFn = unsafe extern "C" fn(*mut c_void);

unsafe extern "C" {
    fn oracle_source_default_render_original() -> RenderFn;
    fn oracle_source_default_render_run(
        render: RenderFn,
        case: *const Case,
        out: *mut Outcome,
    ) -> bool;
}

/// Runs one side; panics when the oracle could not build the fixture or an
/// adapter does not reach its field.
fn run(render: RenderFn, case: &Case) -> Outcome {
    let mut out = Outcome::default();
    // SAFETY: the case and the outcome are valid for the call; the oracle
    // hands `render` its own fixture source.
    let valid = unsafe { oracle_source_default_render_run(render, case, &mut out) };
    assert!(valid, "the oracle fixture or an adapter failed: {case:?}");
    out
}

/// The original's outcome, when `render` agrees with it.
fn check_with(render: RenderFn, case: &Case) -> Option<Outcome> {
    // SAFETY: returns the oracle's original function.
    let original = run(unsafe { oracle_source_default_render_original() }, case);
    let ported = run(render, case);
    (ported == original).then_some(original)
}

fn check(case: &Case) -> Outcome {
    check_with(obs_source_default_render, case)
        .unwrap_or_else(|| panic!("the Rust export disagrees with the original C: {case:?}"))
}

/// A source with data, the default effect with a one-pass "Draw".
fn base() -> Case {
    Case {
        data: true,
        effect: true,
        technique: true,
        noise: 0xa5,
        passes: 1,
    }
}

// --- mutants ------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq)]
enum Change {
    NoDataCheck,
    NoEndWithoutPasses,
    OnePassOnly,
    EndPassAfterLoop,
    PassFromOne,
}

fn mutant(change: Change, source: *mut c_void) {
    let mut d = Libobs;
    // Rebuild the core's steps with one change, through the real adapters.
    let source = Source::from_raw(core::ptr::NonNull::new(source).unwrap());
    if change != Change::NoDataCheck && !d.has_data(source) {
        return;
    }
    let effect = d.default_effect();
    let tech = d.draw_technique(effect);
    let mut passes = d.technique_begin(tech);
    if change == Change::NoEndWithoutPasses && passes == 0 {
        return;
    }
    if change == Change::OnePassOnly {
        passes = passes.min(1);
    }
    for pass in 0..passes {
        let index = if change == Change::PassFromOne {
            pass + 1
        } else {
            pass
        };
        d.begin_pass(tech, index);
        d.source_render(source, effect);
        if change != Change::EndPassAfterLoop {
            d.end_pass(tech);
        }
    }
    if change == Change::EndPassAfterLoop && passes > 0 {
        d.end_pass(tech);
    }
    d.technique_end(tech);
}

macro_rules! mutant {
    ($name:ident, $change:expr) => {
        unsafe extern "C" fn $name(source: *mut c_void) {
            mutant($change, source);
        }
    };
}

mutant!(m_no_data_check, Change::NoDataCheck);
mutant!(m_no_end, Change::NoEndWithoutPasses);
mutant!(m_one_pass, Change::OnePassOnly);
mutant!(m_end_pass_after, Change::EndPassAfterLoop);
mutant!(m_pass_from_one, Change::PassFromOne);

// --- cases --------------------------------------------------------------

fn pinned() {
    // One pass: the "Draw" lookup on the default effect, begin, the pass
    // with the source drawn with the effect, end.
    let out = check(&base());
    assert_eq!(out.calls(), "G1d B1 b1.0 R11 e1 E1");
    assert!(out.untouched);

    // No data: nothing at all.
    let mut c = base();
    c.data = false;
    assert_eq!(check(&c).calls(), "");

    // Zero passes still begin and end.
    let mut c = base();
    c.passes = 0;
    assert_eq!(check(&c).calls(), "G1d B1 E1");

    // Three passes, each in turn.
    let mut c = base();
    c.passes = 3;
    assert_eq!(
        check(&c).calls(),
        "G1d B1 b1.0 R11 e1 b1.1 R11 e1 b1.2 R11 e1 E1"
    );

    // No default effect and no technique: NULL passed through.
    let mut c = base();
    c.effect = false;
    c.technique = false;
    c.passes = 0;
    assert_eq!(check(&c).calls(), "G-d B- E-");
}

fn grid() -> Vec<Case> {
    let mut cases = Vec::new();
    for data in [false, true] {
        for effect in [false, true] {
            for technique in [false, true] {
                for passes in 0..=5 {
                    for noise in [0x00, 0xa5, 0xff] {
                        cases.push(Case {
                            data,
                            effect,
                            technique,
                            noise,
                            passes,
                        });
                    }
                }
            }
        }
    }
    cases
}

fn grid_and_mutants() {
    let cases = grid();
    for c in &cases {
        assert!(check(c).untouched);
    }
    let mutants: [(&str, RenderFn); 5] = [
        ("no data check", m_no_data_check),
        ("no end without passes", m_no_end),
        ("one pass only", m_one_pass),
        ("pass end after the loop", m_end_pass_after),
        ("passes counted from one", m_pass_from_one),
    ];
    for (name, render) in mutants {
        assert!(
            cases.iter().any(|c| check_with(render, c).is_none()),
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
                any::<bool>(),
                any::<bool>(),
                any::<bool>(),
                any::<u8>(),
                0u64..8,
            ),
            |(data, effect, technique, noise, passes)| {
                let c = Case {
                    data,
                    effect,
                    technique,
                    noise,
                    passes,
                };
                prop_assert!(check(&c).untouched);
                Ok(())
            },
        )
        .unwrap();
}

#[test]
fn default_render_matches_c() {
    pinned();
    grid_and_mutants();
    random_cases();
}
