//! Tier 3: the original C registry teardown
//! (rust/obs-c-oracle/oracle/hotkeys_free.c) against the Rust port, on the
//! same stand-in core through the production field adapter. No intentional
//! differences.
use obs_hotkey::ffi::hotkeys_free as ffi;
use proptest::prelude::*;

const MAX: usize = 8;
const TRACE: usize = 256;

#[repr(C)]
#[derive(Clone, Copy, Default, Debug)]
struct Script {
    hotkey_count: usize,
    hotkeys: [usize; MAX],
    names: [bool; MAX],
    descriptions: [bool; MAX],
    pair_count: usize,
    pairs: [usize; MAX],
    binding_count: usize,
    translation_count: usize,
    translations: [usize; MAX],
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Outcome {
    trace_len: usize,
    trace: [usize; TRACE],
    hotkeys_left: bool,
    pairs_left: bool,
    binding_num: usize,
    binding_array: bool,
    translations_left: usize,
}

impl Default for Outcome {
    fn default() -> Self {
        Self {
            trace_len: 0,
            trace: [0; TRACE],
            hotkeys_left: false,
            pairs_left: false,
            binding_num: 0,
            binding_array: false,
            translations_left: 0,
        }
    }
}

unsafe extern "C" {
    fn oracle_hotkeys_free_begin(script: *const Script, out: *mut Outcome);
    fn oracle_hotkeys_free_end();
    fn oracle_obs_hotkeys_free();
}

/// Run the teardown `times` times on one world.
fn run(script: &Script, times: usize, original: bool) -> Outcome {
    let mut out = Outcome::default();
    // SAFETY: begin builds a thread-local world from a bounded script; every
    // call below runs on this thread before end frees it.
    unsafe {
        oracle_hotkeys_free_begin(script, &mut out);
        for _ in 0..times {
            if original {
                oracle_obs_hotkeys_free();
            } else {
                ffi::hotkeys_free();
            }
        }
        oracle_hotkeys_free_end();
    }
    out
}

fn compare(script: &Script, times: usize) {
    let expected = run(script, times, true);
    assert_eq!(run(script, times, false), expected, "{script:?}");
}

/// (id, has name, has description) per hotkey.
fn script(
    hotkeys: &[(usize, bool, bool)],
    pairs: &[usize],
    bindings: usize,
    translations: &[usize],
) -> Script {
    let mut s = Script {
        hotkey_count: hotkeys.len(),
        pair_count: pairs.len(),
        binding_count: bindings,
        translation_count: translations.len(),
        ..Script::default()
    };
    for (i, &(id, name, description)) in hotkeys.iter().enumerate() {
        s.hotkeys[i] = id;
        s.names[i] = name;
        s.descriptions[i] = description;
    }
    s.pairs[..pairs.len()].copy_from_slice(pairs);
    s.translations[..translations.len()].copy_from_slice(translations);
    s
}

#[test]
fn hotkeys_free_matches_c_on_the_characterized_registries() {
    let cases = [
        script(
            &[(0, true, true), (1, true, true), (2, true, true)],
            &[0],
            2,
            &[1, 2, 3],
        ),
        script(&[], &[], 0, &[]),
        script(&[(5, false, false)], &[], 0, &[]),
        script(&[], &[3, 1, 2], 1, &[0]),
        script(&[(7, true, false), (2, false, true)], &[4], 3, &[200, 0]),
    ];
    for case in &cases {
        compare(case, 1);
        compare(case, 2);
    }
}

#[test]
fn hotkeys_free_reports_what_c_does() {
    let out = run(
        &script(&[(4, true, true), (6, true, false)], &[9], 1, &[3]),
        1,
        false,
    );
    // Each hotkey: name, description (a NULL one too), registerer, the
    // hotkey; then the pair; then the translation. Removing the last entry of
    // a hash frees its bucket array and table (uthash_free is bfree), the
    // `other` pairs. The bindings go through da_free, seen in what is left.
    let none = usize::MAX;
    let table = [7, 0, 7, 0];
    let expected: Vec<usize> = [
        &[1, 4, 2, 4, 3, 4, 4, 4][..],
        &table,
        &[1, 6, 7, none, 3, 6, 4, 6],
        &table,
        &[5, 9, 6, 3],
    ]
    .concat();
    assert_eq!(&out.trace[..out.trace_len], &expected[..]);
    assert!(!out.hotkeys_left);
    assert!(!out.pairs_left);
    assert_eq!((out.binding_num, out.binding_array), (0, false));
    assert_eq!(out.translations_left, 0);
}

fn arb_script() -> impl Strategy<Value = Script> {
    (
        prop::collection::btree_map(0usize..64, (any::<bool>(), any::<bool>()), 0..MAX),
        prop::collection::btree_set(0usize..64, 0..MAX),
        0usize..4,
        prop::collection::vec(0usize..256, 0..MAX),
        any::<u64>(),
    )
        .prop_map(|(hotkeys, pairs, bindings, translations, seed)| {
            // Shuffle insertion order so hash order is not id order.
            let mut hotkeys: Vec<_> = hotkeys.into_iter().map(|(id, (n, d))| (id, n, d)).collect();
            let mut pairs: Vec<_> = pairs.into_iter().collect();
            let rotate = |len: usize| if len == 0 { 0 } else { (seed as usize) % len };
            let h = rotate(hotkeys.len());
            hotkeys.rotate_left(h);
            let p = rotate(pairs.len());
            pairs.rotate_left(p);
            script(&hotkeys, &pairs, bindings, &translations)
        })
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 256, ..ProptestConfig::default() })]

    #[test]
    fn hotkeys_free_matches_c(script in arb_script(), times in 1usize..3) {
        compare(&script, times);
    }
}
