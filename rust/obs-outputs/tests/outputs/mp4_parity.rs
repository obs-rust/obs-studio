//! Tier 3: the Rust MP4 and MOV boxes against the original writers of
//! `mp4-mux.c.h` (`obs-c-oracle/legacy/obs-outputs-mp4-boxes.inc`), through the
//! same C ABI: the same bytes, and the same warnings in the same order.
//!
//! Intentional differences:
//!
//! The generated movies leave out the first three; for the last, only the
//! affected `mdhd` duration bytes are replaced before comparing the rest.
//!
//! - Opus configuration data that is too short: the C reads past it, the Rust
//!   writes no `dOps` box.
//! - A `timebase_den`, `timescale` or number of channels of 0: the C divides by
//!   it, the Rust writes 0.
//! - Times whose scaled value does not fit in 64 bits: `util_mul_div64` wraps on
//!   most hosts, but its `_udiv128` stops the process on MSVC x64.
//! - A version 1 `mdhd` duration above `u32::MAX`: the C writes only its low 32
//!   bits, the Rust writes all 64 (#7875).

use super::mp4::{Description, Item, audio, chapters, video};
use obs_c_oracle::parity::cases;
use obs_outputs::ffi::mp4::{
    Mp4Movie, obs_outputs_mp4_ftyp, obs_outputs_mp4_moof, obs_outputs_mp4_moov,
};
use obs_outputs::mp4::{Chunk, FragmentSample, SampleDelta, SampleOffset};
use proptest::prelude::*;

unsafe extern "C" {
    fn oracle_outputs_mp4_ftyp(
        movie: *const Mp4Movie,
        fragmented: bool,
        out: *mut u8,
        capacity: usize,
    ) -> usize;
    fn oracle_outputs_mp4_moov(
        movie: *const Mp4Movie,
        fragmented: bool,
        out: *mut u8,
        capacity: usize,
    ) -> usize;
    fn oracle_outputs_mp4_moof(
        movie: *const Mp4Movie,
        moof_start: u64,
        out: *mut u8,
        capacity: usize,
    ) -> usize;
}

fn matches_oracle(description: &Description, moof_start: u64) {
    for fragmented in [false, true] {
        assert_eq!(
            description.write(|movie, out, capacity| unsafe {
                obs_outputs_mp4_ftyp(movie, fragmented, out, capacity)
            }),
            description.write(|movie, out, capacity| unsafe {
                oracle_outputs_mp4_ftyp(movie, fragmented, out, capacity)
            }),
            "ftyp, fragmented: {fragmented}, {description:?}"
        );
        let rust = description.write(|movie, out, capacity| unsafe {
            obs_outputs_mp4_moov(movie, fragmented, out, capacity)
        });
        let oracle = description.write(|movie, out, capacity| unsafe {
            oracle_outputs_mp4_moov(movie, fragmented, out, capacity)
        });
        assert_moov_matches_oracle(rust, oracle, fragmented, description);
    }
    assert_eq!(
        description.write(|movie, out, capacity| unsafe {
            obs_outputs_mp4_moof(movie, moof_start, out, capacity)
        }),
        description.write(|movie, out, capacity| unsafe {
            oracle_outputs_mp4_moof(movie, moof_start, out, capacity)
        }),
        "moof, {description:?}"
    );
}

/// Compares warnings always; bytes may differ only in a version 1 `mdhd`
/// duration above `u32::MAX`, the eight bytes the C truncates (#7875).
fn assert_moov_matches_oracle(
    rust: (Vec<u8>, Vec<(i32, u32)>),
    oracle: (Vec<u8>, Vec<(i32, u32)>),
    fragmented: bool,
    description: &Description,
) {
    assert_eq!(
        rust.1, oracle.1,
        "warnings, fragmented: {fragmented}, {description:?}"
    );
    if rust.0 == oracle.0 {
        return;
    }
    let mut truncated = rust.0;
    let fields = truncate_mdhd_durations(&mut truncated);
    assert!(
        fields > 0,
        "moov differs outside the mdhd duration, fragmented: {fragmented}, {description:?}"
    );
    assert_eq!(
        truncated, oracle.0,
        "moov, fragmented: {fragmented}, {description:?}"
    );
}

/// A box type and the offsets of its body and end.
type BoxRange = ([u8; 4], usize, usize);

/// The boxes that fill `data`, whose first byte is at `base`.
fn child_boxes(data: &[u8], base: usize) -> Vec<BoxRange> {
    let mut boxes = Vec::new();
    let mut at = 0;
    while at < data.len() {
        assert!(at + 8 <= data.len(), "truncated box header");
        let size = u32::from_be_bytes(data[at..at + 4].try_into().unwrap()) as usize;
        assert!(
            size >= 8 && at + size <= data.len(),
            "malformed box size {size}"
        );
        boxes.push((
            data[at + 4..at + 8].try_into().unwrap(),
            base + at + 8,
            base + at + size,
        ));
        at += size;
    }
    boxes
}

