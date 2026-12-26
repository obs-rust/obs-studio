//! The Rust codec headers and AV1 packets against the original C, for one
//! input: Tier 3 (`hevc_parity`, `av1_parity`) and the fuzz targets
//! (`rust/obs-codec/fuzz`) make the inputs.
//!
//! Intentional differences, and the only inputs left out:
//!
//! - HEVC: where the C reads past the 64 zeros behind its copy of a unit, or
//!   shifts by a width out of range (`Refusal::Undefined`), the Rust refuses
//!   the unit. This needs a cut or broken parameter set.
//! - HEVC: empty data stops the C in `bmalloc(0)`; the Rust returns an empty
//!   header.
//! - HEVC: with `fixed_pic_rate_general_flag` in the HRD parameters of an SPS,
//!   the C reads the rest of them one field off (#7863). Where that changes
//!   the result, the C is compared with [`original_configuration_record`],
//!   the Rust reading as the C does, and the input does not count as compared.
//! - AV1: the C never returns from a sequence header that ends inside
//!   `num_ticks_per_picture_minus_1` with zeros behind it
//!   ([`original_hangs`], #7865). The Rust refuses it.
//!
//! The AV1 C also reads up to 2 bytes past a cut OBU, and one past a frame OBU
//! without a payload at the end of a packet. Its result does not depend on
//! them, except for that frame's rating. It gets a buffer with bytes behind the
//! data that leave the rating as it is, which is what the Rust does.

use super::collect::{HevcHeader, collect_av1_header, collect_av1_packet, collect_hevc_header};
use obs_outputs::ffi::{obs_outputs_av1_header, obs_outputs_av1_packet, obs_outputs_hevc_header};
use obs_outputs::hevc::{NoRecord, Refusal, configuration_record, original_configuration_record};

unsafe extern "C" {
    fn oracle_outputs_hevc_header(
        data: *const u8,
        size: usize,
        out: *mut u8,
        capacity: usize,
        has_header: *mut bool,
    ) -> usize;
    fn oracle_outputs_av1_header(
        data: *const u8,
        size: usize,
        out: *mut u8,
        capacity: usize,
    ) -> usize;
    fn oracle_outputs_av1_packet(
        data: *const u8,
        size: usize,
        keyframe: *mut bool,
        priority: *mut i32,
        out: *mut u8,
        capacity: usize,
    ) -> usize;
}

/// Compares both sides, unless the C has no defined result or stops.
pub fn hevc_header_matches(data: &[u8]) -> bool {
    hevc_header_matches_with(data, oracle_outputs_hevc_header)
}

/// [`hevc_header_matches`] with `oracle` as the C. Where the C, read in its
/// own order, has no defined result, `oracle` is never called.
pub fn hevc_header_matches_with(data: &[u8], oracle: HevcHeader) -> bool {
    if data.is_empty() {
        return false;
    }
    let as_original = original_configuration_record(data);
    if let Err(NoRecord {
        refusal: Refusal::Undefined,
        ..
    }) = as_original
    {
        return false;
    }
    let differs = configuration_record(data) != as_original;
    let original = collect_hevc_header(data, oracle);
    if differs {
        // #7863: only the reading of the HRD parameters differs
        let as_original = match as_original {
            Ok(record) => (record.len(), Some(record.into_owned())),
            Err(NoRecord { size, .. }) => (size, None),
        };
        assert_eq!(as_original, original, "{data:02x?}");
        return false;
    }
    let rust = collect_hevc_header(data, obs_outputs_hevc_header);
    assert_eq!(rust, original, "{data:02x?}");
    true
}

/// Whether the C's `uvlc()` never ends on a sequence header in `data`. Its
/// reader stops 8 bits past the end of the header and gives the bit there
/// again and again; `uvlc()` ends only at a one, or exactly at the end.
fn original_hangs(data: &[u8]) -> bool {
    /// Where `uvlc()` starts, if there is one.
    const START: usize = 3 + 1 + 1 + 1 + 64 + 1;
    let bit = |bytes: &[u8], at: usize| {
        // the ones behind the data, see `padded`
        bytes.get(at / 8).copied().unwrap_or(0xff) >> (7 - at % 8) & 1
    };

    let mut rest = data;
    while let [header, ..] = *rest {
        let mut at = 1 + usize::from(header >> 2 & 1);
        let mut size = rest.len().saturating_sub(at);
        if header >> 1 & 1 != 0 {
            let mut shift = 0;
            size = 0;
            while let Some(byte) = rest.get(at).filter(|_| shift < 56) {
                size |= usize::from(byte & 0x7f) << shift;
                shift += 7;
                at += 1;
                if byte & 0x80 == 0 {
                    break;
                }
            }
        }
        let (Some(payload), true) = (rest.get(at..at + size), header >> 7 == 0) else {
            return false;
        };
        if header >> 3 & 15 == 1
            && let Some(last) = payload.iter().rposition(|&byte| byte != 0)
        {
            let end = last * 8 + 7 - payload[last].trailing_zeros() as usize;
            let read = |position: usize| bit(&rest[at..], position.min(end + 8));
            if end < START
                && (read(4), read(5), read(START - 1)) == (0, 1, 1)
                && (START.min(end + 8)..=end + 8).all(|position| read(position) == 0)
            {
                return true;
            }
        }
        rest = &rest[at + size..];
    }
    false
}

/// `data` with bytes behind it that the C may read.
fn padded(data: &[u8]) -> Vec<u8> {
    [data, &[0xff; 16]].concat()
}

/// Compares both sides, unless the C hangs.
pub fn av1_header_matches(data: &[u8]) -> bool {
    if original_hangs(data) {
        assert_eq!(collect_av1_header(data, obs_outputs_av1_header), None);
        return false;
    }
    let rust = collect_av1_header(data, obs_outputs_av1_header);
    let padded = padded(data);
    let original = collect_av1_header(&padded[..data.len()], oracle_outputs_av1_header);
    assert_eq!(rust, original, "{data:02x?}");
    true
}

pub fn av1_packet_matches(data: &[u8]) {
    let padded = padded(data);
    for keyframe in [false, true] {
        for priority in [0, 1, -1] {
            let rust = collect_av1_packet(data, keyframe, priority, obs_outputs_av1_packet);
            let original = collect_av1_packet(
                &padded[..data.len()],
                keyframe,
                priority,
                oracle_outputs_av1_packet,
            );
            assert_eq!(rust, original, "{data:02x?} {keyframe} {priority}");
        }
    }
}
