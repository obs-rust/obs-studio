//! Tier 1 mirrors test_scene_save.c through the safe core. The model is a
//! set of scenes (their item lists, id counters, custom sizes and lock
//! depths), items (every field the writer reads, a group's scene, a parent
//! of a given size and whether its conversions round to half pixels) and
//! data objects and arrays with reference counts, whose entries keep their
//! order. The coordinate conversions are the C formulas on the parent's
//! size; the ungrouped transform adds the group's offset and rotation and
//! multiplies by its scale. Every call that is not a plain field read is
//! logged. The real conversions and transforms stay Tier 2 and Tier 3.
use core::ffi::CStr;

use obs_graphics::vec2::Vec2;
use obs_scene::scene_save::{Save, save_item, save_scene};

#[derive(Clone, Copy, Debug, PartialEq)]
struct Str(&'static CStr);

impl From<&'static CStr> for Str {
    fn from(s: &'static CStr) -> Self {
        Self(s)
    }
}

#[derive(Clone, Debug, PartialEq)]
enum Value {
    Str(&'static str),
    Bool(bool),
    Double(f64),
    Int(i64),
    Vec2(f32, f32),
    Obj(usize),
    Array(usize),
}

#[derive(Clone, Debug, PartialEq)]
enum Call {
    DataCreate(usize),
    DataRelease(usize),
    Set(usize, &'static str, Value),
    ArrayCreate(usize),
    PushBack(usize, usize),
    ArrayRelease(usize),
    Name(usize),
    Uuid(usize),
    Ungroup(usize, usize),
    PosToAbsolute(usize),
    CanvasScale(usize),
    SizeToAbsolute(usize),
    Transition(usize, bool),
    Lock(usize),
    Unlock(usize),
    First(usize),
    Next(usize),
    Cx(usize),
    Cy(usize),
}

#[derive(Clone, Debug)]
struct Item {
    name: &'static CStr,
    uuid: &'static CStr,
    pos: Vec2,
    scale: Vec2,
    rot: f32,
    visible: bool,
    locked: bool,
    scale_ref: Vec2,
    align: i32,
    bounds_type: i32,
    bounds_align: i32,
    crop_to_bounds: bool,
    crop: [i32; 4],
    id: i64,
    absolute: bool,
    bounds: Vec2,
    group_scene: Option<usize>,
    scale_filter: i32,
    blend_method: i32,
    blend_type: i32,
    show_duration: i64,
    hide_duration: i64,
    private: usize,
    next: Option<usize>,
    /// The size its coordinates convert with.
    dims: (f32, f32),
    /// Whether the conversions round to half pixels (not a group, not in
    /// one).
    nudge: bool,
    /// For a group: where its content is drawn, relative to the content's
    /// own coordinates, in pixels.
    offset: Vec2,
}

#[derive(Clone, Debug, Default)]
struct Scene {
    first: Option<usize>,
    id_counter: i64,
    custom_size: bool,
    cx: u32,
    cy: u32,
    lock: i32,
}

#[derive(Clone, Debug, Default)]
struct Obj {
    entries: Vec<(&'static str, Value)>,
    refs: i32,
}

#[derive(Clone, Debug, Default)]
struct Arr {
    items: Vec<usize>,
    refs: i32,
}

#[derive(Default)]
struct Model {
    items: Vec<Item>,
    scenes: Vec<Scene>,
    objs: Vec<Obj>,
    arrays: Vec<Arr>,
    log: Vec<Call>,
}

fn key(k: &'static CStr) -> &'static str {
    k.to_str().unwrap()
}

fn nudge(v: Vec2) -> Vec2 {
    Vec2::new(
        (v.x * 2.0 + 0.5).floor() / 2.0,
        (v.y * 2.0 + 0.5).floor() / 2.0,
    )
}

impl Model {
    fn scene(&mut self) -> usize {
        self.scenes.push(Scene::default());
        self.scenes.len() - 1
    }

    fn obj(&mut self) -> usize {
        self.objs.push(Obj {
            refs: 1,
            ..Obj::default()
        });
        self.objs.len() - 1
    }

    /// A plain item at the end of `scene`, of a 1920x1080 parent.
    fn add(&mut self, scene: usize, name: &'static CStr, uuid: &'static CStr) -> usize {
        let private = self.obj();
        let index = self.items.len();
        self.scenes[scene].id_counter += 1;
        let id = self.scenes[scene].id_counter;
        self.items.push(Item {
            name,
            uuid,
            pos: Vec2::new(0.0, 0.0),
            scale: Vec2::new(1.0, 1.0),
            rot: 0.0,
            visible: true,
            locked: false,
            scale_ref: Vec2::new(1920.0, 1080.0),
            align: 5,
            bounds_type: 0,
            bounds_align: 0,
            crop_to_bounds: false,
            crop: [0; 4],
            id,
            absolute: false,
            bounds: Vec2::new(0.0, 0.0),
            group_scene: None,
            scale_filter: 0,
            blend_method: 0,
            blend_type: 0,
            show_duration: 0,
            hide_duration: 0,
            private,
            next: None,
            dims: (1920.0, 1080.0),
            nudge: true,
            offset: Vec2::new(0.0, 0.0),
        });
        match self.scenes[scene].first {
            None => self.scenes[scene].first = Some(index),
            Some(mut last) => {
                while let Some(next) = self.items[last].next {
                    last = next;
                }
                self.items[last].next = Some(index);
            }
        }
        index
    }

    /// A group item at the end of `scene` with its own scene.
    fn group(&mut self, scene: usize, name: &'static CStr) -> (usize, usize) {
        let inner = self.scene();
        self.scenes[inner].custom_size = true;
        let group = self.add(scene, name, c"uuid-group");
        self.items[group].group_scene = Some(inner);
        self.items[group].nudge = false;
        (group, inner)
    }

    /// An item in a group's scene: no rounding.
    fn child(&mut self, inner: usize, name: &'static CStr, uuid: &'static CStr) -> usize {
        let item = self.add(inner, name, uuid);
        self.items[item].nudge = false;
        item
    }

    fn entry(&self, obj: usize, k: &str) -> Option<&Value> {
        self.objs[obj]
            .entries
            .iter()
            .find(|(name, _)| *name == k)
            .map(|(_, v)| v)
    }

    fn keys(&self, obj: usize) -> Vec<&'static str> {
        self.objs[obj].entries.iter().map(|(k, _)| *k).collect()
    }

    fn array_of(&self, obj: usize, k: &str) -> usize {
        match self.entry(obj, k) {
            Some(Value::Array(a)) => *a,
            other => panic!("{k}: {other:?}"),
        }
    }

    fn obj_of(&self, obj: usize, k: &str) -> usize {
        match self.entry(obj, k) {
            Some(Value::Obj(o)) => *o,
            other => panic!("{k}: {other:?}"),
        }
    }

    fn vec2_of(&self, obj: usize, k: &str) -> Vec2 {
        match self.entry(obj, k) {
            Some(Value::Vec2(x, y)) => Vec2::new(*x, *y),
            other => panic!("{k}: {other:?}"),
        }
    }

    fn set(&mut self, data: usize, k: &'static CStr, value: Value) {
        self.log.push(Call::Set(data, key(k), value.clone()));
        let entries = &mut self.objs[data].entries;
        match entries.iter_mut().find(|(name, _)| *name == key(k)) {
            Some(slot) => slot.1 = value,
            None => entries.push((key(k), value)),
        }
    }

    fn lock_of_item_parent(&self, scene: usize) -> i32 {
        self.scenes[scene].lock
    }
}

impl Save for Model {
    type Item = usize;
    type Scene = usize;
    type Data = usize;
    type Array = usize;
    type Str = Str;