/// The offsets of the duration fields of all version 1 `mdhd` boxes in `moov`.
fn mdhd_durations(moov: &[u8]) -> Vec<usize> {
    let mut durations = Vec::new();
    for (name, body, end) in child_boxes(moov, 0) {
        if &name != b"trak" {
            continue;
        }
        for (name, body, end) in child_boxes(&moov[body..end], body) {
            if &name != b"mdia" {
                continue;
            }
            for (name, body, end) in child_boxes(&moov[body..end], body) {
                if &name != b"mdhd" {
                    continue;
                }
                let version = moov[body];
                if version == 0 {
                    assert_eq!(end - body, 24);
                    continue;
                }
                assert_eq!(version, 1);
                // version and flags, then creation, modification and timescale
                assert_eq!(end - body, 36);
                durations.push(body + 24);
            }
        }
    }
    durations
}

/// Rewrites each version 1 `mdhd` duration above 32 bits as the C does, leaving
/// every other byte alone.
fn truncate_mdhd_durations(moov: &mut [u8]) -> usize {
    let mut fields = 0;
    for at in mdhd_durations(moov) {
        let duration = u64::from_be_bytes(moov[at..at + 8].try_into().unwrap());
        if duration > u64::from(u32::MAX) {
            let low = u64::from(duration as u32);
            moov[at..at + 8].copy_from_slice(&low.to_be_bytes());
            fields += 1;
        }
    }
    fields
}

/// Every codec in both flavors, with every combination of flags.
#[test]
fn every_codec_matches_oracle() {
    for flags in 0..16u8 {
        for codec in 0..=12 {
            for speakers in 0..=8 {
                let mut description =
                    Description::new([video(codec), audio(codec, speakers), audio(5, 2)]);
                description.mov = flags & 1 != 0;
                description.use_mdta = flags & 2 != 0;
                description.write_encoder_info = flags & 4 != 0;
                description.negative_cts = flags & 8 != 0;
                matches_oracle(&description, 5000);
                description.chapters = Some(chapters());
                matches_oracle(&description, 5000);
            }
        }
    }
}

#[test]
fn prores_tags_match_oracle() {
    for tag in [
        *b"apco",
        *b"apcs",
        *b"apcn",
        *b"apch",
        *b"ap4h",
        *b"ap4x",
        [0, 1, 2, 3],
    ] {
        let mut description = Description::new([video(4)]);
        description.tracks[0].prores_tag = u32::from_be_bytes(tag);
        for mov in [false, true] {
            description.mov = mov;
            matches_oracle(&description, 0);
        }
    }
}

/// Times and sizes around 32 bits, and tables longer than a block of the C's
/// table writer.
#[test]
fn large_values_match_oracle() {
    const EDGE: u64 = 1 << 32;
    for value in [EDGE - 1, EDGE, EDGE + 5, EDGE * 1000, u64::MAX / 100_000] {
        for mov in [false, true] {
            let mut description = Description::new([video(1), audio(5, 2), audio(9, 6)]);
            description.mov = mov;
            for item in &mut description.tracks {
                item.duration = value;
                item.samples = value;
                item.chunks.push(Chunk {
                    offset: value,
                    size: 1,
                    samples: 3,
                });
            }
            matches_oracle(&description, value);
            description.creation_time = value;
            matches_oracle(&description, value);
        }
    }

    let mut long = video(1);
    for i in 0..5000 {
        long.sample_sizes.push(i);
        long.sync_samples.push(i + 1);
        long.deltas.push(SampleDelta { count: i, delta: i });
        long.offsets.push(SampleOffset {
            count: i,
            offset: 2500 - i as i32,
        });
        long.chunks.push(Chunk {
            offset: u64::from(i) << 21,
            size: i,
            samples: i / 7,
        });
        long.fragment_samples.push(FragmentSample {
            size: i,
            offset: 2500 - i as i32,
            duration: i % 3,
        });
    }
    matches_oracle(&Description::new([long]), 1);
}

/// Mostly a small number, sometimes any.
fn number() -> impl Strategy<Value = u32> {
    prop_oneof![4 => 0u32..5, 2 => 0u32..70_000, 1 => any::<u32>()]
}

fn long_number() -> impl Strategy<Value = u64> {
    prop_oneof![
        3 => 0u64..100_000,
        1 => (1u64 << 32) - 3..(1 << 32) + 3,
        1 => any::<u64>(),
    ]
}

fn table<T: core::fmt::Debug>(value: impl Strategy<Value = T>) -> impl Strategy<Value = Vec<T>> {
    prop::collection::vec(value, 0..6)
}

fn chunks() -> impl Strategy<Value = Vec<Chunk>> {
    table(
        (long_number(), number(), number()).prop_map(|(offset, size, samples)| Chunk {
            offset,
            size,
            samples,
        }),
    )
}

