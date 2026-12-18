//! Tier 3: the verbatim C `scene_save()` and `scene_save_item()` against the
//! Rust exports `obs_scene_save()` and `obs_scene_save_item()`, on the same
//! real-layout scenes, sources and items (plain items, a group, the group's
//! scene and a group nested in it) and through the production adapter and
//! the same recording stand-ins for every `obs_data_*` call, the source's
//! name and uuid, the transition objects, the ungrouped transform, the
//! coordinate conversions, the locks and the stored size. The call logs
//! (each call with its object, its key's hash and its value, in order; then
//! every data object's and array's reference count) are compared field by
//! field. No intentional differences.
use core::ffi::c_void;
use obs_scene::ffi::scene_save::{obs_scene_save, obs_scene_save_item};
use proptest::prelude::*;

type SceneFn = unsafe extern "C" fn(*mut c_void, *mut c_void);
type ItemFn = unsafe extern "C" fn(*mut c_void, *mut c_void, *mut c_void);

const ITEMS: usize = 7;

/// `struct ss_script` of `oracle/scene_save.c`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
struct Script {
    entry: u32,
    target: u32,
    count: u32,
    group_at: i32,
    children: u32,
    nested: bool,
    custom_size: bool,
    absolute: u32,
    visible: u32,
    locked: u32,
    crop_to_bounds: u32,
    null_name: u32,
    align: [i32; ITEMS],
    bounds_type: [i32; ITEMS],
    bounds_align: [i32; ITEMS],
    scale_filter: [i32; ITEMS],
    blend_method: [i32; ITEMS],
    blend_type: [i32; ITEMS],
    crop: [[i32; 4]; ITEMS],
    pos: [[f32; 2]; ITEMS],
    scale: [[f32; 2]; ITEMS],
    bounds: [[f32; 2]; ITEMS],
    scale_ref: [[f32; 2]; ITEMS],
    rot: [f32; ITEMS],
    cx: u32,
    cy: u32,
    id: [i64; ITEMS],
    id_counter: i64,
}

unsafe extern "C" {
    fn oracle_scene_save_probe(scene: SceneFn, item: ItemFn, script: *const Script) -> u32;
    fn oracle_scene_save_mutants() -> u32;
    fn oracle_scene_save_mutant_probe(index: u32, script: *const Script) -> u32;
}

fn probe(script: &Script) -> u32 {
    // SAFETY: the oracle owns the real-layout scenes, sources and items and
    // the stand-in data objects it passes, all live and linked for the
    // call; the stand-ins touch only them.
    unsafe { oracle_scene_save_probe(obs_scene_save, obs_scene_save_item, script) }
}

/// Every field away from its default and different per item.
fn base() -> Script {
    let mut s = Script {
        count: 2,
        group_at: 1,
        children: 2,
        visible: 0b101_0101,
        locked: 0b010_0110,
        crop_to_bounds: 0b100_1001,
        cx: 1280,
        cy: 720,
        id_counter: 42,
        ..Script::default()
    };
    for i in 0..ITEMS {
        let f = i as f32;
        let n = i as i32;
        s.align[i] = n * 3 % 11;
        s.bounds_type[i] = n % 7;
        s.bounds_align[i] = (n * 5) % 9;
        s.scale_filter[i] = n % 6;
        s.blend_method[i] = n % 2;
        s.blend_type[i] = n % 7;
        s.crop[i] = [n, n + 1, 2 * n, 3 * n + 1];
        s.pos[i] = [10.25 * f - 3.0, 7.5 - 2.125 * f];
        s.scale[i] = [1.0 + 0.5 * f, 2.0 - 0.25 * f];
        s.bounds[i] = [0.125 * f, 0.75 + f];
        s.scale_ref[i] = [1920.0 - 10.0 * f, 1080.0 + f];
        s.rot[i] = 15.0 * f - 30.0;
        s.id[i] = 100 + i as i64;
    }
    s
}

