//! Tier 1 for the DMA-BUF modifiers a PipeWire video stream offers: the DRM
//! formats the GPU imports and the modifiers a format keeps after an import
//! failed.

use obs_linux_pipewire::modifiers::{MOD_INVALID, drm_format_available, remove};
use obs_linux_pipewire::video_view::Version;

/// No modifier left.
const NONE: [u64; 0] = [];

const NEW: Version = Version {
    major: 0,
    minor: 3,
    micro: 40,
};
const OLD: Version = Version {
    major: 0,
    minor: 3,
    micro: 39,
};

const LINEAR: u64 = 0;
const X_TILED: u64 = 0x0100_0000_0000_0001;
const Y_TILED: u64 = 0x0100_0000_0000_0002;

fn removed(list: &[u64], modifier: u64, server: &Version) -> Vec<u64> {
    let mut list = list.to_vec();
    let kept = remove(&mut list, modifier, server);
    assert!(kept <= list.len());
    list.truncate(kept);
    list
}

#[test]
fn a_drm_format_is_available_only_when_the_gpu_lists_it() {
    const AR24: u32 = 0x3432_5241;
    const XR24: u32 = 0x3432_5258;
    assert!(drm_format_available(AR24, &[XR24, AR24]));
    assert!(drm_format_available(XR24, &[XR24]));
    assert!(!drm_format_available(AR24, &[XR24]));
    assert!(!drm_format_available(AR24, &[]));
    assert!(!drm_format_available(0, &[]));
}

#[test]
fn a_new_server_drops_every_copy_of_the_failed_modifier_and_keeps_the_order() {
    let list = [X_TILED, LINEAR, Y_TILED, LINEAR, MOD_INVALID];
    assert_eq!(
        removed(&list, LINEAR, &NEW),
        [X_TILED, Y_TILED, MOD_INVALID]
    );
    assert_eq!(
        removed(&list, MOD_INVALID, &NEW),
        [X_TILED, LINEAR, Y_TILED, LINEAR]
    );
    assert_eq!(removed(&list, 42, &NEW), list);
    assert_eq!(removed(&[LINEAR, LINEAR], LINEAR, &NEW), NONE);
    assert_eq!(removed(&[], LINEAR, &NEW), NONE);
}

#[test]
fn newer_servers_than_0_3_40_also_drop_only_the_failed_modifier() {
    for server in [
        NEW,
        Version {
            major: 0,
            minor: 4,
            micro: 0,
        },
        Version {
            major: 1,
            minor: 0,
            micro: 0,
        },
    ] {
        assert_eq!(removed(&[X_TILED, LINEAR], X_TILED, &server), [LINEAR]);
    }
}

#[test]
fn an_old_server_drops_every_modifier_of_the_format() {
    // The C erased the range [0, num - 1) and kept the last modifier, the
    // implicit one, so the format was offered with it again and the next
    // import failed the same way (#7694).
    let list = [X_TILED, Y_TILED, MOD_INVALID];
    assert_eq!(removed(&list, X_TILED, &OLD), NONE);
    assert_eq!(removed(&list, 42, &OLD), NONE);
    assert_eq!(removed(&[X_TILED, Y_TILED], Y_TILED, &OLD), NONE);
    let unknown = Version::default();
    assert_eq!(removed(&list, X_TILED, &unknown), NONE);
}

#[test]
fn an_old_server_drops_a_single_modifier_too() {
    // The C erased the range [0, 0), which its darray asserts against, and
    // kept offering the modifier that had just failed.
    assert_eq!(removed(&[MOD_INVALID], MOD_INVALID, &OLD), NONE);
    assert_eq!(removed(&[LINEAR], X_TILED, &OLD), NONE);
}

#[test]
fn an_old_server_leaves_an_empty_list_empty() {
    // The C erased the range [0, SIZE_MAX): a write through the list's NULL
    // array, or a modifier read from before it (#7694).
    assert_eq!(removed(&[], LINEAR, &OLD), NONE);
    assert_eq!(removed(&[], MOD_INVALID, &OLD), NONE);
}
