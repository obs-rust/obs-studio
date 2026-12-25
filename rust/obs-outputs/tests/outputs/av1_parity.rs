//! Tier 3: the Rust AV1 record and packet rewriting against the original
//! `rtmp-av1.c.h` (`obs-c-oracle/legacy/obs-outputs-rtmp-av1.inc`).
//! `codec_oracle` has the one intentional difference; no recorded stream shows
//! it.

use super::av1::{STREAMS, obu, temporal_units};
use super::bit_writer::{BitWriter, Choices};
use super::codec_oracle::{
    av1_header_matches as header_matches_oracle, av1_packet_matches as packet_matches_oracle,
};
use obs_c_oracle::parity::cases;
use proptest::prelude::*;

#[test]
fn recorded_streams_match_oracle() {
    for (name, stream) in STREAMS {
        for packet in temporal_units(stream).into_iter().chain([stream]) {
            // a later unit has no sequence header, the whole stream has one
            assert!(header_matches_oracle(packet), "{name}");
            packet_matches_oracle(packet);
        }
    }
}

/// Every cut and every single wrong bit in the first bytes of each stream.
#[test]
fn damaged_streams_match_oracle() {
    for (name, stream) in STREAMS {
        let head = &stream[..40];
        for len in 0..stream.len() {
            if len < 60 || len % 61 == 0 {
                header_matches_oracle(&stream[..len]);
                packet_matches_oracle(&stream[..len]);
            }
        }
        for bit in 0..head.len() * 8 {
            // also with the damaged sequence header as the last OBU
            for data in [stream, &stream[..2 + 2 + usize::from(stream[3])]] {
                let mut damaged = data.to_vec();
                if let Some(byte) = damaged.get_mut(bit / 8) {
                    *byte ^= 0x80 >> (bit % 8);
                }
                assert!(header_matches_oracle(&damaged), "{name} bit {bit}");
                packet_matches_oracle(&damaged);
            }
        }
    }
}

/// `sequence_header_obu()`, AV1 5.5.1.
fn sequence_header(c: &mut Choices) -> Vec<u8> {
    let mut w = BitWriter::default();
    let profile = u32::from(c.byte() % if c.rarely(9) { 8 } else { 3 });
    w.bits(3, profile);
    w.flag(c.flag());
    let reduced = w.flag(c.rarely(5));
    if reduced {
        w.bits(5, c.word());
    } else {
        let mut decoder_model = None;
        if w.flag(c.flag()) {
            w.bits(32, c.word());
            w.bits(32, c.word());
            if w.flag(c.flag()) {
                let zeros = if c.rarely(9) {
                    32
                } else {
                    u32::from(c.byte() % 32)
                };
                w.bits(zeros, 0);
                w.flag(true);
                if zeros < 32 {
                    w.bits(zeros, c.word());
                }
            }
            if w.flag(c.flag()) {
                let length = u32::from(c.byte() % 32);
                w.bits(5, length);
                w.bits(32, c.word());
                w.bits(10, c.word());
                decoder_model = Some(length + 1);
            }
        }
        let display_delay = w.flag(c.flag());
        let points = if c.rarely(9) {
            31
        } else {
            u32::from(c.byte() % 4)
        };
        w.bits(5, points);
        for _ in 0..=points {
            w.bits(12, c.word());
            let level = u32::from(c.byte() % 32);
            w.bits(5, level);
            if level > 7 {
                w.flag(c.flag());
            }
            if let Some(length) = decoder_model
                && w.flag(c.flag())
            {
                w.bits(length, c.word());
                w.bits(length, c.word());
                w.flag(c.flag());
            }
            if display_delay && w.flag(c.flag()) {
                w.bits(4, c.word());
            }
        }
    }
    let (width_bits, height_bits) = (u32::from(c.byte() % 16), u32::from(c.byte() % 16));
    w.bits(4, width_bits);
    w.bits(4, height_bits);
    w.bits(width_bits + 1, c.word());
    w.bits(height_bits + 1, c.word());
    if !reduced && w.flag(c.flag()) {
        w.bits(7, c.word());
    }
    w.bits(3, c.word());
    if !reduced {
        w.bits(4, c.word());
        let order_hint = w.flag(c.flag());
        if order_hint {
            w.bits(2, c.word());
        }
        let screen_content = w.flag(c.flag()) || w.flag(c.flag());
        if screen_content && !w.flag(c.flag()) {
            w.flag(c.flag());
        }
        if order_hint {
            w.bits(3, c.word());
        }
    }
    w.bits(3, c.word());
    color_config(&mut w, c, profile);
    w.flag(c.flag());
    if c.rarely(9) {
        w.bits(3, c.word()); // more than the C reads: refused
    }
    w.trailing_bits();
    w.bytes.extend(vec![0; usize::from(c.byte() % 3)]);
    w.bytes
}