/// Every entry; 0 to 3 plain items with the group at each place or none;
/// 0 to 2 children, a nested group or not; relative, absolute or mixed
/// coordinates; a custom size or not; a NULL name or not.
fn grid() -> impl Iterator<Item = Script> {
    (0..4u32).flat_map(|entry| {
        (0..4u32).flat_map(move |count| {
            (-1..=count as i32).flat_map(move |group_at| {
                (0..3u32).flat_map(move |children| {
                    [false, true].into_iter().flat_map(move |nested| {
                        [0u32, 0x7f, 0b011_0101]
                            .into_iter()
                            .flat_map(move |absolute| {
                                [false, true].into_iter().flat_map(move |custom_size| {
                                    [0u32, 0b001_0001].into_iter().filter_map(move |null_name| {
                                        // A nested group needs the second child.
                                        if nested && children < 2 {
                                            return None;
                                        }
                                        let target = match entry {
                                            1 => count.min(3) % 4,
                                            2 => 4 + children.saturating_sub(1),
                                            _ => 0,
                                        };
                                        Some(Script {
                                            entry,
                                            target,
                                            count,
                                            group_at,
                                            children,
                                            nested,
                                            absolute,
                                            custom_size,
                                            null_name,
                                            ..base()
                                        })
                                    })
                                })
                            })
                    })
                })
            })
        })
    })
}

#[test]
fn every_call_matches_c() {
    let mut cases = 0;
    for script in grid() {
        assert_eq!(probe(&script), 0, "{script:?}");
        cases += 1;
    }
    assert_eq!(cases, 2688);
}

/// Each planted mutant of the original differs from it on some call of the
/// grid.
#[test]
fn planted_mutants_are_caught() {
    // SAFETY: reads a constant.
    let count = unsafe { oracle_scene_save_mutants() };
    assert_eq!(count, 14);
    for index in 0..count {
        assert!(
            grid().any(|script| {
                // SAFETY: as in `probe`; the index is in range.
                let result = unsafe { oracle_scene_save_mutant_probe(index, &script) };
                result & 1 != 0
            }),
            "mutant {index} survived"
        );
    }
}

/// Reads a script's fields from random words (one strategy, so the value
/// tree stays shallow): any bit pattern for the floats (NaN and the
/// infinities included), any value for the integers, and the shape in range.
struct Words<'a>(core::slice::Iter<'a, u32>);

impl Words<'_> {
    fn word(&mut self) -> u32 {
        self.0.next().copied().unwrap_or(0)
    }

    fn int(&mut self) -> i32 {
        i32::from_ne_bytes(self.word().to_ne_bytes())
    }

    fn float(&mut self) -> f32 {
        f32::from_bits(self.word())
    }

    fn pair(&mut self) -> [f32; 2] {
        [self.float(), self.float()]
    }

    fn below(&mut self, n: u32) -> u32 {
        self.word() % n
    }
}

/// Words a script takes.
const WORDS: usize = 16 + ITEMS * 25;

fn from_words(words: &[u32]) -> Script {
    let mut w = Words(words.iter());
    let mut s = Script {
        entry: w.below(4),
        target: w.below(7),
        count: w.below(4),
        group_at: i32::try_from(w.below(5)).unwrap() - 1,
        children: w.below(3),
        nested: w.below(2) == 1,
        custom_size: w.below(2) == 1,
        absolute: w.word(),
        visible: w.word(),
        locked: w.word(),
        crop_to_bounds: w.word(),
        null_name: w.word(),
        cx: w.word(),
        cy: w.word(),
        id_counter: i64::from(w.int()) << 32 | i64::from(w.word()),
        ..Script::default()
    };
    s.nested &= s.children == 2;
    for i in 0..ITEMS {
        s.align[i] = w.int();
        s.bounds_type[i] = w.int();
        s.bounds_align[i] = w.int();
        s.scale_filter[i] = i32::try_from(w.below(9)).unwrap() - 1;
        s.blend_method[i] = i32::try_from(w.below(4)).unwrap() - 1;
        s.blend_type[i] = i32::try_from(w.below(10)).unwrap() - 1;
        s.crop[i] = [w.int(), w.int(), w.int(), w.int()];
        s.pos[i] = w.pair();
        s.scale[i] = w.pair();
        s.bounds[i] = w.pair();
        s.scale_ref[i] = w.pair();
        s.rot[i] = w.float();
        s.id[i] = i64::from(w.int()) << 32 | i64::from(w.word());
    }
    s
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(obs_c_oracle::parity::cases(256)))]

    #[test]
    fn random_scenes_match_c(words in prop::collection::vec(any::<u32>(), WORDS)) {
        let script = from_words(&words);
        prop_assert_eq!(probe(&script), 0, "{:?}", script);
    }
}
