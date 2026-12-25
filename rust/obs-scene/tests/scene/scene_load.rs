//! Tier 1 mirrors test_scene_load.c through the safe core. The model is a
//! set of data objects and arrays with reference counts (user values and
//! defaults, as `obs_data` keeps them), sources found by name or uuid with
//! reference counts, scenes (their items, size, custom-size flag, id
//! counter and coordinates mode) and items with every field the reader
//! writes. The coordinate conversions are the C formulas on the scene's
//! size. Every call that is not a plain field store is logged. The real
//! lookups, conversions and transitions stay Tier 2 and Tier 3.
use core::ffi::CStr;

use obs_graphics::vec2::Vec2;
use std::cell::Cell;

use obs_scene::scene_load::{Field, Load, crop_from_int64, load_item, load_scene};

#[derive(Clone, Debug, PartialEq)]
enum V {
    Str(&'static CStr),
    Bool(bool),
    Int(i64),
    Double(f64),
    Vec2(f32, f32),
    Obj(usize),
    Array(usize),
}

#[derive(Clone, Debug, PartialEq)]
enum Call {
    GetArray(usize),
    GetObj(usize, &'static str),
    DataCreate(usize),
    DataRelease(usize),
    ArrayItem(usize, usize),
    ArrayRelease(usize),
    RemoveAll(usize),
    StoreSize(usize, u32, u32),
    CustomSize(usize),
    IdCounter(usize, i64),
    PrivateAbsolute,
    ByUuid(&'static str),
    ByName(&'static str),
    SourceRelease(usize),
    ItemRelease(usize),
    NotFound(&'static str),
    NotAdded(&'static str, &'static str),
    Add(usize, usize, i64),
    Signal(usize, usize),
    DefaultInt(&'static str, i64),
    PosFromAbsolute(usize),
    BoundsFromAbsolute(usize),
    ReleasePrivate(usize, Option<usize>),
    SetPrivate(usize, usize),
    Visibility(usize, bool),
    Locked(usize, bool),
    Crop(usize, [i32; 4]),
    Transition(usize, usize, bool),
    Update(usize),
}

#[derive(Clone, Debug, Default)]
struct Obj {
    user: Vec<(&'static str, V)>,
    defaults: Vec<(&'static str, V)>,
    refs: i32,
}

#[derive(Clone, Debug, Default)]
struct Arr {
    items: Vec<usize>,
    refs: i32,
}

#[derive(Clone, Debug)]
struct Src {
    name: &'static CStr,
    uuid: &'static CStr,
    group: bool,
    refs: i32,
}

#[derive(Clone, Debug)]
struct Scene {
    name: &'static CStr,
    items: Vec<usize>,
    cx: u32,
    cy: u32,
    custom_size: bool,
    id_counter: i64,
    absolute: bool,
    /// Sources `add_internal` refuses.
    refuse: Vec<usize>,
}

#[derive(Clone, Debug, PartialEq)]
struct Item {
    source: usize,
    scene: usize,
    id: i64,
    is_group: bool,
    absolute: bool,
    rot: f32,
    align: u32,
    pos: Vec2,
    scale: Vec2,
    scale_ref: Vec2,
    bounds: Vec2,
    private: Option<usize>,
    visible: bool,
    locked: bool,
    bounds_type: u32,
    bounds_align: u32,
    crop_to_bounds: bool,
    crop: [i32; 4],
    scale_filter: i32,
    blend_method: i32,
    blend_type: i32,
    show: Option<usize>,
    hide: Option<usize>,
}

struct Model {
    objs: Vec<Obj>,
    arrays: Vec<Arr>,
    sources: Vec<Src>,
    scenes: Vec<Scene>,
    items: Vec<Item>,
    private_absolute: bool,
    log: Vec<Call>,
    /// How many times the name compare was asked.
    compares: Cell<usize>,
}

fn key(k: &'static CStr) -> &'static str {
    k.to_str().unwrap()
}

fn text(s: &'static CStr) -> &'static str {
    s.to_str().unwrap()
}

const UUID_A: &CStr = c"0b5d6e1c-1f6a-4a7e-9c55-6d3c2a1b0f01";
const UUID_B: &CStr = c"0b5d6e1c-1f6a-4a7e-9c55-6d3c2a1b0f02";
const UUID_GROUP: &CStr = c"0b5d6e1c-1f6a-4a7e-9c55-6d3c2a1b0f03";
const UUID_NOBODY: &CStr = c"00000000-0000-4000-8000-000000000000";

impl Model {
    fn new() -> Self {
        let mut m = Self {
            objs: Vec::new(),
            arrays: Vec::new(),
            sources: Vec::new(),
            scenes: Vec::new(),
            items: Vec::new(),
            private_absolute: false,
            log: Vec::new(),
            compares: Cell::new(0),
        };
        m.source(c"box a", UUID_A, false);
        m.source(c"box b", UUID_B, false);
        m.source(c"group", UUID_GROUP, true);
        m.scene(c"scene");
        m
    }

    fn source(&mut self, name: &'static CStr, uuid: &'static CStr, group: bool) -> usize {
        self.sources.push(Src {
            name,
            uuid,
            group,
            refs: 1,
        });
        self.sources.len() - 1
    }

    fn scene(&mut self, name: &'static CStr) -> usize {
        self.scenes.push(Scene {
            name,
            items: Vec::new(),
            cx: 1920,
            cy: 1080,
            custom_size: false,
            id_counter: 0,
            absolute: false,
            refuse: Vec::new(),
        });
        self.scenes.len() - 1
    }

    fn obj(&mut self) -> usize {
        self.objs.push(Obj {
            refs: 1,
            ..Obj::default()
        });
        self.objs.len() - 1
    }

    fn put(&mut self, obj: usize, k: &'static str, v: V) {
        self.objs[obj].user.retain(|(name, _)| *name != k);
        self.objs[obj].user.push((k, v));
    }

    fn put_obj(&mut self, obj: usize, k: &'static str, child: usize) {
        self.put(obj, k, V::Obj(child));
    }

    fn array(&mut self, items: &[usize]) -> usize {
        self.arrays.push(Arr {
            items: items.to_vec(),
            refs: 1,
        });
        self.arrays.len() - 1
    }

    fn user(&self, obj: usize, k: &str) -> Option<&V> {
        self.objs[obj]
            .user
            .iter()
            .find(|(name, _)| *name == k)
            .map(|(_, v)| v)
    }

    fn value(&self, obj: usize, k: &str) -> Option<&V> {
        self.user(obj, k).or_else(|| {
            self.objs[obj]
                .defaults
                .iter()
                .find(|(name, _)| *name == k)
                .map(|(_, v)| v)
        })
    }

    fn dims(&self, item: usize) -> (f32, f32) {
        let scene = &self.scenes[self.items[item].scene];
        (scene.cx as f32, scene.cy as f32)
    }

    fn field(&mut self, item: usize, field: Field) -> &mut Vec2 {
        let item = &mut self.items[item];
        match field {
            Field::Pos => &mut item.pos,
            Field::Scale => &mut item.scale,
            Field::ScaleRef => &mut item.scale_ref,
            Field::Bounds => &mut item.bounds,
        }
    }
}

impl Load for Model {
    type Scene = usize;
    type Item = usize;
    type Source = usize;
    type Data = usize;
    type Array = usize;
    type Str = Option<&'static CStr>;

    fn text(&self, s: Option<&'static CStr>) -> Option<&CStr> {
        s
    }

    fn name_equal(&self, name: &CStr, known: &CStr) -> bool {
        self.compares.set(self.compares.get() + 1);
        name.to_bytes().eq_ignore_ascii_case(known.to_bytes())
    }

    fn get_string(&mut self, data: usize, k: &'static CStr) -> Option<&'static CStr> {
        match self.value(data, key(k)) {
            Some(V::Str(s)) => Some(s),
            // obs_data_get_string() returns "" for a missing key.
            _ => Some(c""),
        }
    }

    fn get_bool(&mut self, data: usize, k: &'static CStr) -> bool {
        matches!(self.value(data, key(k)), Some(V::Bool(true)))
    }

    fn get_int(&mut self, data: usize, k: &'static CStr) -> i64 {
        match self.value(data, key(k)) {
            Some(V::Int(v)) => *v,
            _ => 0,
        }
    }

    fn get_double(&mut self, data: usize, k: &'static CStr) -> f64 {
        match self.value(data, key(k)) {
            Some(V::Double(v)) => *v,
            _ => 0.0,
        }
    }

    fn get_vec2(&mut self, data: usize, k: &'static CStr, item: usize, field: Field) {
        if let Some(V::Vec2(x, y)) = self.value(data, key(k)).cloned() {
            *self.field(item, field) = Vec2::new(x, y);
        }
    }

    fn get_obj(&mut self, data: usize, k: &'static CStr) -> Option<usize> {
        self.log.push(Call::GetObj(data, key(k)));
        match self.value(data, key(k)) {
            Some(V::Obj(o)) => {
                let o = *o;
                self.objs[o].refs += 1;
                Some(o)
            }
            _ => None,
        }
    }

    fn get_array(&mut self, data: usize, k: &'static CStr) -> Option<usize> {
        self.log.push(Call::GetArray(data));
        match self.value(data, key(k)) {
            Some(V::Array(a)) => {
                let a = *a;
                self.arrays[a].refs += 1;
                Some(a)
            }
            _ => None,
        }
    }

    fn has_user_value(&mut self, data: usize, k: &'static CStr) -> bool {
        self.user(data, key(k)).is_some()
    }

    fn set_default_int(&mut self, data: usize, k: &'static CStr, value: i64) {
        self.log.push(Call::DefaultInt(key(k), value));
        let defaults = &mut self.objs[data].defaults;
        defaults.retain(|(name, _)| *name != key(k));
        defaults.push((key(k), V::Int(value)));
    }

    fn data_create(&mut self) -> usize {
        let o = self.obj();
        self.log.push(Call::DataCreate(o));
        o
    }

    fn data_release(&mut self, data: usize) {
        self.log.push(Call::DataRelease(data));
        self.objs[data].refs -= 1;
    }

    fn array_count(&mut self, array: usize) -> usize {
        self.arrays[array].items.len()
    }

    fn array_item(&mut self, array: usize, idx: usize) -> usize {
        let o = self.arrays[array].items[idx];
        self.log.push(Call::ArrayItem(array, o));
        self.objs[o].refs += 1;
        o
    }

    fn array_release(&mut self, array: usize) {
        self.log.push(Call::ArrayRelease(array));
        self.arrays[array].refs -= 1;
    }

    fn remove_all_items(&mut self, scene: usize) {
        self.log.push(Call::RemoveAll(scene));
        self.scenes[scene].items.clear();
    }

    fn store_size(&mut self, scene: usize, cx: u32, cy: u32) {
        self.log.push(Call::StoreSize(scene, cx, cy));
        self.scenes[scene].cx = cx;
        self.scenes[scene].cy = cy;
    }

    fn set_custom_size(&mut self, scene: usize) {
        self.log.push(Call::CustomSize(scene));
        self.scenes[scene].custom_size = true;
    }

    fn set_id_counter(&mut self, scene: usize, value: i64) {
        self.log.push(Call::IdCounter(scene, value));
        self.scenes[scene].id_counter = value;
    }

    fn private_absolute_coordinates(&mut self) -> bool {
        self.log.push(Call::PrivateAbsolute);
        self.private_absolute
    }

    fn set_scene_absolute(&mut self, scene: usize, value: bool) {
        self.scenes[scene].absolute = value;
    }

    fn scene_name(&mut self, scene: usize) -> Option<&'static CStr> {
        Some(self.scenes[scene].name)
    }

    fn signal_item_add(&mut self, scene: usize, item: usize) {
        self.log.push(Call::Signal(scene, item));
    }

    fn source_by_uuid(&mut self, uuid: Option<&'static CStr>) -> Option<usize> {
        let uuid = uuid.unwrap();
        self.log.push(Call::ByUuid(text(uuid)));
        let found = self.sources.iter().position(|s| s.uuid == uuid)?;
        self.sources[found].refs += 1;
        Some(found)
    }

    fn source_by_name(&mut self, name: Option<&'static CStr>) -> Option<usize> {
        let name = name.unwrap();
        self.log.push(Call::ByName(text(name)));
        let found = self.sources.iter().position(|s| s.name == name)?;
        self.sources[found].refs += 1;
        Some(found)
    }

    fn source_release(&mut self, source: usize) {
        self.log.push(Call::SourceRelease(source));
        self.sources[source].refs -= 1;
    }

    fn source_is_group(&mut self, source: usize) -> bool {
        self.sources[source].group
    }

    fn warn_not_found(&mut self, name: Option<&'static CStr>) {
        self.log.push(Call::NotFound(text(name.unwrap())));
    }

    fn warn_not_added(&mut self, name: Option<&'static CStr>, scene_name: Option<&'static CStr>) {
        self.log.push(Call::NotAdded(
            text(name.unwrap()),
            text(scene_name.unwrap()),
        ));
    }

    fn add_internal(&mut self, scene: usize, source: usize, id: i64) -> Option<usize> {
        self.log.push(Call::Add(scene, source, id));
        if self.scenes[scene].refuse.contains(&source) {
            return None;
        }
        let id = if id != 0 {
            id
        } else {
            self.scenes[scene].id_counter += 1;
            self.scenes[scene].id_counter
        };
        let private = self.obj();
        let (cx, cy) = (self.scenes[scene].cx as f32, self.scenes[scene].cy as f32);
        self.items.push(Item {
            source,
            scene,
            id,
            is_group: false,
            absolute: self.scenes[scene].absolute,
            rot: 0.0,
            align: 5,
            pos: Vec2::new(0.0, 0.0),
            scale: Vec2::new(1.0, 1.0),
            scale_ref: Vec2::new(cx, cy),
            bounds: Vec2::new(0.0, 0.0),
            private: Some(private),
            visible: true,
            locked: false,
            bounds_type: 0,
            bounds_align: 0,
            crop_to_bounds: false,
            crop: [0; 4],
            scale_filter: 0,
            blend_method: 0,
            blend_type: 0,
            show: None,
            hide: None,
        });
        let item = self.items.len() - 1;
        self.scenes[scene].items.push(item);
        Some(item)
    }

    fn set_is_group(&mut self, item: usize, value: bool) {
        self.items[item].is_group = value;
    }

    fn set_rot(&mut self, item: usize, value: f32) {
        self.items[item].rot = value;
    }

    fn set_align(&mut self, item: usize, value: u32) {
        self.items[item].align = value;
    }

    fn absolute_coordinates(&mut self, item: usize) -> bool {
        self.items[item].absolute
    }

    fn pos_from_absolute(&mut self, item: usize) {
        self.log.push(Call::PosFromAbsolute(item));
        let (cx, cy) = self.dims(item);
        let v = self.items[item].pos;
        self.items[item].pos = Vec2::new((2.0 * v.x - cx) / cy, 2.0 * v.y / cy - 1.0);
    }

    fn bounds_from_absolute(&mut self, item: usize) {
        self.log.push(Call::BoundsFromAbsolute(item));
        let (_, cy) = self.dims(item);
        let v = self.items[item].bounds;
        self.items[item].bounds = Vec2::new(2.0 * v.x / cy, 2.0 * v.y / cy);
    }

    fn release_private_settings(&mut self, item: usize) {
        let private = self.items[item].private;
        self.log.push(Call::ReleasePrivate(item, private));
        if let Some(p) = private {
            self.objs[p].refs -= 1;
        }
    }

    fn set_private_settings(&mut self, item: usize, data: usize) {
        self.log.push(Call::SetPrivate(item, data));
        self.items[item].private = Some(data);
    }

    fn set_visibility(&mut self, item: usize, value: bool) {
        self.log.push(Call::Visibility(item, value));
        self.items[item].visible = value;
    }

    fn set_locked(&mut self, item: usize, value: bool) {
        self.log.push(Call::Locked(item, value));
        self.items[item].locked = value;
    }

    fn set_bounds_type(&mut self, item: usize, value: u32) {
        self.items[item].bounds_type = value;
    }

    fn set_bounds_align(&mut self, item: usize, value: u32) {
        self.items[item].bounds_align = value;
    }

    fn set_crop_to_bounds(&mut self, item: usize, value: bool) {
        self.items[item].crop_to_bounds = value;
    }

    fn set_crop(&mut self, item: usize, crop: [i32; 4]) {
        self.log.push(Call::Crop(item, crop));
        // The setter clamps a negative crop to 0.
        self.items[item].crop = crop.map(|c| c.max(0));
    }

    fn set_scale_filter(&mut self, item: usize, value: i32) {
        self.items[item].scale_filter = value;
    }

    fn set_blend_method(&mut self, item: usize, value: i32) {
        self.items[item].blend_method = value;
    }

    fn set_blend_type(&mut self, item: usize, value: i32) {
        self.items[item].blend_type = value;
    }

    fn transition_load(&mut self, item: usize, data: usize, show: bool) {
        self.log.push(Call::Transition(item, data, show));
        if show {
            self.items[item].show = Some(data);
        } else {
            self.items[item].hide = Some(data);
        }
    }

    fn update_transform(&mut self, item: usize) {
        self.log.push(Call::Update(item));
    }

    fn item_release(&mut self, item: usize) {
        self.log.push(Call::ItemRelease(item));
    }
}

fn vec2(m: &mut Model, obj: usize, k: &'static str, x: f32, y: f32) {
    m.put(obj, k, V::Vec2(x, y));
}

/// An entry with every field away from its default, as `full_item()` of
/// the C test saves it.
fn full_item(m: &mut Model, name: &'static CStr, uuid: &'static CStr) -> usize {
    let o = m.obj();
    m.put(o, "name", V::Str(name));
    m.put(o, "source_uuid", V::Str(uuid));
    m.put(o, "visible", V::Bool(false));
    m.put(o, "locked", V::Bool(true));
    m.put(o, "rot", V::Double(45.0));
    m.put(o, "align", V::Int(2 | 8));
    m.put(o, "bounds_type", V::Int(3));
    m.put(o, "bounds_align", V::Int(0));
    m.put(o, "bounds_crop", V::Bool(true));
    m.put(o, "crop_left", V::Int(1));
    m.put(o, "crop_top", V::Int(2));
    m.put(o, "crop_right", V::Int(3));
    m.put(o, "crop_bottom", V::Int(4));
    m.put(o, "id", V::Int(7));
    m.put(o, "scale_filter", V::Str(c"lanczos"));
    m.put(o, "blend_method", V::Str(c"srgb_off"));
    m.put(o, "blend_type", V::Str(c"screen"));
    vec2(m, o, "pos", 960.0, 0.0);
    vec2(m, o, "scale", 2.0, 3.0);
    vec2(m, o, "bounds", 540.0, 270.0);
    vec2(m, o, "pos_rel", -0.5, 0.5);
    vec2(m, o, "scale_rel", 0.25, 0.75);
    vec2(m, o, "scale_ref", 1280.0, 720.0);
    vec2(m, o, "bounds_rel", 0.5, 1.0);
    let private = m.obj();
    m.put_obj(o, "private_settings", private);
    let show = m.obj();
    m.put_obj(o, "show_transition", show);
    let hide = m.obj();
    m.put_obj(o, "hide_transition", hide);
    o
}

/// Scene settings whose "items" holds `entries`.
fn settings(m: &mut Model, entries: &[usize]) -> usize {
    let s = m.obj();
    let a = m.array(entries);
    m.put(s, "items", V::Array(a));
    s
}

fn obj_of(m: &Model, obj: usize, k: &str) -> usize {
    match m.user(obj, k) {
        Some(V::Obj(o)) => *o,
        other => panic!("{k}: {other:?}"),
    }
}

/// Every reference the load took is given back: the entries, the array,
/// the sources and the transition objects. A loaded item keeps its private
/// settings (one reference from `obs_data_get_obj` or the new object).
fn assert_balanced(m: &Model, entries: &[usize]) {
    for (i, s) in m.sources.iter().enumerate() {
        assert_eq!(s.refs, 1, "source {i}");
    }
    for a in &m.arrays {
        assert_eq!(a.refs, 1);
    }
    let private: Vec<usize> = m.items.iter().filter_map(|i| i.private).collect();
    for &entry in entries {
        assert_eq!(m.objs[entry].refs, 1, "entry {entry}");
        for k in ["show_transition", "hide_transition"] {
            if let Some(V::Obj(o)) = m.user(entry, k) {
                assert_eq!(m.objs[*o].refs, 1, "{k}");
            }
        }
        if let Some(V::Obj(o)) = m.user(entry, "private_settings") {
            let held = i32::from(private.contains(o));
            assert_eq!(m.objs[*o].refs, 1 + held, "private_settings");
        }
    }
}

fn load_full(absolute: bool) -> (Model, usize) {
    let mut m = Model::new();
    m.private_absolute = absolute;
    let entry = full_item(&mut m, c"box a", UUID_A);
    let s = settings(&mut m, &[entry]);
    load_scene(&mut m, 0, s);
    assert_balanced(&m, &[entry]);
    (m, entry)
}

#[test]
fn full_item_relative() {
    let (m, entry) = load_full(false);
    assert_eq!(m.scenes[0].items, [0]);
    let item = &m.items[0];
    assert_eq!(item.source, 0);
    assert_eq!(item.id, 7);
    assert!(!item.is_group);
    assert_eq!(item.rot, 45.0);
    assert_eq!(item.align, 2 | 8);
    assert!(!item.visible);
    assert!(item.locked);
    assert_eq!(item.bounds_type, 3);
    assert_eq!(item.bounds_align, 0);
    assert!(item.crop_to_bounds);
    assert_eq!(item.crop, [1, 2, 3, 4]);
    assert_eq!(item.scale_filter, 4);
    assert_eq!(item.blend_method, 1);
    assert_eq!(item.blend_type, 3);
    assert_eq!(item.pos, Vec2::new(-0.5, 0.5));
    assert_eq!(item.scale, Vec2::new(0.25, 0.75));
    assert_eq!(item.scale_ref, Vec2::new(1280.0, 720.0));
    assert_eq!(item.bounds, Vec2::new(0.5, 1.0));
    assert_eq!(item.private, Some(obj_of(&m, entry, "private_settings")));
    assert_eq!(item.show, Some(obj_of(&m, entry, "show_transition")));
    assert_eq!(item.hide, Some(obj_of(&m, entry, "hide_transition")));
}

#[test]
fn full_item_absolute() {
    let (m, _) = load_full(true);
    let item = &m.items[0];
    assert!(item.absolute);
    assert_eq!(item.pos, Vec2::new(960.0, 0.0));
    assert_eq!(item.scale, Vec2::new(2.0, 3.0));
    assert_eq!(item.bounds, Vec2::new(540.0, 270.0));
    // "scale_ref" is read only with relative coordinates.
    assert_eq!(item.scale_ref, Vec2::new(1920.0, 1080.0));
    assert!(
        !m.log
            .iter()
            .any(|c| matches!(c, Call::PosFromAbsolute(_) | Call::BoundsFromAbsolute(_)))
    );
}

/// The whole call order for one item, against the original's.
#[test]
fn call_order() {
    let (m, entry) = load_full(false);
    let private = obj_of(&m, entry, "private_settings");
    let show = obj_of(&m, entry, "show_transition");
    let hide = obj_of(&m, entry, "hide_transition");
    let settings = entry + 4;
    let created_private = m.objs.len() - 1;
    assert_eq!(
        m.log,
        [
            Call::GetArray(settings),
            Call::RemoveAll(0),
            Call::PrivateAbsolute,
            Call::ArrayItem(0, entry),
            Call::ByUuid(text(UUID_A)),
            Call::Add(0, 0, 7),
            Call::Signal(0, 0),
            Call::DefaultInt("align", 5),
            Call::ReleasePrivate(0, Some(created_private)),
            Call::GetObj(entry, "private_settings"),
            Call::SetPrivate(0, private),
            Call::Visibility(0, false),
            Call::Locked(0, true),
            Call::Crop(0, [1, 2, 3, 4]),
            Call::GetObj(entry, "show_transition"),
            Call::Transition(0, show, true),
            Call::DataRelease(show),
            Call::GetObj(entry, "hide_transition"),
            Call::Transition(0, hide, false),
            Call::DataRelease(hide),
            Call::SourceRelease(0),
            Call::Update(0),
            Call::ItemRelease(0),
            Call::DataRelease(entry),
            Call::ArrayRelease(0),
        ]
    );
}

/// A collection with only the pixel keys and none of the optional ones.
fn load_pixel_only(absolute: bool) -> Model {
    let mut m = Model::new();
    m.private_absolute = absolute;
    let o = m.obj();
    m.put(o, "name", V::Str(c"box b"));
    m.put(o, "visible", V::Bool(true));
    m.put(o, "crop_left", V::Int(-100));
    m.put(o, "crop_bottom", V::Int(5));
    vec2(&mut m, o, "pos", 480.0, 270.0);
    vec2(&mut m, o, "scale", 2.0, 0.5);
    vec2(&mut m, o, "bounds", 540.0, 1080.0);
    let s = settings(&mut m, &[o]);
    load_scene(&mut m, 0, s);
    assert_balanced(&m, &[o]);
    m
}

#[test]
fn pixel_only_relative() {
    let m = load_pixel_only(false);
    let item = &m.items[0];
    assert_eq!(item.source, 1);
    assert!(item.visible);
    assert!(!item.locked);
    assert_eq!(item.align, 5);
    assert_eq!(item.crop, [0, 0, 0, 5]);
    assert_eq!(item.pos, Vec2::new((960.0 - 1920.0) / 1080.0, -0.5));
    assert_eq!(item.scale, Vec2::new(2.0, 0.5));
    assert_eq!(item.bounds, Vec2::new(1.0, 2.0));
    assert_eq!(item.show, None);
    assert_eq!(item.hide, None);
    // An empty private settings object, owned by the item.
    let private = item.private.unwrap();
    assert!(m.objs[private].user.is_empty());
    assert_eq!(m.objs[private].refs, 1);
    assert!(m.log.contains(&Call::PosFromAbsolute(0)));
    assert!(m.log.contains(&Call::BoundsFromAbsolute(0)));
}

#[test]
fn pixel_only_absolute() {
    let m = load_pixel_only(true);
    let item = &m.items[0];
    assert_eq!(item.pos, Vec2::new(480.0, 270.0));
    assert_eq!(item.scale, Vec2::new(2.0, 0.5));
    assert_eq!(item.bounds, Vec2::new(540.0, 1080.0));
}

/// With relative coordinates but a relative key missing, "pos" and
/// "scale" are read: a missing pixel key leaves the field as it was.
#[test]
fn partial_relative_keys_read_pixels() {
    let mut m = Model::new();
    let o = m.obj();
    m.put(o, "name", V::Str(c"box a"));
    vec2(&mut m, o, "pos_rel", 0.5, 0.5);
    vec2(&mut m, o, "scale_rel", 3.0, 3.0);
    let s = settings(&mut m, &[o]);
    load_scene(&mut m, 0, s);
    let item = &m.items[0];
    // No "pos": (0, 0) from the add, converted.
    assert_eq!(item.pos, Vec2::new(-1920.0 / 1080.0, -1.0));
    assert_eq!(item.scale, Vec2::new(1.0, 1.0));
    // No "bounds" either.
    assert_eq!(item.bounds, Vec2::new(0.0, 0.0));
}

fn entry(m: &mut Model, name: &'static CStr, uuid: Option<&'static CStr>, id: i64) -> usize {
    let o = m.obj();
    m.put(o, "name", V::Str(name));
    if let Some(uuid) = uuid {
        m.put(o, "source_uuid", V::Str(uuid));
    }
    if id != 0 {
        m.put(o, "id", V::Int(id));
    }
    o
}

#[test]
fn lookups() {
    let mut m = Model::new();
    let entries = [
        entry(&mut m, c"box b", Some(UUID_A), 1),
        entry(&mut m, c"box b", Some(c"abc"), 2),
        entry(&mut m, c"box a", Some(UUID_NOBODY), 3),
        entry(&mut m, c"missing", None, 4),
        entry(&mut m, c"box a", None, 5),
        entry(&mut m, c"group", None, 6),
    ];
    m.put(entries[4], "group_item_backup", V::Bool(true));
    let s = settings(&mut m, &entries);
    load_scene(&mut m, 0, s);
    assert_balanced(&m, &entries);

    let got: Vec<(usize, i64, bool)> = m.scenes[0]
        .items
        .iter()
        .map(|&i| (m.items[i].source, m.items[i].id, m.items[i].is_group))
        .collect();
    assert_eq!(
        got,
        [(0, 1, false), (1, 2, false), (0, 3, false), (2, 6, true)]
    );

    let lookups: Vec<&Call> = m
        .log
        .iter()
        .filter(|c| matches!(c, Call::ByUuid(_) | Call::ByName(_) | Call::NotFound(_)))
        .collect();
    assert_eq!(
        lookups,
        [
            &Call::ByUuid(text(UUID_A)),
            &Call::ByName("box b"),
            &Call::ByUuid(text(UUID_NOBODY)),
            &Call::ByName("box a"),
            &Call::ByName("missing"),
            &Call::NotFound("missing"),
            &Call::ByName("group"),
        ]
    );
    let signals = m
        .log
        .iter()
        .filter(|c| matches!(c, Call::Signal(..)))
        .count();
    assert_eq!(signals, 4);
}

/// A uuid of the full length that is not a uuid is still looked up.
#[test]
fn uuid_length_only() {
    let mut m = Model::new();
    let e = entry(
        &mut m,
        c"box a",
        Some(c"123456789012345678901234567890123456"),
        0,
    );
    let s = settings(&mut m, &[e]);
    load_scene(&mut m, 0, s);
    assert_eq!(
        m.log[4..6],
        [
            Call::ByUuid("123456789012345678901234567890123456"),
            Call::ByName("box a"),
        ]
    );
    // One byte short or long is not.
    for uuid in [
        c"12345678901234567890123456789012345",
        c"1234567890123456789012345678901234567",
    ] {
        let mut m = Model::new();
        let e = entry(&mut m, c"box a", Some(uuid), 0);
        let s = settings(&mut m, &[e]);
        load_scene(&mut m, 0, s);
        assert!(!m.log.iter().any(|c| matches!(c, Call::ByUuid(_))));
    }
}

/// When the scene refuses the item, the reader warns, gives the source back
/// and goes on with the next entry.
#[test]
fn add_refused() {
    let mut m = Model::new();
    m.scenes[0].refuse.push(0);
    let entries = [
        entry(&mut m, c"box a", None, 3),
        entry(&mut m, c"box b", None, 0),
    ];
    let s = settings(&mut m, &entries);
    load_scene(&mut m, 0, s);
    assert_balanced(&m, &entries);
    let tail: Vec<&Call> = m.log[4..9].iter().collect();
    assert_eq!(
        tail,
        [
            &Call::ByName("box a"),
            &Call::Add(0, 0, 3),
            &Call::NotAdded("box a", "scene"),
            &Call::SourceRelease(0),
            &Call::DataRelease(entries[0]),
        ]
    );
    assert_eq!(m.scenes[0].items.len(), 1);
    assert_eq!(m.items[0].source, 1);
    assert_eq!(m.items[0].id, 1);
}

#[test]
fn custom_size_and_id_counter() {
    let mut m = Model::new();
    let e = entry(&mut m, c"box a", None, 0);
    vec2(&mut m, e, "pos_rel", 0.0, 0.0);
    vec2(&mut m, e, "scale_rel", 1.0, 1.0);
    vec2(&mut m, e, "scale_ref", 640.0, 480.0);
    let s = settings(&mut m, &[e]);
    m.put(s, "custom_size", V::Bool(true));
    m.put(s, "cx", V::Int(640));
    m.put(s, "cy", V::Int(480));
    m.put(s, "id_counter", V::Int(41));
    load_scene(&mut m, 0, s);
    assert_eq!(
        m.log[..5],
        [
            Call::GetArray(s),
            Call::RemoveAll(0),
            Call::StoreSize(0, 640, 480),
            Call::CustomSize(0),
            Call::IdCounter(0, 41),
        ]
    );
    assert!(m.scenes[0].custom_size);
    assert_eq!((m.scenes[0].cx, m.scenes[0].cy), (640, 480));
    assert_eq!(m.items[0].id, 42);
}

/// Without "custom_size" the size keys are not read, and without a user
/// value the counter is left alone.
#[test]
fn default_size() {
    let mut m = Model::new();
    m.scenes[0].id_counter = 9;
    let e = entry(&mut m, c"box a", None, 0);
    let s = settings(&mut m, &[e]);
    m.put(s, "cx", V::Int(640));
    m.put(s, "cy", V::Int(480));
    m.objs[s].defaults.push(("id_counter", V::Int(100)));
    load_scene(&mut m, 0, s);
    assert!(!m.scenes[0].custom_size);
    assert_eq!((m.scenes[0].cx, m.scenes[0].cy), (1920, 1080));
    assert_eq!(m.items[0].id, 10);
    assert!(
        !m.log
            .iter()
            .any(|c| matches!(c, Call::StoreSize(..) | Call::IdCounter(..)))
    );
}

/// The size casts as the C's: an int64 to a uint32_t.
#[test]
fn custom_size_casts() {
    let mut m = Model::new();
    let s = m.obj();
    m.put(s, "custom_size", V::Bool(true));
    m.put(s, "cx", V::Int(-1));
    m.put(s, "cy", V::Int((1 << 32) + 7));
    load_scene(&mut m, 0, s);
    assert!(m.log.contains(&Call::StoreSize(0, u32::MAX, 7)));
}

/// No "items": the scene is emptied, its coordinates mode set, and nothing
/// else happens.
#[test]
fn no_items() {
    let mut m = Model::new();
    m.private_absolute = true;
    let s = m.obj();
    load_scene(&mut m, 0, s);
    assert_eq!(
        m.log,
        [Call::GetArray(s), Call::RemoveAll(0), Call::PrivateAbsolute]
    );
    assert!(m.scenes[0].absolute);
}

/// A second load first removes what the first added.
#[test]
fn reload() {
    let mut m = Model::new();
    let entries = [
        entry(&mut m, c"box a", None, 1),
        entry(&mut m, c"box b", None, 2),
    ];
    let s = settings(&mut m, &entries);
    load_scene(&mut m, 0, s);
    assert_eq!(m.scenes[0].items.len(), 2);
    let s = settings(&mut m, &entries[1..]);
    load_scene(&mut m, 0, s);
    assert_eq!(m.scenes[0].items.len(), 1);
    assert_eq!(m.items[m.scenes[0].items[0]].source, 1);
}

#[test]
fn out_of_range_values() {
    let mut m = Model::new();
    let e = entry(&mut m, c"box a", None, 0);
    m.put(e, "crop_left", V::Int(i64::MAX));
    m.put(e, "crop_top", V::Int(i64::MIN));
    m.put(e, "crop_right", V::Int(i64::from(i32::MAX) + 1));
    m.put(e, "crop_bottom", V::Int(-1));
    m.put(e, "bounds_type", V::Int(7));
    m.put(e, "bounds_align", V::Int((1 << 32) | 3));
    m.put(e, "align", V::Int(-1));
    m.put(e, "scale_filter", V::Str(c"LANCZOS"));
    m.put(e, "blend_method", V::Str(c"nope"));
    m.put(e, "blend_type", V::Str(c"Darken"));
    let s = settings(&mut m, &[e]);
    load_scene(&mut m, 0, s);
    assert!(
        m.log
            .contains(&Call::Crop(0, [i32::MAX, i32::MIN, i32::MAX, -1]))
    );
    let item = &m.items[0];
    assert_eq!(item.crop, [i32::MAX, 0, i32::MAX, 0]);
    assert_eq!(item.bounds_type, 0);
    assert_eq!(item.bounds_align, 3);
    assert_eq!(item.align, u32::MAX);
    assert_eq!(item.scale_filter, 4);
    assert_eq!(item.blend_method, 0);
    assert_eq!(item.blend_type, 6);
}

/// A saved "id" of 0 or a missing one takes the next counter value.
#[test]
fn load_item_alone() {
    let mut m = Model::new();
    let e = entry(&mut m, c"box a", None, 0);
    load_item(&mut m, 0, e);
    assert_eq!(m.items[0].id, 1);
    assert_eq!(m.objs[e].refs, 1);
    assert_eq!(m.sources[0].refs, 1);
}

#[test]
fn crop_clamps_to_int() {
    assert_eq!(crop_from_int64(5), 5);
    assert_eq!(crop_from_int64(-5), -5);
    assert_eq!(crop_from_int64(i64::from(i32::MAX)), i32::MAX);
    assert_eq!(crop_from_int64(i64::from(i32::MAX) + 1), i32::MAX);
    assert_eq!(crop_from_int64(i64::from(i32::MIN)), i32::MIN);
    assert_eq!(crop_from_int64(i64::from(i32::MIN) - 1), i32::MIN);
}

/// The names go through the compare libobs passes, once per table entry
/// up to the match, in the tables' order.
#[test]
fn names_use_the_compare() {
    let mut m = Model::new();
    let e = entry(&mut m, c"box a", None, 0);
    m.put(e, "scale_filter", V::Str(c"point"));
    m.put(e, "blend_method", V::Str(c"srgb_off"));
    m.put(e, "blend_type", V::Str(c"additive"));
    let s = settings(&mut m, &[e]);
    load_scene(&mut m, 0, s);
    assert_eq!(m.items[0].scale_filter, 1);
    assert_eq!(m.items[0].blend_method, 1);
    assert_eq!(m.items[0].blend_type, 1);
    // "point" first of five, "srgb_off" first of one, "additive" first of
    // six.
    assert_eq!(m.compares.get(), 3);

    // Missing names are "" (obs_data_get_string), compared with every
    // entry: 5 + 1 + 6.
    let mut m = Model::new();
    let e = entry(&mut m, c"box a", None, 0);
    let s = settings(&mut m, &[e]);
    load_scene(&mut m, 0, s);
    assert_eq!(m.compares.get(), 12);
}
