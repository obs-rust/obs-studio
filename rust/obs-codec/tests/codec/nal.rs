//! Tier 1: safe-API tests mirroring `test/cmocka/test_nal.c`.

use obs_c_oracle as _;
use obs_codec::nal::find_startcode;
use proptest as _;

#[test]
fn three_byte_code_at_start() {
    assert_eq!(find_startcode(&[0, 0, 1, 0x65, 0xaa]), 0);
}

#[test]
fn four_byte_code_is_found_at_its_first_zero() {
    assert_eq!(find_startcode(&[0, 0, 0, 1, 0x67, 0xaa]), 0);
    assert_eq!(find_startcode(&[0x11, 0x22, 0, 0, 0, 1, 0x41]), 2);
}

#[test]
fn code_after_payload() {
    assert_eq!(find_startcode(&[0x11, 0x22, 0x33, 0, 0, 1, 0x41, 0x42]), 3);
}

#[test]
fn only_one_extra_zero_is_folded_in() {
    assert_eq!(find_startcode(&[0x11, 0, 0, 0, 0, 1, 0x41, 0x42]), 2);
}

#[test]
fn no_code_returns_len() {
    let data = [0x11, 0, 0x22, 0, 0, 0x33, 1, 0];
    assert_eq!(find_startcode(&data), data.len());
    assert_eq!(find_startcode(&[]), 0);
    assert_eq!(find_startcode(&[0, 0]), 2);
}

#[test]
fn code_must_not_end_the_buffer() {
    assert_eq!(find_startcode(&[0x11, 0x22, 0, 0, 1, 0x65]), 2);
    assert_eq!(find_startcode(&[0x11, 0x22, 0, 0, 1]), 5);
    assert_eq!(find_startcode(&[0, 0, 1]), 3);
}

/// Exercise every byte of a bulk vector block, including the two positions
/// straddling its end. The same test also pins the portable fallback on
/// hosts without AVX2, and the C rule excluding a trailing three-byte code.
#[test]
fn bulk_startcode_positions_match_byte_reference() {
    fn reference(data: &[u8]) -> usize {
        let pos = (0..data.len().saturating_sub(3))
            .find(|&i| data[i..i + 3] == [0, 0, 1])
            .unwrap_or(data.len());
        if pos > 0 && pos < data.len() && data[pos - 1] == 0 {
            pos - 1
        } else {
            pos
        }
    }

    for offset in [0, 1, 7, 15, 31, 63] {
        let mut storage = vec![0x55; offset + 513];
        let data = &mut storage[offset..];
        // Adjacent zeros followed by another byte must not report a hit.
        for at in (16..data.len() - 3).step_by(7) {
            data[at..at + 3].copy_from_slice(&[0, 0, 3]);
        }
        assert_eq!(find_startcode(data), data.len());

        // A later valid start code must not obscure the first one.
        data[480..484].copy_from_slice(&[0, 0, 1, 0x65]);
        for at in 32..160 {
            let old: [u8; 4] = data[at - 1..at + 3].try_into().unwrap();
            for leading in [0, 0x55] {
                data[at - 1..at + 3].copy_from_slice(&[leading, 0, 0, 1]);
                assert_eq!(
                    find_startcode(data),
                    reference(data),
                    "offset={offset}, at={at}"
                );
            }
            data[at - 1..at + 3].copy_from_slice(&old);
        }

        data.fill(0x55);
        let end = data.len();
        data[end - 3..].copy_from_slice(&[0, 0, 1]);
        assert_eq!(find_startcode(data), end);
        data[end - 4..].copy_from_slice(&[0, 0, 1, 0x65]);
        assert_eq!(find_startcode(data), end - 4);

        let mut state = 0x1234_5678_u32;
        for _ in 0..32 {
            for byte in &mut *data {
                state ^= state << 13;
                state ^= state >> 17;
                state ^= state << 5;
                *byte = (state % 16) as u8;
            }
            assert_eq!(find_startcode(data), reference(data));
        }
    }
}
