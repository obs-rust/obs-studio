//! Tier 3: the original C `render_filter_bypass()` and `render_filter_tex()`
//! (behind their hidden wrappers) and the Rust exports
//! (oracle/source_filter_draw.c). Both reach the same recording stand-ins
//! for every graphics call and the target's render; the Rust side reaches
//! them through the production adapters. Compares every call in order with
//! its arguments and framebuffer sRGB after, over a grid of every input and
//! a proptest; and rejects mutants. No intentional differences.
use core::ffi::{c_char, c_void};
use obs_source::ffi::source_filter_draw::{
    Effect, Libobs, Name, Source, Texture, obs_source_process_filter_end_render_bypass,
    obs_source_process_filter_end_render_tex,
};
use obs_source::filter_draw::FilterDraw;
use proptest::prelude::*;

const EVENTS: usize = 40;
const NULL: i64 = 0xfe;

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
struct Case {
    tex: bool,
    target: bool,
    texture: bool,
    effect: bool,
    technique: bool,
    image: bool,
    linear: bool,
    framebuffer: bool,
    name: u8,
    width: u32,
    height: u32,
    passes: u64,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Outcome {
    events: u32,
    trace: [[i64; 5]; EVENTS],
    framebuffer: bool,
}

impl Default for Outcome {
    fn default() -> Self {
        Self {
            events: 0,
            trace: [[0; 5]; EVENTS],
            framebuffer: false,
        }
    }
}

impl Outcome {
    /// The calls as kind and arguments, in order (`-` is NULL; `G` shows
    /// the name index, `P` `i` for an "image" lookup; `D` the texture, flip,
    /// width and height).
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
                    'G' => format!("G{}n{}", arg(e[1]), e[2]),
                    'P' => format!("P{}{}", arg(e[1]), if e[2] == 1 { "i" } else { "?" }),
                    'L' | 'F' => kind.to_string(),
                    'f' => format!("f{}", e[1]),
                    'S' | 's' => format!("{kind}{}{}", arg(e[1]), arg(e[2])),
                    'b' => format!("b{}.{}", arg(e[1]), e[2]),
                    'D' => format!("D{}.{}.{}x{}", arg(e[1]), e[2], e[3], e[4]),
                    _ => format!("{kind}{}", arg(e[1])),
                }
            })
            .collect::<Vec<_>>()
            .join(" ")
    }
}

type BypassFn = unsafe extern "C" fn(*mut c_void, *mut c_void, *const c_char);
type TexFn = unsafe extern "C" fn(*mut c_void, *mut c_void, u32, u32, *const c_char);

unsafe extern "C" {
    fn oracle_source_filter_draw_bypass_original() -> BypassFn;
    fn oracle_source_filter_draw_tex_original() -> TexFn;
    fn oracle_source_filter_draw_run(
        bypass: BypassFn,
        tex: TexFn,
        case: *const Case,
        out: *mut Outcome,
    ) -> bool;
}

/// Runs one side; panics when the oracle could not build the fixture.
fn run(bypass: BypassFn, tex: TexFn, case: &Case) -> Outcome {
    let mut out = Outcome::default();
    // SAFETY: the case and the outcome are valid for the call; the oracle
    // hands the draws its own fixture pointers.
    let valid = unsafe { oracle_source_filter_draw_run(bypass, tex, case, &mut out) };
    assert!(valid, "the oracle fixture failed: {case:?}");
    out
}

/// The original's outcome, when the given draws agree with it.
fn check_with(bypass: BypassFn, tex: TexFn, case: &Case) -> Option<Outcome> {
    // SAFETY: return the oracle's original functions.
    let original = run(
        unsafe { oracle_source_filter_draw_bypass_original() },
        unsafe { oracle_source_filter_draw_tex_original() },
        case,
    );
    let ported = run(bypass, tex, case);
    (ported == original).then_some(original)
}

fn check(case: &Case) -> Outcome {
    check_with(
        obs_source_process_filter_end_render_bypass,
        obs_source_process_filter_end_render_tex,
        case,
    )
    .unwrap_or_else(|| panic!("the Rust exports disagree with the original C: {case:?}"))
}

/// A one-pass "Draw" technique of an effect with an "image", linear sRGB
/// and framebuffer sRGB off.
fn base(tex: bool) -> Case {
    Case {
        tex,
        target: true,
        texture: true,
        effect: true,
        technique: true,
        image: true,
        linear: false,
        framebuffer: false,
        name: 1,
        width: 64,
        height: 32,
        passes: 1,
    }
}

// --- mutants ------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq)]
enum Change {
    None,
    NoEndWithoutPasses,
    OnePassOnly,
    PassFromOne,
    BypassRenderAfterEndPass,
    PlainSetterOnly,
    NoRestore,
    RestoreToLinear,
    FramebufferBeforeLinear,
    SwappedSize,
    FlipOne,
    EndBeforeRestoreSwapped,
}

