//! Tier 3: the Rust HEVC decoder configuration record against the original
//! `rtmp-hevc.c.h` (`obs-c-oracle/legacy/obs-outputs-rtmp-hevc.inc`): the same
//! result, the same bytes, and a header in the same cases. `codec_oracle` has
//! the intentional differences; no recorded stream shows one.

use super::bit_writer::{BitWriter, Choices};
use super::codec_oracle::{compare_hevc_header, hevc_header_matches as matches_oracle};
use super::hevc::{STREAMS, header_units, sps_with_hrd};
use obs_c_oracle::parity::cases;
use obs_outputs::hevc::{configuration_record, has_general_picture_rate};
use proptest::prelude::*;

/// One stream has a `fixed_pic_rate_general_flag`, but nothing behind it that the
/// C could get wrong.
#[test]
fn recorded_streams_match_oracle() {
    for (_, stream) in STREAMS {
        compare_hevc_header(stream);
        compare_hevc_header(&header_units(stream).concat());
    }
}

/// Units left out, repeated and in another order.
#[test]
fn rearranged_units_match_oracle() {
    for (_, stream) in STREAMS {
        let units = header_units(stream);
        for i in 0..units.len() {
            let mut without = units.clone();
            without.remove(i);
            compare_hevc_header(&without.concat());
            for count in [2, 16, 17, 64, 65] {
                let mut repeated = units.clone();
                repeated.splice(i..i, vec![units[i]; count - 1]);
                compare_hevc_header(&repeated.concat());
            }
            let mut rotated = units.clone();
            rotated.rotate_left(i);
            compare_hevc_header(&rotated.concat());
        }
        for (_, second) in STREAMS {
            let both = [units.concat(), header_units(second).concat()].concat();
            compare_hevc_header(&both);
        }
    }
}

/// A 16-bit size and a 16-bit count wrap.
#[test]
fn large_input_matches_oracle() {
    let units = header_units(STREAMS[0].1).concat();
    let sei = |size| [&[0, 0, 1, 39 << 1, 1][..], &vec![0x55; size]].concat();
    for size in [65_533, 65_534, 100_000] {
        assert!(matches_oracle(&[units.clone(), sei(size)].concat()));
    }
    for count in [65_535, 65_536, 65_537] {
        let many = [0, 0, 1, 40 << 1].repeat(count);
        assert!(matches_oracle(&[&units[..], &many].concat()));
    }
}

/// `units` with the `fixed_pic_rate_general_flag` of the recorded stream that has
/// one written as the other flag.
fn rate_within_sequence(units: &[&[u8]]) -> Vec<u8> {
    /// The flag's place in the SPS without its escapes, behind the header.
    const FLAG: usize = 341 - 16;
    let at = units.iter().position(|unit| unit[4] >> 1 == 33).unwrap();
    let mut payload = Vec::new();
    let mut zeros = 0;
    for &byte in &units[at][6..] {
        if zeros >= 2 && byte == 3 {
            zeros = 0;
            continue;
        }
        zeros = if byte == 0 { zeros + 1 } else { 0 };
        payload.push(byte);
    }
    let mut w = BitWriter::default();
    for at in 0..payload.len() * 8 {
        if at == FLAG {
            w.flag(false);
        }
        w.flag(payload[at / 8] << (at % 8) & 0x80 != 0);
    }
    [
        units[..at].concat(),
        unit(33, true, &w.bytes),
        units[at + 1..].concat(),
    ]
    .concat()
}

/// Every cut and every single wrong bit in the parameter sets.
#[test]
fn damaged_streams_match_oracle() {
    for (name, stream) in STREAMS {
        let mut units = header_units(stream).concat();
        if has_general_picture_rate(&units) {
            let original = units;
            units = rate_within_sequence(&header_units(stream));
            assert!(!has_general_picture_rate(&units));
            assert_eq!(fields(&units), fields(&original));
        }
        let sets = &units[..units.len().min(170)];
        let mut compared = 0;
        for len in 0..sets.len() {
            compared += usize::from(matches_oracle(&sets[..len]));
        }
        for bit in 0..sets.len() * 8 {
            let mut damaged = sets.to_vec();
            damaged[bit / 8] ^= 0x80 >> (bit % 8);
            compared += usize::from(matches_oracle(&damaged));
        }
        let all = sets.len() * 9;
        assert!(compared * 10 > all * 9, "{name}: {compared} of {all}");
    }
}

