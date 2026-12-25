//! Tier 3: the verbatim C `scene_load()` and `scene_load_item()` against the
//! Rust exports `obs_scene_load()` and `obs_scene_load_item()`, on the same
//! real-layout scene, sources and items and through the production adapter
//! and the same recording stand-ins for every `obs_data_*` call, the source
//! lookups and release, the scene's name, the "item_add" signal, the
//! warnings, the name compare, the item list, the stored size, the add, the
//! coordinate conversions, the visibility, lock and crop setters, the
//! transitions and the transform update. The call logs (each call with its
//! object, its key's hash and its value, in order; then every item's and the
//! scene's fields and every data object's, array's and source's reference
//! count) are compared field by field.
//!
//! Intentional difference (#7740): `obs_scene_add_internal()` gives the Rust
//! a reference to each new item, which it releases after the item is loaded.
//! The oracle counts it, and does not compare it.
use core::ffi::c_void;
use obs_scene::ffi::scene_load::{obs_scene_load, obs_scene_load_item};
use proptest::prelude::*;

type SceneFn = unsafe extern "C" fn(*mut c_void, *mut c_void);
type ItemFn = unsafe extern "C" fn(*mut c_void, *mut c_void);

const ENTRIES: usize = 4;

/// Some keys of `enum sl_key` of `oracle/scene_load.c`, one bit each
/// (`K_ALL` is all 25).
const K_NAME: u32 = 1 << 0;
const K_UUID: u32 = 1 << 1;
const K_BACKUP: u32 = 1 << 2;
const K_VISIBLE: u32 = 1 << 3;
const K_POS: u32 = 1 << 7;
const K_SCALE: u32 = 1 << 8;
const K_POS_REL: u32 = 1 << 9;
const K_SCALE_REL: u32 = 1 << 10;
const K_BOUNDS: u32 = 1 << 12;
const K_BOUNDS_REL: u32 = 1 << 13;
const K_CROP: u32 = 1 << 17;
const K_ID: u32 = 1 << 18;
const K_PRIVATE: u32 = 1 << 22;
const K_SHOW: u32 = 1 << 23;
const K_HIDE: u32 = 1 << 24;
const K_ALL: u32 = (1 << 25) - 1;

/// The sources: 0, 1 and 3 plain, 2 a group, 4 a name nobody has.
const NOBODY: u32 = 4;

/// `struct sl_entry_script` of `oracle/scene_load.c`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
struct Entry {
    present: u32,
    source: u32,
    uuid: u32,
    uuid_source: u32,
    backup: bool,
    visible: bool,
    locked: bool,
    bounds_crop: bool,
    align: i64,
    bounds_type: i64,
    bounds_align: i64,
    crop: [i64; 4],
    id: i64,
    rot: f64,
    pos: [f32; 2],
    scale: [f32; 2],
    bounds: [f32; 2],
    pos_rel: [f32; 2],
    scale_rel: [f32; 2],
    scale_ref: [f32; 2],
    bounds_rel: [f32; 2],
    scale_filter: u32,
    blend_method: u32,
    blend_type: u32,
}

/// `struct sl_script` of `oracle/scene_load.c`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
struct Script {
    entry: u32,
    count: u32,
    has_items: bool,
    custom_size: bool,
    has_id_counter: bool,
    private_absolute: bool,
    scene_absolute: bool,
    cx: i64,
    cy: i64,
    id_counter: i64,
    start_counter: i64,
    refuse: u32,
    entries: [Entry; ENTRIES],
}

unsafe extern "C" {
    fn oracle_scene_load_probe(scene: SceneFn, item: ItemFn, script: *const Script) -> u32;
    fn oracle_scene_load_mutants() -> u32;
    fn oracle_scene_load_mutant_probe(index: u32, script: *const Script) -> u32;
}

