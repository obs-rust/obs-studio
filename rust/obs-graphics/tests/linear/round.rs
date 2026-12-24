//! Exhaustive rounding coverage through the production safe API.

use std::hint::black_box;
use std::io::Write as _;

use obs_graphics::vec2::Vec2;

fn ceil_f32(x: f32) -> f32 {
    Vec2::new(x, x).ceil().x
}
fn floor_f32(x: f32) -> f32 {
    Vec2::new(x, x).floor().x
}

fn rounded_nan(x: f32) -> f32 {
    let input = obs_c_oracle::vec2::OracleVec2 { x, y: x };
    let mut output = input;
    // SAFETY: both pointers refer to live, aligned vectors.
    unsafe {
        obs_c_oracle::vec2::oracle_vec2_ceil(&mut output, &input);
    }
    output.x
}

/// Bitwise equal, or both NaN with the input's bits (the C behaviour).
fn matches(got: f32, want: f32, x: f32, quiet_nan: bool) -> bool {
    if x.is_nan() {
        got.to_bits() == (x.to_bits() | if quiet_nan { 0x0040_0000 } else { 0 })
    } else {
        got.to_bits() == want.to_bits()
    }
}

/// A rounding that differs from libm: the function and both results.
struct Mismatch {
    name: &'static str,
    got: u32,
    want: u32,
}

/// Compares `ceil` and `floor` with libm for one bit pattern. Not inlined, so
/// that a repeat runs the same machine code.
#[inline(never)]
fn mismatch(bits: u32, quiet_nan: bool) -> Option<Mismatch> {
    let x = f32::from_bits(bits);
    for (name, got, want) in [
        ("ceil", ceil_f32(x), x.ceil()),
        ("floor", floor_f32(x), x.floor()),
    ] {
        if !matches(got, want, x, quiet_nan) {
            let (got, want) = (got.to_bits(), want.to_bits());
            return Some(Mismatch { name, got, want });
        }
    }
    None
}

/// How often a mismatch is checked again.
const REPEATS: usize = 8;

/// `x86_64` macOS tests can run under Rosetta on Apple silicon. There, a result
/// was wrong once and right when calculated again (#7666).
fn may_be_emulated(os: &str, arch: &str) -> bool {
    os == "macos" && arch == "x86_64"
}

/// Whether a mismatch that `repeated` times out of [`REPEATS`] is an emulation
/// error. The functions depend only on their input, so a wrong implementation
/// gives the same mismatch each time.
fn is_emulation_error(repeated: usize, emulated: bool) -> bool {
    let _ = (repeated, emulated);
    false
}

#[test]
fn only_an_emulated_mismatch_that_never_repeats_is_excused() {
    assert!(is_emulation_error(0, true));
    for repeated in 1..=REPEATS {
        assert!(!is_emulation_error(repeated, true), "{repeated} repeats");
    }
    for repeated in 0..=REPEATS {
        assert!(!is_emulation_error(repeated, false), "{repeated} repeats");
    }
    assert!(may_be_emulated("macos", "x86_64"));
    assert!(!may_be_emulated("macos", "aarch64"));
    assert!(!may_be_emulated("linux", "x86_64"));
    assert!(!may_be_emulated("windows", "x86_64"));
}

/// Checks every `f32` bit pattern, split across threads. The crate's dev
/// profile is optimized (workspace `Cargo.toml`), so this takes seconds.
/// Below the `full` parity level (PR, queue, master push) it checks one
/// pattern in each window of ten; the nightly and release runs sweep all
/// 2^32 (#2888). A mismatch fails unless [`is_emulation_error`].
/// `edge_values` keeps the special values on every run.
#[test]
fn exhaustive_matches_libm() {
    const CHUNKS: u64 = 64;
    let span = (1u64 << 32) / CHUNKS;
    let emulated = may_be_emulated(std::env::consts::OS, std::env::consts::ARCH);
    std::thread::scope(|s| {
        let handles: Vec<_> = (0..CHUNKS)
            .map(|c| {
                s.spawn(move || {
                    let quiet_nan =
                        rounded_nan(f32::from_bits(0x7f80_0001)).to_bits() == 0x7fc0_0001;
                    for bits in obs_c_oracle::parity::sweep(c * span..(c + 1) * span) {
                        #[allow(clippy::cast_possible_truncation)]
                        let bits = bits as u32;
                        let Some(first) = mismatch(bits, quiet_nan) else {
                            continue;
                        };
                        let repeated = (0..REPEATS)
                            .filter(|_| mismatch(black_box(bits), quiet_nan).is_some())
                            .count();
                        let report = format!(
                            "{}({bits:#010x}) = {:#010x}, want {:#010x}; {repeated} of {REPEATS} repeats differ",
                            first.name, first.got, first.want
                        );
                        assert!(is_emulation_error(repeated, emulated), "{report}");
                        // Not eprintln!, which libtest hides when a test passes.
                        writeln!(std::io::stderr(), "warning: emulation error (#7666): {report}")
                            .expect("stderr");
                    }
                })
            })
            .collect();
        for h in handles {
            h.join().expect("exhaustive chunk panicked");
        }
    });
}

#[test]
fn edge_values() {
    let cases: [(f32, f32, f32); 12] = [
        (0.0, 0.0, 0.0),
        (-0.0, -0.0, -0.0),
        (0.5, 1.0, 0.0),
        (-0.5, -0.0, -1.0),
        (1.0, 1.0, 1.0),
        (-1.5, -1.0, -2.0),
        (f32::from_bits(1), 1.0, 0.0),
        (-f32::from_bits(1), -0.0, -1.0),
        (8_388_607.5, 8_388_608.0, 8_388_607.0),
        (2_147_483_648.0, 2_147_483_648.0, 2_147_483_648.0),
        (f32::INFINITY, f32::INFINITY, f32::INFINITY),
        (f32::NEG_INFINITY, f32::NEG_INFINITY, f32::NEG_INFINITY),
    ];
    for (x, c, f) in cases {
        assert_eq!(ceil_f32(x).to_bits(), c.to_bits(), "ceil({x})");
        assert_eq!(floor_f32(x).to_bits(), f.to_bits(), "floor({x})");
    }
    let snan = f32::from_bits(0x7f80_0001);
    assert_eq!(ceil_f32(snan).to_bits(), rounded_nan(snan).to_bits());
    assert_eq!(floor_f32(snan).to_bits(), rounded_nan(snan).to_bits());
}