/// A record up to its parameter sets.
fn fields(data: &[u8]) -> Vec<u8> {
    configuration_record(data).unwrap()[..22].to_vec()
}

/// A unit with its start code and `emulation_prevention_three_byte`s.
fn unit(kind: u8, long_start_code: bool, payload: &[u8]) -> Vec<u8> {
    let mut out = vec![0; usize::from(long_start_code)];
    out.extend_from_slice(&[0, 0, 1, kind << 1, 1]);
    let mut zeros = 0;
    for &byte in payload {
        if zeros == 2 && byte <= 3 {
            out.push(3);
            zeros = 0;
        }
        zeros = if byte == 0 { zeros + 1 } else { 0 };
        out.push(byte);
    }
    out
}

/// Mostly a small value, sometimes one at an edge or any.
fn ue(w: &mut BitWriter, c: &mut Choices) -> u32 {
    let value = match c.byte() {
        0..=199 => u32::from(c.byte() % 9),
        200..=229 => u32::from(c.byte()),
        230..=244 => [4095, 4096, 65_535, 65_536 + 7][usize::from(c.byte() % 4)],
        _ => c.word().min(u32::MAX - 1),
    };
    w.ue(value);
    value
}

fn ues(w: &mut BitWriter, c: &mut Choices, count: u32) {
    for _ in 0..count {
        ue(w, c);
    }
}

fn profile_tier_level(w: &mut BitWriter, c: &mut Choices, sub_layers: u32) {
    w.bits(8, c.word());
    w.bits(32, c.word());
    w.bits(32, c.word());
    w.bits(16, c.word());
    w.bits(8, c.word());
    let present: Vec<_> = (0..sub_layers).map(|_| (c.flag(), c.flag())).collect();
    for &(profile, level) in &present {
        w.flag(profile);
        w.flag(level);
    }
    if sub_layers > 0 {
        w.bits(2 * (8 - sub_layers), 0);
    }
    for (profile, level) in present {
        for _ in 0..usize::from(profile) * 11 + usize::from(level) {
            w.bits(8, c.word());
        }
    }
}

fn vps(c: &mut Choices) -> Vec<u8> {
    let mut w = BitWriter::default();
    let sub_layers = u32::from(c.byte() % 8);
    w.bits(12, c.word());
    w.bits(3, sub_layers);
    w.bits(17, 0x1ffff);
    profile_tier_level(&mut w, c, sub_layers);
    w.trailing_bits();
    w.bytes
}

fn short_term_ref_pic_sets(w: &mut BitWriter, c: &mut Choices) {
    let sets = match c.byte() {
        0..=9 => 65,
        10..=19 => 64,
        any => any % 5,
    };
    w.ue(u32::from(sets));
    let mut previous = 0;
    for set in 0..sets {
        if set > 0 && w.flag(c.flag()) {
            w.flag(c.flag());
            ue(w, c);
            let mut pictures = 0;
            for _ in 0..=previous {
                if w.flag(c.flag()) || w.flag(c.flag()) {
                    pictures += 1;
                }
            }
            previous = pictures;
        } else {
            let negative = u32::from(c.byte() % 4);
            let positive = u32::from(c.byte() % 4);
            w.ue(negative);
            w.ue(positive);
            for _ in 0..negative + positive {
                ue(w, c);
                w.flag(c.flag());
            }
            previous = negative + positive;
        }
    }
}

/// How to write a picture rate that is fixed in general.
#[derive(Clone, Copy, PartialEq)]
enum FixedRate {
    /// `fixed_pic_rate_general_flag`, which implies the other flag.
    General,
    /// Only `fixed_pic_rate_within_cvs_flag`. The same fields follow.
    WithinSequence,
}