fn probe(script: &Script) -> u32 {
    // SAFETY: the oracle owns the real-layout scene, sources and items and
    // the stand-in data objects it passes, all live for the call; the
    // stand-ins touch only them.
    unsafe { oracle_scene_load_probe(obs_scene_load, obs_scene_load_item, script) }
}

/// An entry with every key, each away from its default.
fn full() -> Entry {
    Entry {
        present: K_ALL & !K_BACKUP,
        source: 1,
        uuid: 0,
        uuid_source: 0,
        visible: true,
        locked: true,
        bounds_crop: true,
        align: 2 | 8,
        bounds_type: 3,
        bounds_align: 4,
        crop: [1, 2, 3, 4],
        id: 7,
        rot: 45.5,
        pos: [960.0, 0.0],
        scale: [2.0, 3.0],
        bounds: [540.0, 270.0],
        pos_rel: [-0.5, 0.5],
        scale_rel: [0.25, 0.75],
        scale_ref: [1280.0, 720.0],
        bounds_rel: [0.5, 1.0],
        scale_filter: 4,
        blend_method: 7,
        blend_type: 11,
        ..Entry::default()
    }
}

/// The entry kinds the grid combines.
fn templates() -> Vec<Entry> {
    let pixel_only = Entry {
        present: K_NAME | K_VISIBLE | K_POS | K_SCALE | K_BOUNDS | K_CROP,
        source: 1,
        visible: true,
        crop: [-100, 0, 0, 5],
        pos: [480.0, 270.0],
        scale: [2.0, 0.5],
        bounds: [540.0, 1080.0],
        ..Entry::default()
    };
    let partial_rel = Entry {
        present: K_NAME | K_POS_REL | K_SCALE_REL | K_BOUNDS_REL | K_POS,
        source: 3,
        pos_rel: [0.5, 0.5],
        scale_rel: [3.0, 3.0],
        bounds_rel: [0.25, 0.5],
        pos: [10.0, 20.0],
        ..Entry::default()
    };
    let missing = Entry {
        present: K_NAME,
        source: NOBODY,
        ..Entry::default()
    };
    let short_uuid = Entry {
        present: K_NAME | K_UUID | K_ID,
        source: 1,
        uuid: 1,
        id: 3,
        ..Entry::default()
    };
    let unknown_uuid = Entry {
        present: K_NAME | K_UUID,
        source: 3,
        uuid: 2,
        ..Entry::default()
    };
    let backup = Entry {
        present: K_NAME | K_BACKUP | K_SHOW,
        source: 0,
        backup: true,
        ..Entry::default()
    };
    let group = Entry {
        present: K_NAME | K_HIDE | K_PRIVATE,
        source: 2,
        ..Entry::default()
    };
    let bare = Entry {
        present: K_NAME,
        source: 1,
        ..Entry::default()
    };
    let out_of_range = Entry {
        present: K_ALL & !(K_UUID | K_BACKUP),
        source: 3,
        align: -1,
        bounds_type: 9,
        bounds_align: (1 << 32) | 3,
        crop: [i64::MAX, i64::MIN, i64::from(i32::MAX) + 1, -1],
        id: -5,
        rot: f64::from(f32::MAX) * 4.0,
        pos: [f32::NAN, f32::INFINITY],
        scale_filter: 6,
        blend_method: 8,
        blend_type: 15,
        ..full()
    };
    let uuid_wins = Entry {
        present: K_NAME | K_UUID | K_BACKUP | K_ID,
        source: NOBODY,
        uuid: 0,
        uuid_source: 2,
        backup: false,
        id: 0,
        ..Entry::default()
    };
    vec![
        full(),
        pixel_only,
        partial_rel,
        missing,
        short_uuid,
        unknown_uuid,
        backup,
        group,
        bare,
        out_of_range,
        uuid_wins,
    ]
}

