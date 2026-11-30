//! Tier 1 mirrors test_scene_item_set_info2.c: the NULL checks, every field
//! for absolute items bit for bit, the scale skipped unless both components
//! are finite, an out-of-range bounds type stored as `OBS_BOUNDS_NONE`, the
//! relative conversions on a 1920x1080 scene, and the order of lock, stores,
//! unlock and update. The conversions and the update stay C
//! (`obs-scene-item-set-info2-fields.c.h`, `do_update_transform`); the model
//! item follows them with `obs_scene::coords`, so each case keeps the C
//! test's checks.
use obs_graphics::vec2::Vec2;
use obs_scene::coords::{
    coords_keep_scale, item_relative_scale, pos_from_absolute, size_from_absolute,
};
use obs_scene::item_set_info2::{Axis, Conversion, Fields, Scalar, set_info2, should_set};

const EDGES: [u32; 10] = [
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

/// `enum obs_bounds_type` values as the C test passes them: the seven in the
/// enum, then `OBS_BOUNDS_MAX_ONLY + 1`, -1, `INT_MAX` and `INT_MIN` as the
/// enum's 32 bits.
const BOUNDS_TYPES: [u32; 11] = [
    0,
    1,
    2,
    3,
    4,
    5,
    6,
    7,
    u32::MAX,
    i32::MAX as u32,
    i32::MIN as u32,
];

/// The caller's `struct obs_transform_info`, floats as bits.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Info {
    pos: [u32; 2],
    rot: u32,
    scale: [u32; 2],
    alignment: u32,
    bounds_type: u32,
    bounds_alignment: u32,
    bounds: [u32; 2],
    crop_to_bounds: bool,
}

/// The item's parent, as `do_update_transform` sees it.
#[derive(Default, Clone, Copy, PartialEq, Eq, Debug)]
enum Parent {
    #[default]
    None,
    Scene,
    Group,
}

/// The stored fields of a model item.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Stored {
    pos: [u32; 2],
    rot: u32,
    scale: [u32; 2],
    align: u32,
    bounds_type: u32,
    bounds_align: u32,
    bounds: [u32; 2],
    crop_to_bounds: bool,
}

/// A model item and info: the fields the setter writes, what it reads, and
/// the calls it makes, with the stored fields at each conversion.
#[derive(Default)]
struct Item {
    info: Info,
    stored: Stored,
    absolute: bool,
    is_group: bool,
    is_scene: bool,
    canvas: [f32; 2],
    scale_ref_y: f32,
    parent: Parent,
    locked: bool,
    update_transform: bool,
    defer_update: i64,
    transforms: u32,
    calls: Vec<String>,
}

fn vec(bits: [u32; 2]) -> Vec2 {
    Vec2::new(f32::from_bits(bits[0]), f32::from_bits(bits[1]))
}

fn bits(v: Vec2) -> [u32; 2] {
    [v.x.to_bits(), v.y.to_bits()]
}

impl Item {
    fn call(&mut self, name: impl Into<String>) {
        self.calls.push(name.into());
    }
    fn field(&mut self, field: Conversion) -> ([u32; 2], &mut [u32; 2]) {
        match field {
            Conversion::Position => (self.info.pos, &mut self.stored.pos),
            Conversion::Bounds => (self.info.bounds, &mut self.stored.bounds),
            Conversion::Scale => (self.info.scale, &mut self.stored.scale),
        }
    }
}