/// Returns whether every number of buffers is valid.
fn hrd(w: &mut BitWriter, c: &mut Choices, sub_layers: u32, rate: FixedRate) -> bool {
    let mut valid = true;
    let nal = w.flag(c.flag());
    let vcl = w.flag(c.flag());
    let mut sub_picture = false;
    if nal || vcl {
        sub_picture = w.flag(c.flag());
        w.bits(if sub_picture { 46 - 32 } else { 0 }, c.word());
        w.bits(if sub_picture { 32 } else { 23 }, c.word());
    }
    for _ in 0..=sub_layers {
        let general = c.flag();
        let fixed = if general && rate == FixedRate::WithinSequence {
            w.flag(false);
            w.flag(true)
        } else {
            w.flag(general) || w.flag(c.flag())
        };
        let mut low_delay = false;
        if fixed {
            ue(w, c);
        } else {
            low_delay = w.flag(c.flag());
        }
        let mut buffers = 1;
        if !low_delay {
            buffers = 1 + u32::from(c.byte() % 3) + 31 * u32::from(c.rarely(20));
            w.ue(buffers - 1);
            valid &= buffers <= 32;
        }
        for _ in 0..(u32::from(nal) + u32::from(vcl)) * buffers {
            ues(w, c, if sub_picture { 4 } else { 2 });
            w.flag(c.flag());
        }
    }
    valid
}

fn vui(w: &mut BitWriter, c: &mut Choices, sub_layers: u32) {
    if w.flag(c.flag()) {
        let extended = c.flag();
        w.bits(8, if extended { 255 } else { u32::from(c.byte()) });
        if extended {
            w.bits(32, c.word());
        }
    }
    if w.flag(c.flag()) {
        w.flag(c.flag());
    }
    if w.flag(c.flag()) {
        w.bits(4, c.word());
        if w.flag(c.flag()) {
            w.bits(24, c.word());
        }
    }
    if w.flag(c.flag()) {
        ues(w, c, 2);
    }
    w.bits(3, c.word());
    if w.flag(c.flag()) {
        ues(w, c, 4);
    }
    if w.flag(c.flag()) {
        w.bits(32, c.word());
        w.bits(32, c.word());
        if w.flag(c.flag()) {
            ue(w, c);
        }
        if w.flag(c.flag()) {
            hrd(w, c, sub_layers, FixedRate::General);
        }
    }
    if w.flag(!c.rarely(4)) {
        w.bits(3, c.word());
        ues(w, c, 5); // min_spatial_segmentation_idc first
    }
}

/// `seq_parameter_set_rbsp()`, H.265 7.3.2.2.1.
fn sps(c: &mut Choices) -> Vec<u8> {
    let mut w = BitWriter::default();
    let sub_layers = u32::from(c.byte() % 8);
    w.bits(4, c.word());
    w.bits(3, sub_layers);
    w.flag(c.flag());
    profile_tier_level(&mut w, c, sub_layers);
    ue(&mut w, c);
    let chroma_format = ue(&mut w, c);
    if chroma_format == 3 {
        w.flag(c.flag());
    }
    ues(&mut w, c, 2);
    if w.flag(c.flag()) {
        ues(&mut w, c, 4);
    }
    ues(&mut w, c, 2);
    let lsb_bits = ue(&mut w, c);
    let layers = if w.flag(c.flag()) { sub_layers + 1 } else { 1 };
    ues(&mut w, c, 3 * layers + 6);
    if w.flag(c.flag()) && w.flag(c.flag()) {
        for size in 0..4 {
            for _ in 0..if size == 3 { 2 } else { 6 } {
                let count = if w.flag(c.flag()) {
                    64.min(16 << (2 * size)) + u32::from(size > 1)
                } else {
                    1
                };
                ues(&mut w, c, count);
            }
        }
    }
    w.bits(2, c.word());
    if w.flag(c.flag()) {
        w.bits(8, c.word());
        ues(&mut w, c, 2);
        w.flag(c.flag());
    }
    short_term_ref_pic_sets(&mut w, c);
    if w.flag(c.flag()) {
        let pictures = u32::from(c.byte() % 33);
        w.ue(pictures);
        for _ in 0..pictures {
            w.bits(lsb_bits.saturating_add(4).min(16), c.word());
            w.flag(c.flag());
        }
    }
    w.bits(2, c.word());
    if w.flag(!c.rarely(4)) {
        vui(&mut w, c, sub_layers);
    }
    w.flag(false);
    w.trailing_bits();
    w.bytes
}

