//! Tier 3 for the DMA-BUF modifiers a PipeWire video stream offers: the Rust
//! against the original `drm_format_available` and
//! `remove_modifier_from_format` (`obs-c-oracle/legacy/linux-pipewire-modifiers.h`).

use obs_linux_pipewire::modifiers::{MOD_INVALID, drm_format_available, remove};
use obs_linux_pipewire::video_view::Version;
use proptest::prelude::*;

/// No modifier left.
const NONE: [u64; 0] = [];

unsafe extern "C" {
    fn oracle_pipewire_drm_format_available(format: u32, formats: *mut u32, n: usize) -> bool;
    fn oracle_pipewire_modifiers_remove(
        modifiers: *mut u64,
        n: usize,
        modifier: u64,
        server: *const Version,
    ) -> usize;
}

fn oracle_available(format: u32, formats: &[u32]) -> bool {
    let mut formats = formats.to_vec();
    // SAFETY: `formats` holds `len` values; the original only reads them.
    unsafe { oracle_pipewire_drm_format_available(format, formats.as_mut_ptr(), formats.len()) }
}

/// What the original leaves of `list`. It corrupts lists of fewer than two
/// modifiers from a server before 0.3.40, so those are never passed.
fn oracle_removed(list: &[u64], modifier: u64, server: &Version) -> Vec<u64> {
    let mut list = list.to_vec();
    // SAFETY: `list` holds `len` values and the oracle writes back at most
    // as many.
    let kept = unsafe {
        oracle_pipewire_modifiers_remove(list.as_mut_ptr(), list.len(), modifier, server)
    };
    assert_ne!(
        kept,
        usize::MAX,
        "the original changed another format's list"
    );
    list.truncate(kept);
    list
}

fn rust_removed(list: &[u64], modifier: u64, server: &Version) -> Vec<u64> {
    let mut list = list.to_vec();
    let kept = remove(&mut list, modifier, server);
    list.truncate(kept);
    list
}

const POOL: [u64; 5] = [
    0,
    MOD_INVALID,
    0x0100_0000_0000_0001,
    0x0100_0000_0000_0002,
    0x0300_0000_0000_0010,
];

fn modifier() -> impl Strategy<Value = u64> {
    prop_oneof![
        4 => proptest::sample::select(&POOL[..]),
        1 => any::<u64>(),
    ]
}

fn version() -> impl Strategy<Value = Version> {
    (
        prop_oneof![Just(0), Just(1), any::<i32>()],
        prop_oneof![Just(3), Just(4), any::<i32>()],
        prop_oneof![Just(39), Just(40), Just(41), any::<i32>()],
    )
        .prop_map(|(major, minor, micro)| Version {
            major,
            minor,
            micro,
        })
}

fn at_least_0_3_40(v: &Version) -> bool {
    (v.major, v.minor, v.micro) >= (0, 3, 40)
}

#[test]
fn the_failed_modifier_goes_as_in_the_original_on_a_new_server() {
    let new = Version {
        major: 0,
        minor: 3,
        micro: 40,
    };
    let list = [POOL[2], POOL[0], POOL[3], POOL[0], MOD_INVALID];
    for modifier in POOL {
        assert_eq!(
            rust_removed(&list, modifier, &new),
            oracle_removed(&list, modifier, &new),
            "{modifier:#x}"
        );
    }
    assert_eq!(oracle_removed(&[], 0, &new), rust_removed(&[], 0, &new));
}

#[test]
fn an_old_server_drops_the_last_modifier_the_original_kept() {
    // Intentional difference (#7694): the original kept the last one.
    let old = Version {
        major: 0,
        minor: 3,
        micro: 39,
    };
    let list = [POOL[2], POOL[3], MOD_INVALID];
    assert_eq!(oracle_removed(&list, POOL[2], &old), [MOD_INVALID]);
    assert_eq!(rust_removed(&list, POOL[2], &old), NONE);
}

proptest! {
    #[test]
    fn a_drm_format_is_available_as_in_the_original(
        format in prop_oneof![0u32..4, any::<u32>()],
        formats in proptest::collection::vec(prop_oneof![0u32..4, any::<u32>()], 0..8),
    ) {
        prop_assert_eq!(drm_format_available(format, &formats), oracle_available(format, &formats));
    }

    #[test]
    fn the_modifiers_left_match_the_original(
        list in proptest::collection::vec(modifier(), 0..10),
        modifier in modifier(),
        server in version(),
    ) {
        let rust = rust_removed(&list, modifier, &server);
        if at_least_0_3_40(&server) {
            prop_assert_eq!(rust, oracle_removed(&list, modifier, &server));
        } else {
            prop_assert!(rust.is_empty());
            if list.len() >= 2 {
                prop_assert_eq!(oracle_removed(&list, modifier, &server), vec![*list.last().unwrap()]);
            }
        }
    }
}