fn color_config(w: &mut BitWriter, c: &mut Choices, profile: u32) {
    let high = w.flag(c.flag());
    let twelve = profile == 2 && high && w.flag(c.flag());
    let mono = profile != 1 && w.flag(c.rarely(4));
    let mut color = [2; 3];
    if w.flag(c.flag()) {
        color = if c.flag() {
            [1, 13, 0]
        } else {
            [c.byte(), c.byte(), c.byte()]
        };
        for value in color {
            w.bits(8, u32::from(value));
        }
    }
    if mono {
        w.flag(c.flag());
        return;
    }
    if color != [1, 13, 0] {
        w.flag(c.flag());
        let (x, y) = match profile {
            0 => (true, true),
            1 => (false, false),
            _ if twelve => {
                let x = w.flag(c.flag());
                (x, x && w.flag(c.flag()))
            }
            _ => (true, false),
        };
        if x && y {
            w.bits(2, c.word());
        }
    }
    w.flag(c.flag());
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(cases(4096)))]

    #[test]
    fn generated_sequence_headers_match_oracle(
        entropy in prop::collection::vec(any::<u8>(), 0..400),
        others in prop::collection::vec(
            (prop_oneof![3 => 2u8..9, 1 => 0u8..16], prop::collection::vec(any::<u8>(), 0..20), 0u8..8),
            0..4,
        ),
        at in 0usize..4,
        size_field in 0u8..8,
        cut in prop_oneof![9 => Just(0usize), 1 => 0usize..30],
    ) {
        let mut c = Choices(&entropy);
        let mut obus: Vec<_> = others
            .iter()
            .map(|(kind, payload, size_field)| obu(*kind, payload, *size_field))
            .collect();
        obus.insert(at.min(obus.len()), obu(1, &sequence_header(&mut c), size_field));
        let mut data = obus.concat();
        data.truncate(data.len() - cut.min(data.len()));
        header_matches_oracle(&data);
        packet_matches_oracle(&data);
    }

    #[test]
    fn arbitrary_obus_match_oracle(
        obus in prop::collection::vec(
            (0u8..16, prop::collection::vec(any::<u8>(), 0..30), 0u8..8),
            0..10,
        ),
        flips in prop::collection::vec((any::<prop::sample::Index>(), any::<u8>()), 0..3),
    ) {
        let mut data: Vec<u8> = obus
            .iter()
            .flat_map(|(kind, payload, size_field)| obu(*kind, payload, *size_field))
            .collect();
        for (at, value) in flips {
            if !data.is_empty() {
                let at = at.index(data.len());
                data[at] = value;
            }
        }
        header_matches_oracle(&data);
        packet_matches_oracle(&data);
    }

    #[test]
    fn arbitrary_bytes_match_oracle(data in prop::collection::vec(any::<u8>(), 0..64)) {
        header_matches_oracle(&data);
        packet_matches_oracle(&data);
    }
}