fn pps(c: &mut Choices) -> Vec<u8> {
    let mut w = BitWriter::default();
    ues(&mut w, c, 2);
    w.bits(7, c.word());
    ues(&mut w, c, 3);
    w.bits(2, c.word());
    if w.flag(c.flag()) {
        ue(&mut w, c);
    }
    ues(&mut w, c, 2);
    w.bits(4, c.word());
    w.bits(2, c.word()); // tiles, entropy coding sync
    w.trailing_bits();
    w.bytes
}

/// The parallelism type is written only with a spatial segmentation, which no
/// recorded stream has.
#[test]
fn parallelism_types_match_oracle() {
    let mut seen = std::collections::BTreeSet::new();
    for seed in 0..2000u32 {
        let entropy: Vec<u8> = (0..700u32)
            .map(|i| (seed.wrapping_mul(2_654_435_761) ^ i.wrapping_mul(0x9e37_79b1)) >> 13)
            .map(|value| value as u8)
            .collect();
        let mut c = Choices(&entropy);
        let data = [
            unit(32, true, &vps(&mut c)),
            unit(33, true, &sps(&mut c)),
            unit(34, false, &pps(&mut c)),
        ]
        .concat();
        if matches_oracle(&data)
            && let Ok(record) = configuration_record(&data)
        {
            seen.insert(record[15]);
        }
    }
    assert_eq!(
        seen.into_iter().collect::<Vec<_>>(),
        [0xfc, 0xfd, 0xfe, 0xff]
    );
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(cases(4096)))]

    /// The C misreads `fixed_pic_rate_general_flag` (#7863), but not the other
    /// flag, which means the same for the fields behind it.
    #[test]
    fn general_rate_reads_like_the_rate_it_implies(
        entropy in prop::collection::vec(any::<u8>(), 0..300),
        sub_layers in 0u32..7,
        segmentation in 0u32..=4097,
    ) {
        let valid = std::cell::Cell::new(true);
        let header = |rate| {
            let write = |w: &mut BitWriter| {
                valid.set(hrd(w, &mut Choices(&entropy), sub_layers, rate));
            };
            let sps = sps_with_hrd(sub_layers, 1, Some(&write), segmentation);
            let units = header_units(STREAMS[0].1);
            [units[0], &unit(33, true, &sps[5..]), units[2]].concat()
        };
        let general = header(FixedRate::General);
        let within = header(FixedRate::WithinSequence);
        prop_assume!(valid.get());

        prop_assert!(has_general_picture_rate(&general) || general == within);
        prop_assert!(matches_oracle(&within));
        prop_assert_eq!(fields(&general), fields(&within));
        let want = if segmentation > 4096 { 0 } else { segmentation as u16 & 0xfff };
        prop_assert_eq!(&fields(&general)[13..15], &(0xf000 | want).to_be_bytes());
    }

    #[test]
    fn generated_parameter_sets_match_oracle(
        entropy in prop::collection::vec(any::<u8>(), 0..900),
        order in Just([32u8, 33, 34, 39, 40]).prop_shuffle(),
        extra in prop::collection::vec(0u8..64, 0..4),
        (long_start_code, sei_size) in (any::<bool>(), 0usize..80),
    ) {
        let mut c = Choices(&entropy);
        let mut data = Vec::new();
        for kind in order.into_iter().chain(extra) {
            let payload = match kind {
                32 => vps(&mut c),
                33 => sps(&mut c),
                34 => pps(&mut c),
                _ => (0..sei_size).map(|_| c.byte()).collect(),
            };
            data.extend(unit(kind, long_start_code || data.is_empty(), &payload));
        }
        matches_oracle(&data);
    }

    /// Bytes that say nothing, but often start a unit the record keeps.
    #[test]
    fn arbitrary_units_match_oracle(
        units in prop::collection::vec(
            (
                prop_oneof![4 => 32u8..=34, 1 => 39u8..=40, 1 => any::<u8>()],
                prop::collection::vec(prop_oneof![2 => any::<u8>(), 1 => 0u8..4], 0..90),
                0usize..4,
            ),
            0..8,
        ),
        head in prop::collection::vec(0u8..2, 0..6),
    ) {
        let mut data = head;
        for (kind, payload, zeros) in units {
            data.extend(vec![0; zeros]);
            data.push(1);
            data.push(kind << 1);
            data.extend(payload);
        }
        matches_oracle(&data);
    }
}