fn deltas() -> impl Strategy<Value = Vec<SampleDelta>> {
    table((number(), number()).prop_map(|(count, delta)| SampleDelta {
        count: count % 9000,
        delta,
    }))
}

fn sample_offset() -> impl Strategy<Value = i32> {
    any::<i32>().prop_map(|value| value >> 8)
}

fn offsets() -> impl Strategy<Value = Vec<SampleOffset>> {
    table((number(), sample_offset()).prop_map(|(count, offset)| SampleOffset { count, offset }))
}

fn fragment_samples() -> impl Strategy<Value = Vec<FragmentSample>> {
    table(
        (number(), sample_offset(), number()).prop_map(|(size, offset, duration)| FragmentSample {
            size,
            offset,
            duration,
        }),
    )
}

/// Keeps every `util_mul_div64` of the C within 64 bits (see the top of the
/// file). Only the values that would not fit change.
fn fit_times(item: &mut Item, negative_cts: bool) {
    let scale = u128::from(item.timescale.max(1000));
    let limit = u128::from(u64::MAX) * u128::from(item.timebase_den) / scale;
    if let Ok(limit) = u64::try_from(limit)
        && item.duration > limit
    {
        item.duration %= limit;
    }
    if item.kind != 1 {
        return;
    }
    // `tfdt` subtracts the samples of the fragment from the duration.
    let fragment = item.fragment_samples.iter().map(|s| u64::from(s.duration));
    item.duration = item.duration.max(fragment.sum());
    // `elst` scales the first offset, which is not negative without this flag.
    if !negative_cts {
        item.first_offset = item.first_offset.abs();
        if let Some(first) = item.offsets.first_mut() {
            first.offset = first.offset.abs();
        }
    }
}

fn item() -> impl Strategy<Value = Item> {
    let numbers = (
        1u32..100_000,
        1u32..100_000,
        prop_oneof![Just(0u32), 1u32..40],
        long_number(),
        long_number(),
        any::<i64>().prop_map(|value| value >> 20),
        -100i64..1000,
        any::<bool>(),
    );
    let tables = (
        table(number()),
        chunks(),
        deltas(),
        offsets(),
        table(number()),
        fragment_samples(),
    );
    let content = (
        0u8..5,
        any::<bool>(),
        0f32..12_000.0,
        prop::option::of(prop::collection::vec(any::<u8>(), 0..40)),
        prop::option::of("[a-z ]{0,40}"),
        number(),
        number(),
        1u32..9,
    );
    (any::<bool>(), 0i32..13, 0i32..10, numbers, tables, content).prop_map(
        |(is_video, codec, speakers, numbers, tables, content)| {
            let mut item = if is_video {
                video(codec)
            } else {
                audio(codec, speakers)
            };
            item.timebase_den = numbers.0;
            item.timescale = numbers.1;
            item.sample_size = if is_video { 0 } else { numbers.2 };
            item.samples = numbers.3;
            item.duration = numbers.4;
            item.first_pts = numbers.5;
            item.first_offset = numbers.6;
            item.needs_ctts = numbers.7;
            item.sample_sizes = tables.0;
            item.chunks = tables.1;
            item.deltas = tables.2;
            item.offsets = tables.3;
            if let Some(first) = item.offsets.first() {
                item.first_offset = first.offset.into(); // as the shim has it
            }
            item.sync_samples = tables.4;
            item.fragment_samples = tables.5;

            item.color =
                [(6, 6, 6), (1, 1, 1), (1, 13, 1), (9, 16, 9), (9, 18, 9)][usize::from(content.0)];
            item.full_range = content.1;
            item.hdr_peak = content.2;
            item.config = content.3;
            if let Some(config) = &mut item.config
                && codec == 6
            {
                config.resize(19 + 2 + 255, 1); // enough for any header
            }
            if let Some(name) = content.4 {
                item.set_name(&name);
            }
            item.width = content.5;
            item.height = content.6;
            item.channels = content.7;
            item
        },
    )
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(cases(4096)))]

    #[test]
    fn generated_movies_match_oracle(
        tracks in prop::collection::vec(item(), 0..5),
        has_chapters in any::<bool>(),
        (mov, use_mdta, write_encoder_info, negative_cts) in any::<(bool, bool, bool, bool)>(),
        creation_time in long_number(),
        moof_start in long_number(),
        fragments_written in any::<u32>(),
    ) {
        let mut description = Description::new(tracks);
        description.chapters = has_chapters.then(chapters);
        description.mov = mov;
        description.use_mdta = use_mdta;
        description.write_encoder_info = write_encoder_info;
        description.negative_cts = negative_cts;
        description.creation_time = creation_time;
        description.fragments_written = fragments_written;
        for track in &mut description.tracks {
            fit_times(track, negative_cts);
        }
        matches_oracle(&description, moof_start);
    }
}