    fn data_create(&mut self) -> usize {
        let o = self.obj();
        self.log.push(Call::DataCreate(o));
        o
    }

    fn data_release(&mut self, data: usize) {
        self.log.push(Call::DataRelease(data));
        self.objs[data].refs -= 1;
    }

    fn set_string(&mut self, data: usize, k: &'static CStr, value: Str) {
        self.set(data, k, Value::Str(value.0.to_str().unwrap()));
    }

    fn set_bool(&mut self, data: usize, k: &'static CStr, value: bool) {
        self.set(data, k, Value::Bool(value));
    }

    fn set_double(&mut self, data: usize, k: &'static CStr, value: f64) {
        self.set(data, k, Value::Double(value));
    }

    fn set_int(&mut self, data: usize, k: &'static CStr, value: i64) {
        self.set(data, k, Value::Int(value));
    }

    fn set_vec2(&mut self, data: usize, k: &'static CStr, value: Vec2) {
        self.set(data, k, Value::Vec2(value.x, value.y));
    }

    fn set_obj(&mut self, data: usize, k: &'static CStr, value: usize) {
        self.objs[value].refs += 1;
        self.set(data, k, Value::Obj(value));
    }

    fn set_array(&mut self, data: usize, k: &'static CStr, value: usize) {
        self.arrays[value].refs += 1;
        self.set(data, k, Value::Array(value));
    }

    fn array_create(&mut self) -> usize {
        self.arrays.push(Arr {
            refs: 1,
            ..Arr::default()
        });
        let a = self.arrays.len() - 1;
        self.log.push(Call::ArrayCreate(a));
        a
    }

    fn array_push_back(&mut self, array: usize, data: usize) {
        self.log.push(Call::PushBack(array, data));
        self.objs[data].refs += 1;
        self.arrays[array].items.push(data);
    }