fn passes_for(change: Change, d: &mut Libobs, tech: <Libobs as FilterDraw>::Technique) -> usize {
    let passes = d.technique_begin(tech);
    if change == Change::OnePassOnly {
        passes.min(1)
    } else {
        passes
    }
}

fn mutant_bypass(change: Change, target: *mut c_void, effect: *mut c_void, name: *const c_char) {
    let mut d = Libobs;
    let target = Source::from_raw(target);
    let tech = d.technique(Effect::from_raw(effect), Name::from_raw(name));
    let passes = passes_for(change, &mut d, tech);
    if change == Change::NoEndWithoutPasses && passes == 0 {
        return;
    }
    for pass in 0..passes {
        let index = if change == Change::PassFromOne {
            pass + 1
        } else {
            pass
        };
        d.begin_pass(tech, index);
        if change == Change::BypassRenderAfterEndPass {
            d.end_pass(tech);
            d.video_render(target);
        } else {
            d.video_render(target);
            d.end_pass(tech);
        }
    }
    d.technique_end(tech);
}

fn mutant_tex(
    change: Change,
    tex: *mut c_void,
    effect: *mut c_void,
    width: u32,
    height: u32,
    name: *const c_char,
) {
    let mut d = Libobs;
    let tex = Texture::from_raw(tex);
    let effect = Effect::from_raw(effect);
    let tech = d.technique(effect, Name::from_raw(name));
    let image = d.image_param(effect);
    let (linear, previous) = if change == Change::FramebufferBeforeLinear {
        let previous = d.framebuffer_srgb_enabled();
        (d.linear_srgb(), previous)
    } else {
        let linear = d.linear_srgb();
        (linear, d.framebuffer_srgb_enabled())
    };
    d.enable_framebuffer_srgb(linear);
    if linear && change != Change::PlainSetterOnly {
        d.set_texture_srgb(image, tex);
    } else {
        d.set_texture(image, tex);
    }
    let passes = passes_for(change, &mut d, tech);
    if change == Change::NoEndWithoutPasses && passes == 0 {
        d.enable_framebuffer_srgb(previous);
        return;
    }
    let (w, h) = if change == Change::SwappedSize {
        (height, width)
    } else {
        (width, height)
    };
    let flip = u32::from(change == Change::FlipOne);
    for pass in 0..passes {
        let index = if change == Change::PassFromOne {
            pass + 1
        } else {
            pass
        };
        d.begin_pass(tech, index);
        d.draw_sprite(tex, flip, w, h);
        d.end_pass(tech);
    }
    if change == Change::EndBeforeRestoreSwapped {
        d.enable_framebuffer_srgb(previous);
        d.technique_end(tech);
        return;
    }
    d.technique_end(tech);
    match change {
        Change::NoRestore => {}
        Change::RestoreToLinear => d.enable_framebuffer_srgb(linear),
        _ => d.enable_framebuffer_srgb(previous),
    }
}

macro_rules! mutant {
    ($bypass:ident, $tex:ident, $change:expr) => {
        unsafe extern "C" fn $bypass(t: *mut c_void, e: *mut c_void, n: *const c_char) {
            mutant_bypass($change, t, e, n);
        }
        unsafe extern "C" fn $tex(
            t: *mut c_void,
            e: *mut c_void,
            w: u32,
            h: u32,
            n: *const c_char,
        ) {
            mutant_tex($change, t, e, w, h, n);
        }
    };
}

mutant!(b_none, t_none, Change::None);
mutant!(b_no_end, t_no_end, Change::NoEndWithoutPasses);
mutant!(b_one_pass, t_one_pass, Change::OnePassOnly);
mutant!(b_from_one, t_from_one, Change::PassFromOne);
mutant!(
    b_render_after,
    t_render_after,
    Change::BypassRenderAfterEndPass
);
mutant!(b_plain, t_plain, Change::PlainSetterOnly);
mutant!(b_no_restore, t_no_restore, Change::NoRestore);
mutant!(b_restore_linear, t_restore_linear, Change::RestoreToLinear);
mutant!(b_fb_first, t_fb_first, Change::FramebufferBeforeLinear);
mutant!(b_swapped, t_swapped, Change::SwappedSize);
mutant!(b_flip, t_flip, Change::FlipOne);
mutant!(b_end_after, t_end_after, Change::EndBeforeRestoreSwapped);

// --- cases --------------------------------------------------------------

