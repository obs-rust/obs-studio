//! Tier 3 (#6655): the verbatim C `obs_encoder_profiler_enum()` and
//! `obs_output_profiler_enum()` against the Rust exports, through the
//! production adapter, over the same real-layout list of encoders or
//! outputs. The oracle records every lock and unlock (with the mutex and the
//! depth), every owner or atomic read made without the lock, each info the
//! callback gets (serial, name and plugin by identity, kind bit, totals,
//! slowest call, the lock depth and mutex held, the param, and the slowest
//! call left in the object reported), then every object's counters and the
//! final depth. No intentional differences.
use core::ffi::c_void;
use core::mem::{align_of, offset_of, size_of};
use obs_c_oracle::parity::cases;
use obs_output::ffi::profiler_enum::{
    ProfilerCb, ProfilerInfo, obs_encoder_profiler_enum, obs_output_profiler_enum,
};
use proptest::prelude::*;

type EnumFn = unsafe extern "C" fn(ProfilerCb, *mut c_void);

/// `struct pe_object` of `oracle/profiler_enum.c`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
struct Object {
    serial: u64,
    ns: i64,
    calls: i64,
    max_ns: i64,
    /// An encoder's `info.type`, an output's `info.flags`.
    kind_word: u32,
    /// 0..4: a name, the last one NULL.
    name: u8,
    /// 0: no owner; 1..=3: a module, the last with a NULL `mod_name`.
    owner: u8,
    pad: [u8; 2],
}

const MAX_OBJECTS: usize = 8;

/// `struct pe_script`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
struct Script {
    /// 0: the encoder list; 1: the output list.
    list: u8,
    count: u8,
    pad: [u8; 6],
    objects: [Object; MAX_OBJECTS],
}

unsafe extern "C" {
    fn oracle_profiler_enum_probe(encoders: EnumFn, outputs: EnumFn, script: *const Script) -> u32;
    fn oracle_profiler_enum_mutants() -> u32;
    fn oracle_profiler_enum_mutant_probe(index: u32, script: *const Script) -> u32;
    fn oracle_profiler_enum_script_size() -> usize;
    fn oracle_profiler_enum_layout(out: *mut [usize; 16]);
}

fn probe(script: &Script) -> u32 {
    // SAFETY: the oracle builds the list, core and callback itself; the
    // exports walk it through the adapter on this thread.
    unsafe {
        oracle_profiler_enum_probe(obs_encoder_profiler_enum, obs_output_profiler_enum, script)
    }
}

/// Type and flag words: audio, video, other types, the encoded flag alone
/// and with others, every bit, and the service flag.
const KINDS: [u32; 7] = [0, 1, 2, 4, 5, u32::MAX, 1 << 3];

/// Counter values, including the ones that do not fit 32 bits.
const VALUES: [i64; 8] = [
    0,
    1,
    0xffff_ffff,
    (1 << 32) | 5,
    -1,
    i64::MIN,
    i64::MAX,
    123_456_789,
];

fn pick<T: Copy>(table: &[T], i: usize) -> T {
    table[i % table.len()]
}

/// Every list, length 0 to 3, every owner of every object, and a rotation
/// of kind words, names and counter values.
fn grid() -> impl Iterator<Item = Script> {
    (0..2u8).flat_map(|list| {
        (0..=3usize).flat_map(move |count| {
            (0..4usize.pow(u32::try_from(count).expect("small"))).flat_map(move |owners| {
                (0..KINDS.len()).map(move |seed| {
                    let mut script = Script {
                        list,
                        count: u8::try_from(count).expect("small"),
                        ..Script::default()
                    };
                    for (i, object) in script.objects.iter_mut().take(count).enumerate() {
                        *object = Object {
                            serial: u64::try_from(seed * 10 + i).expect("small"),
                            ns: pick(&VALUES, seed + i),
                            calls: pick(&VALUES, seed + i + 3),
                            max_ns: pick(&VALUES, seed + i + 1),
                            kind_word: pick(&KINDS, seed + i),
                            name: u8::try_from((owners + i) % 4).expect("small"),
                            owner: u8::try_from(
                                owners / 4usize.pow(u32::try_from(i).expect("small")) % 4,
                            )
                            .expect("small"),
                            pad: [0; 2],
                        };
                    }
                    script
                })
            })
        })
    })
}

#[test]
fn script_layout_matches_c() {
    // SAFETY: reads a constant.
    let size = unsafe { oracle_profiler_enum_script_size() };
    assert_eq!(size, size_of::<Script>());
}

/// The Rust info against both C structs: size, alignment and every offset.
#[test]
fn info_layout_matches_c() {
    let mut out = [0usize; 16];
    // SAFETY: writes 16 values.
    unsafe { oracle_profiler_enum_layout(&raw mut out) };
    let fields = [
        size_of::<ProfilerInfo>(),
        align_of::<ProfilerInfo>(),
        offset_of!(ProfilerInfo, serial),
        offset_of!(ProfilerInfo, name),
        offset_of!(ProfilerInfo, plugin),
        offset_of!(ProfilerInfo, kind),
        offset_of!(ProfilerInfo, ns),
        offset_of!(ProfilerInfo, calls),
        offset_of!(ProfilerInfo, max_ns),
    ];
    assert_eq!(out[..9], fields, "struct obs_encoder_profiler_info");
    assert_eq!(
        out[9..],
        [
            fields[0], fields[1], fields[2], fields[3], fields[4], fields[5], fields[8]
        ],
        "struct obs_output_profiler_info"
    );
}

#[test]
fn every_walk_matches_c() {
    let mut probes = 0;
    for script in grid() {
        assert_eq!(probe(&script), 0, "{script:?}");
        probes += 1;
    }
    assert_eq!(probes, 2 * (1 + 4 + 16 + 64) * KINDS.len());
}

/// Each planted mutant of the originals differs from them on some walk of
/// the grid.
#[test]
fn planted_mutants_are_caught() {
    // SAFETY: reads a constant.
    let count = unsafe { oracle_profiler_enum_mutants() };
    assert_eq!(count, 11);
    for index in 0..count {
        for list in 0..2u8 {
            assert!(
                grid().filter(|script| script.list == list).any(|script| {
                    // SAFETY: as in `probe`; the index is in range.
                    let result = unsafe { oracle_profiler_enum_mutant_probe(index, &script) };
                    result & 1 != 0
                }),
                "mutant {index} survived on list {list}"
            );
        }
    }
}

fn object() -> impl Strategy<Value = Object> {
    (
        any::<u64>(),
        any::<i64>(),
        any::<i64>(),
        any::<i64>(),
        prop_oneof![prop::sample::select(KINDS.to_vec()), any::<u32>()],
        0u8..4,
        0u8..4,
    )
        .prop_map(
            |(serial, ns, calls, max_ns, kind_word, name, owner)| Object {
                serial,
                ns,
                calls,
                max_ns,
                kind_word,
                name,
                owner,
                pad: [0; 2],
            },
        )
}

/// Random list shapes: either list, up to eight objects of any serial,
/// counters, kind word, name and owner.
#[test]
fn random_lists_match_c() {
    proptest!(ProptestConfig {
        cases: cases(256), failure_persistence: None,
        ..ProptestConfig::default()
    }, |(
        list in 0u8..2,
        objects in prop::collection::vec(object(), 0..=MAX_OBJECTS),
    )| {
        let mut script = Script {
            list,
            count: u8::try_from(objects.len()).expect("at most 8"),
            ..Script::default()
        };
        script.objects[..objects.len()].copy_from_slice(&objects);
        prop_assert_eq!(probe(&script), 0, "{:?}", script);
    });
}
