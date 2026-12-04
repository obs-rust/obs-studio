//! Tier 3: the verbatim C `obs_sceneitem_set_info2` against the Rust export,
//! over whole real items, the same item fields lock, and recording stand-ins
//! for the scene calls it makes (the position, size and scale conversions
//! and the transform update), each logged with whether the parent's video
//! mutex was held and every field the setter stores at that moment. No
//! intentional differences.
use obs_c_oracle as _;
use obs_scene::ffi::{
    item_bounds_getters::SceneItemPrefix, item_set_info2::obs_sceneitem_set_info2,
    transform_states::TransformInfo,
};
use proptest::prelude::*;

type Setter = unsafe extern "C" fn(*mut SceneItemPrefix, *const TransformInfo);

unsafe extern "C" {
    fn oracle_scene_set_info2_probe(rust: Setter, info: *const TransformInfo, flags: u32) -> u32;
    fn oracle_scene_set_info2_null(rust: Setter) -> u32;
    fn oracle_scene_set_info2_concurrent(rust: Setter) -> u32;
}

/// `flags` as the oracle's probe: a parent, absolute coordinates, the lock
/// already held, a group parent.
fn check(info: &TransformInfo, flags: u32) {
    // SAFETY: C owns complete live items and their parent, and calls both
    // setters on its own copies of `info` under the original contract.
    let result = unsafe { oracle_scene_set_info2_probe(obs_sceneitem_set_info2, info, flags) };
    assert_eq!(
        result,
        0,
        "flags={flags:#b} pos={:x?} rot={:#x} scale={:x?} align={:#x} type={:#x} bounds_align={:#x} bounds={:x?} crop={}",
        info.pos.map(f32::to_bits),
        info.rot.to_bits(),
        info.scale.map(f32::to_bits),
        info.alignment,
        info.bounds_type,
        info.bounds_alignment,
        info.bounds.map(f32::to_bits),
        info.crop_to_bounds,
    );
}

const FLOATS: [u32; 10] = [
    0,
    0x8000_0000,
    0x3f80_0000,
    0xbf80_0000,
    0x7f80_0000,
    0xff80_0000,
    0x7fc0_1234,
    0xffc0_5678,
    1,
    0x7f7f_ffff,
];
const BOUNDS_TYPES: [u32; 11] = [0, 1, 2, 3, 4, 5, 6, 7, 0x8000_0000, 0x7fff_ffff, u32::MAX];

fn floats(x: u32, y: u32) -> [f32; 2] {
    [f32::from_bits(x), f32::from_bits(y)]
}

/// Every pair of edge floats for the scale (finite or not), the other fields
/// from the same edges, every bounds type, on every flag combination.
#[test]
fn characterized_edges() {
    let n = FLOATS.len();
    for flags in 0..16 {
        for i in 0..n {
            for j in 0..n {
                let info = TransformInfo {
                    pos: floats(FLOATS[i], FLOATS[(i + 1) % n]),
                    rot: f32::from_bits(FLOATS[(i + 2) % n]),
                    scale: floats(FLOATS[i], FLOATS[j]),
                    alignment: u32::try_from(i).unwrap() * 0x0101_0101,
                    bounds_type: BOUNDS_TYPES[(i + j) % BOUNDS_TYPES.len()],
                    bounds_alignment: !u32::try_from(j).unwrap(),
                    bounds: floats(FLOATS[(i + 3) % n], FLOATS[(j + 4) % n]),
                    crop_to_bounds: (i + j) % 2 == 0,
                };
                check(&info, flags);
            }
        }
    }
}

fn float() -> impl Strategy<Value = f32> {
    prop_oneof![
        any::<u32>().prop_map(f32::from_bits),
        -4096.0f32..4096.0,
        proptest::sample::select(FLOATS.to_vec()).prop_map(f32::from_bits),
    ]
}

/// The fields of a `struct obs_transform_info`, in its order.
type Fields = ([f32; 2], f32, [f32; 2], u32, u32, u32, [f32; 2], bool);

fn fields() -> impl Strategy<Value = Fields> {
    (
        [float(), float()],
        float(),
        [float(), float()],
        any::<u32>(),
        prop_oneof![0..8u32, any::<u32>()],
        any::<u32>(),
        [float(), float()],
        any::<bool>(),
    )
}

fn info(fields: Fields) -> TransformInfo {
    let (pos, rot, scale, alignment, bounds_type, bounds_alignment, bounds, crop_to_bounds) =
        fields;
    TransformInfo {
        pos,
        rot,
        scale,
        alignment,
        bounds_type,
        bounds_alignment,
        bounds,
        crop_to_bounds,
    }
}

proptest! {
    #![proptest_config(ProptestConfig { cases: obs_c_oracle::parity::cases(256), failure_persistence: None, ..ProptestConfig::default() })]
    #[test]
    fn arbitrary_infos(fields in fields(), flags in 0..16u32) {
        check(&info(fields), flags);
    }
}

#[test]
fn parent_video_mutex_blocks_then_updates_after_store() {
    // SAFETY: C joins each worker before freeing its complete C-owned state.
    let result = unsafe { oracle_scene_set_info2_concurrent(obs_sceneitem_set_info2) };
    assert_eq!(result, 0, "{result:#x}");
}

/// The oracle swaps the global log handler, which other tests in this binary
/// would otherwise see, so this runs alone in a child process.
#[test]
fn null_item_or_info_does_nothing() {
    const CHILD: &str = "OBS_SCENE_SET_INFO2_LOG_CHILD";
    if std::env::var_os(CHILD).is_none() {
        let name = format!(
            "{}::null_item_or_info_does_nothing",
            module_path!().split_once("::").unwrap().1
        );
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .env(CHILD, "1")
            .args(["--exact", &name, "--nocapture"])
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(String::from_utf8_lossy(&output.stdout).contains("1 passed"));
        return;
    }
    // SAFETY: both setters are called with a NULL item or info, which both
    // accept, and with live C-owned items.
    assert_eq!(
        unsafe { oracle_scene_set_info2_null(obs_sceneitem_set_info2) },
        0
    );
}