fn pinned() {
    // Bypass, one pass: the lookup by name, begin, the target rendered in
    // the pass, end.
    assert_eq!(check(&base(false)).calls(), "G1n1 B1 b1.0 R1 e1 E1");

    // Bypass, three passes, an unknown technique and a NULL effect.
    let mut c = base(false);
    c.passes = 3;
    c.name = 2;
    assert_eq!(
        check(&c).calls(),
        "G1n2 B1 b1.0 R1 e1 b1.1 R1 e1 b1.2 R1 e1 E1"
    );
    let mut c = base(false);
    c.effect = false;
    c.technique = false;
    c.passes = 0;
    assert_eq!(check(&c).calls(), "G-n1 B- E-");

    // Texture, one pass, linear off: the plain setter, framebuffer sRGB
    // off for the draw and put back off.
    let out = check(&base(true));
    assert_eq!(
        out.calls(),
        "G1n1 P1i L F f0 s11 B1 b1.0 D1.0.64x32 e1 E1 f0"
    );
    assert!(!out.framebuffer);

    // Linear on with framebuffer sRGB off before: the sRGB setter, on for
    // the draw, off again after.
    let mut c = base(true);
    c.linear = true;
    let out = check(&c);
    assert_eq!(
        out.calls(),
        "G1n1 P1i L F f1 S11 B1 b1.0 D1.0.64x32 e1 E1 f0"
    );
    assert!(!out.framebuffer);

    // Linear off with framebuffer sRGB on before: off for the draw, back on.
    let mut c = base(true);
    c.framebuffer = true;
    let out = check(&c);
    assert_eq!(
        out.calls(),
        "G1n1 P1i L F f0 s11 B1 b1.0 D1.0.64x32 e1 E1 f1"
    );
    assert!(out.framebuffer);

    // No technique and no image: NULLs handed on, no sprite.
    let mut c = base(true);
    c.technique = false;
    c.image = false;
    c.passes = 0;
    assert_eq!(check(&c).calls(), "G1n1 P1i L F f0 s-1 B- E- f0");
}

fn grid() -> Vec<Case> {
    let mut cases = Vec::new();
    for tex in [false, true] {
        for present in [false, true] {
            for effect in [false, true] {
                for technique in [false, true] {
                    for image in [false, true] {
                        for linear in [false, true] {
                            for framebuffer in [false, true] {
                                for name in 0..4 {
                                    for passes in [0, 1, 2, 3] {
                                        for (width, height) in [(0, 0), (64, 32), (u32::MAX, 1)] {
                                            if !tex && (image || linear || framebuffer) {
                                                // The bypass reads none of these.
                                                continue;
                                            }
                                            cases.push(Case {
                                                tex,
                                                target: present,
                                                texture: present,
                                                effect,
                                                technique,
                                                image,
                                                linear,
                                                framebuffer,
                                                name,
                                                width,
                                                height,
                                                passes,
                                            });
                                        }
                                    }
                                }
                            }
                        }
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
        check(c);
    }
    // The harness's own rebuild of the core agrees: the mutants below differ
    // from the C by their one change only.
    assert!(
        cases
            .iter()
            .all(|c| check_with(b_none, t_none, c).is_some()),
        "the unchanged rebuild disagreed with the original C"
    );
    let mutants: [(&str, BypassFn, TexFn); 11] = [
        ("no end without passes", b_no_end, t_no_end),
        ("one pass only", b_one_pass, t_one_pass),
        ("passes counted from one", b_from_one, t_from_one),
        ("render after the pass end", b_render_after, t_render_after),
        ("plain setter for linear", b_plain, t_plain),
        ("framebuffer not restored", b_no_restore, t_no_restore),
        (
            "framebuffer restored to linear",
            b_restore_linear,
            t_restore_linear,
        ),
        ("framebuffer read before linear", b_fb_first, t_fb_first),
        ("width and height swapped", b_swapped, t_swapped),
        ("sprite flipped", b_flip, t_flip),
        ("restore before the technique end", b_end_after, t_end_after),
    ];
    for (name, bypass, tex) in mutants {
        assert!(
            cases.iter().any(|c| check_with(bypass, tex, c).is_none()),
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
                any::<[bool; 8]>(),
                0u8..4,
                any::<u32>(),
                any::<u32>(),
                0u64..8,
            ),
            |(b, name, width, height, passes)| {
                let c = Case {
                    tex: b[0],
                    target: b[1],
                    texture: b[2],
                    effect: b[3],
                    technique: b[4],
                    image: b[5],
                    linear: b[6],
                    framebuffer: b[7],
                    name,
                    width,
                    height,
                    passes,
                };
                let out = check(&c);
                prop_assert!(!c.tex || out.framebuffer == c.framebuffer);
                Ok(())
            },
        )
        .unwrap();
}

#[test]
fn filter_draw_matches_c() {
    pinned();
    grid_and_mutants();
    random_cases();
}