impl Fields for Item {
    fn lock(&mut self) {
        assert!(!self.locked, "locked twice");
        self.locked = true;
        self.call("lock");
    }
    fn absolute_coordinates(&mut self) -> bool {
        assert!(self.locked, "absolute_coordinates read outside the lock");
        self.call("absolute");
        self.absolute
    }
    fn convert(&mut self, field: Conversion) {
        assert!(self.locked, "converted outside the lock");
        self.call(format!("convert {field:?}"));
        let [cx, cy] = self.canvas;
        let keep = coords_keep_scale(self.is_group, self.is_scene);
        let scale_ref_y = self.scale_ref_y;
        let (value, stored) = self.field(field);
        let v = vec(value);
        *stored = bits(match field {
            Conversion::Position => pos_from_absolute(v, cx, cy),
            Conversion::Bounds => size_from_absolute(v, cy),
            Conversion::Scale if keep => v,
            Conversion::Scale => item_relative_scale(v, cy, scale_ref_y),
        });
    }
    fn copy(&mut self, field: Conversion) {
        assert!(self.locked, "copied outside the lock");
        self.call(format!("copy {field:?}"));
        let (value, stored) = self.field(field);
        *stored = value;
    }
    fn scale(&mut self, axis: Axis) -> f32 {
        assert!(self.locked, "scale read outside the lock");
        self.call(format!("scale {axis:?}"));
        f32::from_bits(match axis {
            Axis::X => self.info.scale[0],
            Axis::Y => self.info.scale[1],
        })
    }
    fn copy_scalar(&mut self, field: Scalar) {
        assert!(self.locked, "stored outside the lock");
        self.call(format!("copy {field:?}"));
        match field {
            Scalar::Rotation => self.stored.rot = self.info.rot,
            Scalar::Alignment => self.stored.align = self.info.alignment,
            Scalar::BoundsAlignment => self.stored.bounds_align = self.info.bounds_alignment,
            Scalar::CropToBounds => self.stored.crop_to_bounds = self.info.crop_to_bounds,
        }
    }
    fn bounds_type(&mut self) -> u32 {
        assert!(self.locked, "bounds type read outside the lock");
        self.call("bounds_type");
        self.info.bounds_type
    }
    fn set_bounds_type(&mut self, kind: u32) {
        assert!(self.locked, "bounds type stored outside the lock");
        self.call(format!("set_bounds_type {kind}"));
        self.stored.bounds_type = kind;
    }
    fn unlock(&mut self) {
        assert!(self.locked, "unlocked without the lock");
        self.locked = false;
        self.call("unlock");
    }
    /// `do_update_transform`: no parent or a group marks the item; a scene
    /// updates it now, unless `update_item_transform` is deferred.
    fn update(&mut self) {
        assert!(!self.locked, "updated under the lock");
        self.call("update");
        match self.parent {
            Parent::None | Parent::Group => self.update_transform = true,
            Parent::Scene if self.defer_update > 0 => {}
            Parent::Scene => self.transforms += 1,
        }
    }
}

/// The C test's `valid_type`.
fn valid_type(kind: u32) -> u32 {
    if kind <= 6 { kind } else { 0 }
}

fn finite(scale: [u32; 2]) -> bool {
    f32::from_bits(scale[0]).is_finite() && f32::from_bits(scale[1]).is_finite()
}

/// `expected_absolute`.
fn expected_absolute(stored: Stored, info: &Info) -> Stored {
    Stored {
        pos: info.pos,
        bounds: info.bounds,
        scale: if finite(info.scale) {
            info.scale
        } else {
            stored.scale
        },
        rot: info.rot,
        align: info.alignment,
        bounds_type: valid_type(info.bounds_type),
        bounds_align: info.bounds_alignment,
        crop_to_bounds: info.crop_to_bounds,
    }
}

/// The calls the C makes, in its order.
fn expected_calls(absolute: bool, scale: [u32; 2], kind: u32) -> Vec<String> {
    let store = if absolute { "copy" } else { "convert" };
    let mut calls = vec![
        "lock".to_owned(),
        "absolute".to_owned(),
        format!("{store} Position"),
        format!("{store} Bounds"),
        "scale X".to_owned(),
    ];
    if f32::from_bits(scale[0]).is_finite() {
        calls.push("scale Y".to_owned());
        if f32::from_bits(scale[1]).is_finite() {
            calls.push(format!("{store} Scale"));
        }
    }
    calls.extend([
        "copy Rotation".to_owned(),
        "copy Alignment".to_owned(),
        "bounds_type".to_owned(),
        format!("set_bounds_type {}", valid_type(kind)),
        "copy BoundsAlignment".to_owned(),
        "copy CropToBounds".to_owned(),
        "unlock".to_owned(),
        "update".to_owned(),
    ]);
    calls
}

/// `null_arguments`: only a live item and a live info are set.
#[test]
fn a_null_item_or_info_does_nothing() {
    assert!(!should_set(false, false));
    assert!(!should_set(false, true));
    assert!(!should_set(true, false));
    assert!(should_set(true, true));
}