    fn array_release(&mut self, array: usize) {
        self.log.push(Call::ArrayRelease(array));
        self.arrays[array].refs -= 1;
    }

    fn name(&mut self, item: usize) -> Str {
        self.log.push(Call::Name(item));
        Str(self.items[item].name)
    }

    fn uuid(&mut self, item: usize) -> Str {
        self.log.push(Call::Uuid(item));
        Str(self.items[item].uuid)
    }

    fn pos(&mut self, item: usize) -> Vec2 {
        self.items[item].pos
    }

    fn scale(&mut self, item: usize) -> Vec2 {
        self.items[item].scale
    }

    fn rot(&mut self, item: usize) -> f32 {
        self.items[item].rot
    }

    fn ungrouped_transform(
        &mut self,
        group: usize,
        item: usize,
        pos: Vec2,
        scale: Vec2,
        rot: f32,
    ) -> (Vec2, Vec2, f32) {
        self.log.push(Call::Ungroup(group, item));
        let g = &self.items[group];
        let it = &self.items[item];
        let offset = if it.absolute {
            g.offset
        } else {
            Vec2::new(2.0 * g.offset.x / it.dims.1, 2.0 * g.offset.y / it.dims.1)
        };
        (
            Vec2::new(pos.x + offset.x, pos.y + offset.y),
            Vec2::new(scale.x * g.scale.x, scale.y * g.scale.y),
            rot + g.rot,
        )
    }

    fn visible(&mut self, item: usize) -> bool {
        self.items[item].visible
    }

    fn locked(&mut self, item: usize) -> bool {
        self.items[item].locked
    }

    fn scale_ref(&mut self, item: usize) -> Vec2 {
        self.items[item].scale_ref
    }

    fn align(&mut self, item: usize) -> i32 {
        self.items[item].align
    }

    fn bounds_type(&mut self, item: usize) -> i32 {
        self.items[item].bounds_type
    }

    fn bounds_align(&mut self, item: usize) -> i32 {
        self.items[item].bounds_align
    }

    fn crop_to_bounds(&mut self, item: usize) -> bool {
        self.items[item].crop_to_bounds
    }

    fn crop(&mut self, item: usize) -> [i32; 4] {
        self.items[item].crop
    }

    fn id(&mut self, item: usize) -> i64 {
        self.items[item].id
    }

    fn absolute_coordinates(&mut self, item: usize) -> bool {
        self.items[item].absolute
    }

    fn pos_to_absolute(&mut self, item: usize, v: Vec2) -> Vec2 {
        self.log.push(Call::PosToAbsolute(item));
        let it = &self.items[item];
        let (cx, cy) = it.dims;
        let dst = Vec2::new((v.x * cy + cx) / 2.0, (v.y * cy + cy) / 2.0);
        if it.nudge { nudge(dst) } else { dst }
    }

    fn canvas_scale(&mut self, item: usize) -> Vec2 {
        self.log.push(Call::CanvasScale(item));
        let it = &self.items[item];
        if it.group_scene.is_some() {
            return it.scale;
        }
        let factor = it.dims.1 / it.scale_ref.y;
        Vec2::new(it.scale.x * factor, it.scale.y * factor)
    }

    fn bounds(&mut self, item: usize) -> Vec2 {
        self.items[item].bounds
    }

    fn size_to_absolute(&mut self, item: usize, v: Vec2) -> Vec2 {
        self.log.push(Call::SizeToAbsolute(item));
        let it = &self.items[item];
        let cy = it.dims.1;
        let dst = Vec2::new(v.x * cy / 2.0, v.y * cy / 2.0);
        if it.nudge { nudge(dst) } else { dst }
    }

    fn is_group(&mut self, item: usize) -> bool {
        self.items[item].group_scene.is_some()
    }

    fn group_scene(&mut self, group: usize) -> usize {
        self.items[group].group_scene.unwrap()
    }

    fn scale_filter(&mut self, item: usize) -> i32 {
        self.items[item].scale_filter
    }

    fn blend_method(&mut self, item: usize) -> i32 {
        self.items[item].blend_method
    }

    fn blend_type(&mut self, item: usize) -> i32 {
        self.items[item].blend_type
    }

    fn transition_save(&mut self, item: usize, show: bool) -> usize {
        self.log.push(Call::Transition(item, show));
        let o = self.obj();
        let duration = if show {
            self.items[item].show_duration
        } else {
            self.items[item].hide_duration
        };
        self.objs[o]
            .entries
            .push(("duration", Value::Int(duration)));
        o
    }

    fn private_settings(&mut self, item: usize) -> usize {
        self.items[item].private
    }

    fn full_lock(&mut self, scene: usize) {
        self.log.push(Call::Lock(scene));
        self.scenes[scene].lock += 1;
    }

    fn full_unlock(&mut self, scene: usize) {
        self.log.push(Call::Unlock(scene));
        self.scenes[scene].lock -= 1;
    }