fn script(entries: &[Entry], flags: u32) -> Script {
    let mut s = Script {
        entry: (flags >> 6) & 1,
        count: u32::try_from(entries.len()).unwrap(),
        has_items: flags & 1 == 0,
        custom_size: flags & 2 != 0,
        has_id_counter: flags & 4 != 0,
        private_absolute: flags & 8 != 0,
        scene_absolute: flags & 8 != 0,
        cx: 1280,
        cy: 720,
        id_counter: 41,
        start_counter: 9,
        refuse: if flags & 16 != 0 { 1 << 1 } else { 0 },
        ..Script::default()
    };
    if flags & 32 != 0 {
        s.cx = -1;
        s.cy = (1 << 32) + 7;
    }
    s.entries[..entries.len()].copy_from_slice(entries);
    s
}

/// Every flag combination with 0 and 1 entries of every kind, and the
/// common flags with every pair and a few triples.
fn grid() -> impl Iterator<Item = Script> {
    let t = templates();
    let mut all = Vec::new();
    for flags in 0..128 {
        all.push(script(&[], flags));
        for &e in &t {
            all.push(script(&[e], flags));
        }
    }
    for flags in [0, 2 | 4, 8, 16, 8 | 16 | 2] {
        for &a in &t {
            for &b in &t {
                all.push(script(&[a, b], flags));
            }
        }
        for (i, &a) in t.iter().enumerate() {
            let b = t[(i + 3) % t.len()];
            let c = t[(i + 7) % t.len()];
            all.push(script(&[a, b, c], flags));
        }
    }
    all.into_iter()
}

#[test]
fn every_call_matches_c() {
    for script in grid() {
        assert_eq!(probe(&script), 0, "{script:?}");
    }
}

#[test]
fn planted_mutants_are_caught() {
    // SAFETY: reads a constant.
    let count = unsafe { oracle_scene_load_mutants() };
    assert_eq!(count, 16);
    for index in 0..count {
        assert!(
            grid().any(|script| {
                // SAFETY: as in `probe`; the index is in range.
                let result = unsafe { oracle_scene_load_mutant_probe(index, &script) };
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

    fn long(&mut self) -> i64 {
        i64::from(i32::from_ne_bytes(self.word().to_ne_bytes())) << 32 | i64::from(self.word())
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
const WORDS: usize = 16 + ENTRIES * 48;

fn from_words(words: &[u32]) -> Script {
    let mut w = Words(words.iter());
    let mut s = Script {
        entry: w.below(2),
        count: w.below(5),
        has_items: w.below(4) != 0,
        custom_size: w.below(2) == 1,
        has_id_counter: w.below(2) == 1,
        private_absolute: w.below(2) == 1,
        scene_absolute: w.below(2) == 1,
        cx: w.long(),
        cy: w.long(),
        id_counter: w.long(),
        start_counter: w.long(),
        refuse: w.below(16),
        ..Script::default()
    };
    for e in &mut s.entries {
        *e = Entry {
            present: w.word() & K_ALL,
            source: w.below(5),
            uuid: w.below(3),
            uuid_source: w.below(4),
            backup: w.below(2) == 1,
            visible: w.below(2) == 1,
            locked: w.below(2) == 1,
            bounds_crop: w.below(2) == 1,
            align: w.long(),
            bounds_type: w.long(),
            bounds_align: w.long(),
            crop: [w.long(), w.long(), w.long(), w.long()],
            id: w.long(),
            rot: f64::from_bits(u64::from(w.word()) << 32 | u64::from(w.word())),
            pos: w.pair(),
            scale: w.pair(),
            bounds: w.pair(),
            pos_rel: w.pair(),
            scale_rel: w.pair(),
            scale_ref: w.pair(),
            bounds_rel: w.pair(),
            scale_filter: w.below(18),
            blend_method: w.below(18),
            blend_type: w.below(18),
        };
    }
    s
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(obs_c_oracle::parity::cases(256)))]

    #[test]
    fn random_loads_match_c(words in prop::collection::vec(any::<u32>(), WORDS)) {
        let script = from_words(&words);
        prop_assert_eq!(probe(&script), 0, "{:?}", script);
    }
}