/// `absolute_every_field`: every field bit for bit, every pair of edges for
/// the scale, every bounds type, detached and in a group.
#[test]
fn absolute_items_store_every_field() {
    let n = EDGES.len();
    for parent in [Parent::None, Parent::Group] {
        for i in 0..n {
            for j in 0..n {
                let info = Info {
                    pos: [EDGES[i], EDGES[(i + 1) % n]],
                    rot: EDGES[(i + 2) % n],
                    scale: [EDGES[i], EDGES[j]],
                    alignment: u32::try_from(i).unwrap() * 0x0101_0101,
                    bounds_type: BOUNDS_TYPES[(i + j) % BOUNDS_TYPES.len()],
                    bounds_alignment: !u32::try_from(j).unwrap(),
                    bounds: [EDGES[(i + 3) % n], EDGES[(j + 4) % n]],
                    crop_to_bounds: j % 2 == 0,
                };
                let before = Stored {
                    pos: [0xa5a5_a5a5; 2],
                    rot: 0xa5a5_a5a5,
                    scale: [0xa5a5_a5a5; 2],
                    align: 0xa5a5_a5a5,
                    bounds_type: 0xa5a5_a5a5,
                    bounds_align: 0xa5a5_a5a5,
                    bounds: [0xa5a5_a5a5; 2],
                    crop_to_bounds: i % 2 == 1,
                };
                let mut item = Item {
                    info,
                    stored: before,
                    absolute: true,
                    parent,
                    ..Item::default()
                };
                set_info2(&mut item);
                assert_eq!(item.stored, expected_absolute(before, &info), "{i} {j}");
                assert_eq!(item.info, info, "the info is only read");
                assert!(item.update_transform);
                assert!(!item.locked);
                assert_eq!(
                    item.calls,
                    expected_calls(true, info.scale, info.bounds_type),
                    "{i} {j}"
                );
            }
        }
    }
}

/// `bounds_type_range`: the seven types in the enum are kept, the rest are
/// `OBS_BOUNDS_NONE`.
#[test]
fn a_bounds_type_outside_the_enum_is_none() {
    for kind in BOUNDS_TYPES
        .into_iter()
        .chain([8, 0x8000_0000, 0xffff_fff9])
    {
        let mut item = Item {
            info: Info {
                bounds_type: kind,
                ..Info::default()
            },
            absolute: true,
            stored: Stored {
                bounds_type: 1,
                ..Stored::default()
            },
            ..Item::default()
        };
        set_info2(&mut item);
        assert_eq!(
            item.stored.bounds_type,
            if kind <= 6 { kind } else { 0 },
            "{kind:#x}"
        );
    }
}

/// `update_paths`: the update after the unlock; unchanged values still
/// update, and a scene item updates at once unless deferred.
#[test]
fn the_update_follows_the_parent_and_the_defer_count() {
    for parent in [Parent::None, Parent::Group, Parent::Scene] {
        for defer in [-1, 0, 1, 3] {
            let info = Info {
                pos: bits(Vec2::new(12.0, -4.5)),
                scale: bits(Vec2::new(2.0, 0.5)),
                bounds: bits(Vec2::new(64.0, 32.0)),
                rot: 90.0f32.to_bits(),
                alignment: 1 | 4,
                bounds_type: 0,
                bounds_alignment: 2,
                crop_to_bounds: true,
            };
            let mut item = Item {
                info,
                absolute: true,
                parent,
                defer_update: defer,
                stored: Stored {
                    scale: bits(Vec2::new(1.0, 1.0)),
                    ..Stored::default()
                },
                ..Item::default()
            };
            for _ in 0..2 {
                item.update_transform = false;
                item.transforms = 0;
                set_info2(&mut item);
                assert_eq!(item.stored.pos, info.pos);
                assert_eq!(item.stored.scale, info.scale);
                assert_eq!(item.stored.bounds, info.bounds);
                assert_eq!(item.stored.rot, info.rot);
                assert_eq!(item.stored.align, 1 | 4);
                assert_eq!(item.stored.bounds_align, 2);
                assert!(item.stored.crop_to_bounds);
                assert_eq!(item.defer_update, defer);
                assert_eq!(item.update_transform, parent != Parent::Scene);
                let immediate = parent == Parent::Scene && defer <= 0;
                assert_eq!(item.transforms, u32::from(immediate));
                assert!(!item.locked);
                assert_eq!(item.calls.last().map(String::as_str), Some("update"));
            }
        }
    }
}