    fn first_item(&mut self, scene: usize) -> Option<usize> {
        self.log.push(Call::First(scene));
        self.scenes[scene].first
    }

    fn next(&mut self, item: usize) -> Option<usize> {
        self.log.push(Call::Next(item));
        self.items[item].next
    }

    fn id_counter(&mut self, scene: usize) -> i64 {
        self.scenes[scene].id_counter
    }

    fn custom_size(&mut self, scene: usize) -> bool {
        self.scenes[scene].custom_size
    }

    fn cx(&mut self, scene: usize) -> u32 {
        self.log.push(Call::Cx(scene));
        self.scenes[scene].cx
    }

    fn cy(&mut self, scene: usize) -> u32 {
        self.log.push(Call::Cy(scene));
        self.scenes[scene].cy
    }
}

fn assert_near(actual: Vec2, x: f32, y: f32, what: &str) {
    assert!(
        (actual.x - x).abs() <= 0.01 && (actual.y - y).abs() <= 0.01,
        "{what}: expected ({x}, {y}), got ({}, {})",
        actual.x,
        actual.y
    );
}

/// Saves `scene` into new settings; the settings and its "items".
fn save(m: &mut Model, scene: usize) -> (usize, Vec<usize>) {
    let settings = m.obj();
    save_scene(m, scene, settings);
    let array = m.array_of(settings, "items");
    (settings, m.arrays[array].items.clone())
}

/// test_scene_save.c's plain item: every field away from its default.
fn plain(absolute: bool) -> (Model, usize, usize) {
    let mut m = Model::default();
    let scene = m.scene();
    let item = m.add(scene, c"save plain box", c"uuid-plain");
    let it = &mut m.items[item];
    it.absolute = absolute;
    let (cx, cy) = it.dims;
    let (px, py) = (480.0f32, 270.0f32);
    it.pos = if absolute {
        Vec2::new(px, py)
    } else {
        Vec2::new((2.0 * px - cx) / cy, 2.0 * py / cy - 1.0)
    };
    it.scale = Vec2::new(2.0, 0.5);
    it.rot = 45.0;
    it.align = 0;
    it.bounds_type = 2;
    it.bounds_align = 2;
    it.bounds = if absolute {
        Vec2::new(200.0, 100.0)
    } else {
        Vec2::new(400.0 / cy, 200.0 / cy)
    };
    it.crop_to_bounds = true;
    it.crop = [1, 2, 3, 4];
    it.scale_filter = 4;
    it.blend_method = 1;
    it.blend_type = 1;
    it.show_duration = 300;
    it.hide_duration = 0;
    it.visible = false;
    it.locked = true;
    let private = it.private;
    m.objs[private].entries.push(("mark", Value::Int(7)));
    (m, scene, item)
}

fn check_plain(absolute: bool) {
    let (mut m, scene, item) = plain(absolute);
    let (settings, entries) = save(&mut m, scene);
    assert_eq!(entries.len(), 1);
    let e = entries[0];

    let mut expected = vec![
        "name",
        "source_uuid",
        "visible",
        "locked",
        "rot",
        "scale_ref",
        "align",
        "bounds_type",
        "bounds_align",
        "bounds_crop",
        "crop_left",
        "crop_top",
        "crop_right",
        "crop_bottom",
        "id",
        "group_item_backup",
    ];
    if absolute {
        expected.extend(["pos", "scale", "bounds"]);
    } else {
        expected.extend([
            "pos",
            "pos_rel",
            "scale",
            "scale_rel",
            "bounds",
            "bounds_rel",
        ]);
    }
    expected.extend([
        "scale_filter",
        "blend_method",
        "blend_type",
        "show_transition",
        "hide_transition",
        "private_settings",
    ]);
    assert_eq!(m.keys(e), expected);

    let fields = [
        ("name", Value::Str("save plain box")),
        ("source_uuid", Value::Str("uuid-plain")),
        ("visible", Value::Bool(false)),
        ("locked", Value::Bool(true)),
        ("rot", Value::Double(45.0)),
        ("scale_ref", Value::Vec2(1920.0, 1080.0)),
        ("align", Value::Int(0)),
        ("bounds_type", Value::Int(2)),
        ("bounds_align", Value::Int(2)),
        ("bounds_crop", Value::Bool(true)),
        ("crop_left", Value::Int(1)),
        ("crop_top", Value::Int(2)),
        ("crop_right", Value::Int(3)),
        ("crop_bottom", Value::Int(4)),
        ("id", Value::Int(m.items[item].id)),
        ("group_item_backup", Value::Bool(false)),
    ];
    for (k, v) in fields {
        assert_eq!(m.entry(e, k), Some(&v), "{k}");
    }

    assert_near(m.vec2_of(e, "pos"), 480.0, 270.0, "pos");
    assert_near(m.vec2_of(e, "scale"), 2.0, 0.5, "scale");
    assert_near(m.vec2_of(e, "bounds"), 200.0, 100.0, "bounds");
    if !absolute {
        assert_near(
            m.vec2_of(e, "pos_rel"),
            (960.0 - 1920.0) / 1080.0,
            -0.5,
            "pos_rel",
        );
        assert_near(m.vec2_of(e, "scale_rel"), 2.0, 0.5, "scale_rel");
        assert_near(
            m.vec2_of(e, "bounds_rel"),
            400.0 / 1080.0,
            200.0 / 1080.0,
            "bounds_rel",
        );
    }

    assert_eq!(m.entry(e, "scale_filter"), Some(&Value::Str("lanczos")));
    assert_eq!(m.entry(e, "blend_method"), Some(&Value::Str("srgb_off")));
    assert_eq!(m.entry(e, "blend_type"), Some(&Value::Str("additive")));
    let show = m.obj_of(e, "show_transition");
    assert_eq!(m.entry(show, "duration"), Some(&Value::Int(300)));
    let hide = m.obj_of(e, "hide_transition");
    assert_eq!(m.entry(hide, "duration"), Some(&Value::Int(0)));
    let private = m.obj_of(e, "private_settings");
    assert_eq!(private, m.items[item].private);
    assert_eq!(m.entry(private, "mark"), Some(&Value::Int(7)));

    assert_eq!(m.keys(settings), vec!["id_counter", "custom_size", "items"]);
    assert_eq!(
        m.entry(settings, "id_counter"),
        Some(&Value::Int(m.items[item].id))
    );
    assert_eq!(m.entry(settings, "custom_size"), Some(&Value::Bool(false)));
}

#[test]
fn plain_item_relative() {
    check_plain(false);
}

#[test]
fn plain_item_absolute() {
    check_plain(true);
}

/// A scene with a plain item and a group of two children, the group's
/// content drawn 50, 40 pixels away from its own coordinates.
fn grouped(absolute: bool) -> (Model, usize, usize, usize, [usize; 2]) {
    let mut m = Model::default();
    let scene = m.scene();
    let outside = m.add(scene, c"save outside", c"uuid-outside");
    let (group, inner) = m.group(scene, c"save grp");
    let a = m.child(inner, c"save child a", c"uuid-a");
    let b = m.child(inner, c"save child b", c"uuid-b");
    m.scenes[inner].cx = 300;
    m.scenes[inner].cy = 100;
    m.items[group].offset = Vec2::new(50.0, 40.0);
    for (item, (x, y)) in [
        (outside, (10.0, 20.0)),
        (a, (100.0, 200.0)),
        (b, (300.0, 250.0)),
    ] {
        let it = &mut m.items[item];
        it.absolute = absolute;
        let (cx, cy) = it.dims;
        it.pos = if absolute {
            Vec2::new(x, y)
        } else {
            Vec2::new((2.0 * x - cx) / cy, 2.0 * y / cy - 1.0)
        };
    }
    m.items[group].absolute = absolute;
    (m, scene, group, inner, [a, b])
}

fn names(m: &Model, entries: &[usize]) -> Vec<(Value, Value)> {
    entries
        .iter()
        .map(|e| {
            (
                m.entry(*e, "name").unwrap().clone(),
                m.entry(*e, "group_item_backup").unwrap().clone(),
            )
        })
        .collect()
}

fn check_group(absolute: bool) {
    let (mut m, scene, group, inner, children) = grouped(absolute);
    let (settings, entries) = save(&mut m, scene);
    assert_eq!(
        names(&m, &entries),
        vec![
            (Value::Str("save outside"), Value::Bool(false)),
            (Value::Str("save child a"), Value::Bool(true)),
            (Value::Str("save child b"), Value::Bool(true)),
            (Value::Str("save grp"), Value::Bool(false)),
        ]
    );
    let expected = [(150.0, 240.0), (350.0, 290.0)];
    for (i, (x, y)) in expected.into_iter().enumerate() {
        let e = entries[i + 1];
        assert_near(m.vec2_of(e, "pos"), x, y, "backup pos");
        assert_eq!(m.entry(e, "id"), Some(&Value::Int(m.items[children[i]].id)));
        assert_eq!(m.entry(e, "pos_rel").is_some(), !absolute);
        if !absolute {
            assert_near(
                m.vec2_of(e, "pos_rel"),
                (2.0 * x - 1920.0) / 1080.0,
                2.0 * y / 1080.0 - 1.0,
                "backup pos_rel",
            );
        }
    }
    assert_near(m.vec2_of(entries[0], "pos"), 10.0, 20.0, "outside pos");
    assert_eq!(
        m.entry(settings, "id_counter"),
        Some(&Value::Int(m.items[group].id))
    );

    // obs_sceneitem_save() of the group: its children first, then it.
    let array = m.array_create();
    save_item(&mut m, array, group, None);
    let arr = m.arrays[array].items.clone();
    assert_eq!(names(&m, &arr), names(&m, &entries[1..]));

    // A child on its own is no backup, where it is in the group.
    let array = m.array_create();
    save_item(&mut m, array, children[0], None);
    let arr = m.arrays[array].items.clone();
    assert_eq!(arr.len(), 1);
    assert_eq!(
        m.entry(arr[0], "group_item_backup"),
        Some(&Value::Bool(false))
    );
    assert_near(m.vec2_of(arr[0], "pos"), 100.0, 200.0, "child alone");

    // The group's own scene: plain children and its custom size.
    let (settings, entries) = save(&mut m, inner);
    assert_eq!(
        names(&m, &entries),
        vec![
            (Value::Str("save child a"), Value::Bool(false)),
            (Value::Str("save child b"), Value::Bool(false)),
        ]
    );
    assert_eq!(
        m.keys(settings),
        vec!["id_counter", "custom_size", "cx", "cy", "items"]
    );
    assert_eq!(m.entry(settings, "custom_size"), Some(&Value::Bool(true)));
    assert_eq!(m.entry(settings, "cx"), Some(&Value::Int(300)));
    assert_eq!(m.entry(settings, "cy"), Some(&Value::Int(100)));
}

#[test]
fn group_relative() {
    check_group(false);
}

#[test]
fn group_absolute() {
    check_group(true);
}

fn check_custom_size(absolute: bool) {
    let mut m = Model::default();
    let scene = m.scene();
    m.scenes[scene].custom_size = true;
    m.scenes[scene].cx = 500;
    m.scenes[scene].cy = 400;
    let item = m.add(scene, c"save custom box", c"uuid-custom");
    let it = &mut m.items[item];
    it.dims = (500.0, 400.0);
    it.scale_ref = Vec2::new(500.0, 400.0);
    it.absolute = absolute;
    it.pos = if absolute {
        Vec2::new(100.0, 100.0)
    } else {
        Vec2::new(-0.75, -0.5)
    };
    let (settings, entries) = save(&mut m, scene);
    assert_eq!(
        m.keys(settings),
        vec!["id_counter", "custom_size", "cx", "cy", "items"]
    );
    assert_eq!(m.entry(settings, "custom_size"), Some(&Value::Bool(true)));
    assert_eq!(m.entry(settings, "cx"), Some(&Value::Int(500)));
    assert_eq!(m.entry(settings, "cy"), Some(&Value::Int(400)));
    let e = entries[0];
    assert_eq!(m.entry(e, "scale_ref"), Some(&Value::Vec2(500.0, 400.0)));
    assert_near(m.vec2_of(e, "pos"), 100.0, 100.0, "pos");
    assert_near(m.vec2_of(e, "scale"), 1.0, 1.0, "scale");
    if !absolute {
        assert_near(m.vec2_of(e, "pos_rel"), -0.75, -0.5, "pos_rel");
    }
}

#[test]
fn custom_size_relative() {
    check_custom_size(false);
}

#[test]
fn custom_size_absolute() {
    check_custom_size(true);
}

#[test]
fn empty_scene() {
    let mut m = Model::default();
    let scene = m.scene();
    let (settings, entries) = save(&mut m, scene);
    assert!(entries.is_empty());
    assert_eq!(m.entry(settings, "id_counter"), Some(&Value::Int(0)));
    assert_eq!(m.entry(settings, "custom_size"), Some(&Value::Bool(false)));
    assert_eq!(
        m.log,
        vec![
            Call::ArrayCreate(0),
            Call::Lock(scene),
            Call::First(scene),
            Call::Set(settings, "id_counter", Value::Int(0)),
            Call::Set(settings, "custom_size", Value::Bool(false)),
            Call::Unlock(scene),
            Call::Set(settings, "items", Value::Array(0)),
            Call::ArrayRelease(0),
        ]
    );
}

/// The absolute "scale" of a backup comes from the item's own scale, not
/// the ungrouped one, and "bounds" from its own bounds; the relative ones
/// are the ungrouped values (characterized, not endorsed).
#[test]
fn backup_absolute_scale_is_the_items_own() {
    let (mut m, _, group, _, children) = grouped(false);
    m.items[group].scale = Vec2::new(2.0, 3.0);
    m.items[group].rot = 10.0;
    m.items[children[0]].scale = Vec2::new(1.5, 0.5);
    m.items[children[0]].rot = 5.0;
    m.items[children[0]].bounds = Vec2::new(0.25, 0.125);
    let array = m.array_create();
    save_item(&mut m, array, group, None);
    let e = m.arrays[array].items[0];
    assert_near(m.vec2_of(e, "scale_rel"), 3.0, 1.5, "scale_rel");
    assert_near(m.vec2_of(e, "scale"), 1.5, 0.5, "scale");
    assert_eq!(m.entry(e, "rot"), Some(&Value::Double(15.0)));
    assert_near(m.vec2_of(e, "bounds_rel"), 0.25, 0.125, "bounds_rel");
    assert_near(m.vec2_of(e, "bounds"), 135.0, 67.5, "bounds");
}

/// The group's scene is fully locked while its children are written, and
/// only then; the scene's own lock is held through its walk.
#[test]
fn group_scene_locked_around_its_children() {
    let (mut m, scene, _, inner, _) = grouped(true);
    let settings = m.obj();
    save_scene(&mut m, scene, settings);
    let steps: Vec<String> = m
        .log
        .iter()
        .filter_map(|c| match c {
            Call::Lock(s) => Some(format!("lock {s}")),
            Call::Unlock(s) => Some(format!("unlock {s}")),
            Call::PushBack(_, o) => Some(format!("push {:?}", m.entry(*o, "name").unwrap())),
            _ => None,
        })
        .collect();
    // outside, then a and b under the group scene's lock, then the group.
    assert_eq!(
        steps,
        vec![
            format!("lock {scene}"),
            "push Str(\"save outside\")".to_owned(),
            format!("lock {inner}"),
            "push Str(\"save child a\")".to_owned(),
            "push Str(\"save child b\")".to_owned(),
            format!("unlock {inner}"),
            "push Str(\"save grp\")".to_owned(),
            format!("unlock {scene}"),
        ]
    );
    assert_eq!(m.lock_of_item_parent(scene), 0);
    assert_eq!(m.lock_of_item_parent(inner), 0);
}

/// A group in a group: the inner group's children are backups of the inner
/// group, the inner group a backup of the outer one.
#[test]
fn nested_group_backups() {
    let mut m = Model::default();
    let scene = m.scene();
    let (outer, outer_scene) = m.group(scene, c"outer");
    let (inner, inner_scene) = m.group(outer_scene, c"inner");
    let leaf = m.child(inner_scene, c"leaf", c"uuid-leaf");
    m.items[outer].offset = Vec2::new(10.0, 0.0);
    m.items[inner].offset = Vec2::new(0.0, 20.0);
    for item in [outer, inner, leaf] {
        m.items[item].absolute = true;
    }
    let (_, entries) = save(&mut m, scene);
    assert_eq!(
        names(&m, &entries),
        vec![
            (Value::Str("leaf"), Value::Bool(true)),
            (Value::Str("inner"), Value::Bool(true)),
            (Value::Str("outer"), Value::Bool(false)),
        ]
    );
    let ungroups: Vec<&Call> = m
        .log
        .iter()
        .filter(|c| matches!(c, Call::Ungroup(..)))
        .collect();
    assert_eq!(
        ungroups,
        vec![&Call::Ungroup(outer, inner), &Call::Ungroup(inner, leaf)]
    );
    assert_near(m.vec2_of(entries[0], "pos"), 0.0, 20.0, "leaf");
    assert_near(m.vec2_of(entries[1], "pos"), 10.0, 0.0, "inner");
}

/// obs_sceneitem_save(): the entry goes after what the array holds.
#[test]
fn save_item_appends() {
    let (mut m, _, item) = plain(false);
    let array = m.array_create();
    let first = m.obj();
    m.arrays[array].items.push(first);
    save_item(&mut m, array, item, None);
    let arr = &m.arrays[array].items;
    assert_eq!(arr.len(), 2);
    assert_eq!(arr[0], first);
    assert_eq!(m.entry(arr[1], "name"), Some(&Value::Str("save plain box")));
}

/// Every object made is held once by what it was put in: the entries by the
/// array, the transitions by the entry, the array by the settings.
#[test]
fn references_balance() {
    let (mut m, scene, group, _, _) = grouped(false);
    m.items[group].show_duration = 100;
    let before = m.objs.len();
    let settings = m.obj();
    save_scene(&mut m, scene, settings);
    for (index, obj) in m.objs.iter().enumerate().skip(before + 1) {
        assert_eq!(obj.refs, 1, "object {index}");
    }
    for (index, array) in m.arrays.iter().enumerate() {
        assert_eq!(array.refs, 1, "array {index}");
    }
    // The private settings: the item's, plus the entry's.
    assert_eq!(m.objs[m.items[group].private].refs, 2);
}

/// The full call order for one item with relative coordinates.
#[test]
fn call_order_relative_item() {
    let (mut m, scene, item) = plain(false);
    m.log.clear();
    let settings = m.obj();
    save_scene(&mut m, scene, settings);
    let a = 0;
    let e = settings + 1;
    let show = e + 1;
    let hide = e + 2;
    let private = m.items[item].private;
    let it = m.items[item].clone();
    let pos_abs = Vec2::new(480.0, 270.0);
    let scale_abs = Vec2::new(2.0, 0.5);
    let bounds_abs = Vec2::new(200.0, 100.0);
    let s = |k, v| Call::Set(e, k, v);
    assert_eq!(
        m.log,
        vec![
            Call::ArrayCreate(a),
            Call::Lock(scene),
            Call::First(scene),
            Call::DataCreate(e),
            Call::Name(item),
            Call::Uuid(item),
            s("name", Value::Str("save plain box")),
            s("source_uuid", Value::Str("uuid-plain")),
            s("visible", Value::Bool(false)),
            s("locked", Value::Bool(true)),
            s("rot", Value::Double(45.0)),
            s("scale_ref", Value::Vec2(1920.0, 1080.0)),
            s("align", Value::Int(0)),
            s("bounds_type", Value::Int(2)),
            s("bounds_align", Value::Int(2)),
            s("bounds_crop", Value::Bool(true)),
            s("crop_left", Value::Int(1)),
            s("crop_top", Value::Int(2)),
            s("crop_right", Value::Int(3)),
            s("crop_bottom", Value::Int(4)),
            s("id", Value::Int(it.id)),
            s("group_item_backup", Value::Bool(false)),
            Call::PosToAbsolute(item),
            s("pos", Value::Vec2(pos_abs.x, pos_abs.y)),
            s("pos_rel", Value::Vec2(it.pos.x, it.pos.y)),
            Call::CanvasScale(item),
            s("scale", Value::Vec2(scale_abs.x, scale_abs.y)),
            s("scale_rel", Value::Vec2(it.scale.x, it.scale.y)),
            Call::SizeToAbsolute(item),
            s("bounds", Value::Vec2(bounds_abs.x, bounds_abs.y)),
            s("bounds_rel", Value::Vec2(it.bounds.x, it.bounds.y)),
            s("scale_filter", Value::Str("lanczos")),
            s("blend_method", Value::Str("srgb_off")),
            s("blend_type", Value::Str("additive")),
            Call::Transition(item, true),
            s("show_transition", Value::Obj(show)),
            Call::DataRelease(show),
            Call::Transition(item, false),
            s("hide_transition", Value::Obj(hide)),
            Call::DataRelease(hide),
            s("private_settings", Value::Obj(private)),
            Call::PushBack(a, e),
            Call::DataRelease(e),
            Call::Next(item),
            Call::Set(settings, "id_counter", Value::Int(it.id)),
            Call::Set(settings, "custom_size", Value::Bool(false)),
            Call::Unlock(scene),
            Call::Set(settings, "items", Value::Array(a)),
            Call::ArrayRelease(a),
        ]
    );
}

/// A backup with absolute coordinates: the ungrouped transform right after
/// the name and uuid, and no conversion.
#[test]
fn call_order_absolute_backup() {
    let (mut m, _, group, _, children) = grouped(true);
    m.log.clear();
    let array = m.array_create();
    save_item(&mut m, array, children[1], Some(group));
    let calls: Vec<&Call> = m
        .log
        .iter()
        .filter(|c| !matches!(c, Call::Set(..)))
        .collect();
    let e = m.arrays[array].items[0];
    assert_eq!(
        calls,
        vec![
            &Call::ArrayCreate(array),
            &Call::DataCreate(e),
            &Call::Name(children[1]),
            &Call::Uuid(children[1]),
            &Call::Ungroup(group, children[1]),
            &Call::Transition(children[1], true),
            &Call::DataRelease(e + 1),
            &Call::Transition(children[1], false),
            &Call::DataRelease(e + 2),
            &Call::PushBack(array, e),
            &Call::DataRelease(e),
        ]
    );
    assert_eq!(m.entry(e, "group_item_backup"), Some(&Value::Bool(true)));
    assert_near(m.vec2_of(e, "pos"), 350.0, 290.0, "pos");
}

/// A value outside its enum is saved under the fallback name, and a
/// negative alignment (a uint32_t past INT_MAX cast to int) as it is.
#[test]
fn out_of_range_values() {
    let (mut m, scene, item) = plain(true);
    m.items[item].scale_filter = 99;
    m.items[item].blend_method = -1;
    m.items[item].blend_type = 7;
    m.items[item].align = i32::MIN;
    m.items[item].id = i64::MAX;
    let (_, entries) = save(&mut m, scene);
    let e = entries[0];
    assert_eq!(m.entry(e, "scale_filter"), Some(&Value::Str("disable")));
    assert_eq!(m.entry(e, "blend_method"), Some(&Value::Str("default")));
    assert_eq!(m.entry(e, "blend_type"), Some(&Value::Str("normal")));
    assert_eq!(m.entry(e, "align"), Some(&Value::Int(i64::from(i32::MIN))));
    assert_eq!(m.entry(e, "id"), Some(&Value::Int(i64::MAX)));
}