/// `relative_conversion`: pos (1230, 810) is (0.5, 0.5), bounds (540, -270)
/// are (1, -0.5), the scale (-2, 0.5) doubles for a plain item and is kept
/// for a group or a nested scene; a non-finite component keeps the scale.
#[test]
fn relative_items_convert_position_bounds_and_finite_scales() {
    let scale_y = [0x3f00_0000, 0x7f80_0000, 0xff80_0000, 0x7fc0_1234];
    for (is_group, is_scene) in [(false, false), (false, true), (true, false), (true, true)] {
        for (s, value) in scale_y.into_iter().enumerate() {
            for swap in [false, true] {
                let two = (-2.0f32).to_bits();
                let info = Info {
                    pos: bits(Vec2::new(1230.0, 810.0)),
                    bounds: bits(Vec2::new(540.0, -270.0)),
                    scale: if swap { [value, two] } else { [two, value] },
                    rot: (-45.5f32).to_bits(),
                    alignment: 5,
                    bounds_type: 2,
                    bounds_alignment: 10,
                    crop_to_bounds: true,
                };
                let mut item = Item {
                    info,
                    is_group,
                    is_scene,
                    canvas: [1920.0, 1080.0],
                    scale_ref_y: 2160.0,
                    parent: Parent::Scene,
                    defer_update: 1,
                    stored: Stored {
                        scale: bits(Vec2::new(7.0, -7.0)),
                        ..Stored::default()
                    },
                    ..Item::default()
                };
                set_info2(&mut item);
                assert_eq!(item.stored.pos, bits(Vec2::new(0.5, 0.5)));
                assert_eq!(item.stored.bounds, bits(Vec2::new(1.0, -0.5)));
                let expected = if s == 0 {
                    let factor = if is_group || is_scene { 1.0 } else { 2.0 };
                    let (x, y) = if swap { (0.5, -2.0) } else { (-2.0, 0.5) };
                    Vec2::new(x * factor, y * factor)
                } else {
                    Vec2::new(7.0, -7.0)
                };
                assert_eq!(
                    item.stored.scale,
                    bits(expected),
                    "{is_group} {is_scene} {s} {swap}"
                );
                assert_eq!(item.stored.rot, (-45.5f32).to_bits());
                assert_eq!(item.stored.align, 5);
                assert_eq!(item.stored.bounds_type, 2);
                assert_eq!(item.stored.bounds_align, 10);
                assert!(item.stored.crop_to_bounds);
                assert_eq!(item.defer_update, 1);
                assert!(!item.update_transform);
                assert_eq!(item.transforms, 0);
                assert_eq!(
                    item.calls,
                    expected_calls(false, info.scale, info.bounds_type)
                );
            }
        }
    }
}

/// `parent_video_mutex`: every read of the item or the info and every store
/// happens between the lock and the unlock, and the update after it (the
/// model asserts the lock state at each call).
#[test]
fn every_store_is_under_the_lock_and_the_update_after_it() {
    for absolute in [false, true] {
        let mut item = Item {
            info: Info {
                scale: bits(Vec2::new(2.0, 2.0)),
                bounds_type: 1,
                crop_to_bounds: true,
                ..Info::default()
            },
            absolute,
            canvas: [1920.0, 1080.0],
            scale_ref_y: 1080.0,
            parent: Parent::Group,
            ..Item::default()
        };
        set_info2(&mut item);
        assert_eq!(item.calls.first().map(String::as_str), Some("lock"));
        let unlock = item.calls.iter().position(|c| c == "unlock").unwrap();
        assert_eq!(&item.calls[unlock..], ["unlock", "update"]);
        assert_eq!(item.stored.bounds_type, 1);
        assert!(item.stored.crop_to_bounds);
        assert!(item.update_transform);
    }
}
