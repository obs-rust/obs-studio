//! Tier 1 mirrors test_scene_dimensions.c through the safe core. The model is
//! an item's parent (none, a scene or a group's scene), the parent's group
//! flag and weak canvas reference (none, a live canvas with a base size, or
//! one whose canvas is gone), each scene's own size and the main canvas mix
//! (none, or one with a base size). Every read is recorded, so the order, the
//! reference read again for each axis and the reads the original skips are
//! pinned too. The real items, scenes, canvases and mixes stay Tier 2 and
//! Tier 3.
use obs_scene::scene_dimensions::{Dimensions, scene_dimensions};
use proptest::prelude::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Call {
    Parent,
    IsGroup(usize),
    Canvas(usize),
    MainMix,
    MixWidth,
    MixHeight,
    CanvasWidth(Option<u32>),
    CanvasHeight(Option<u32>),
    SceneWidth(usize),
    SceneHeight(usize),
}
use Call::*;

#[derive(Clone, Debug, Default)]
struct Scene {
    group: bool,
    /// The weak references `scene->source->canvas` gives, read by read; the
    /// last one stays.
    canvas: Vec<Option<u32>>,
    size: (u32, u32),
}

#[derive(Clone, Debug, Default)]
struct Model {
    parent: Option<usize>,
    scenes: Vec<Scene>,
    /// Each weak reference's canvas base size; `None` once it is gone.
    canvases: Vec<Option<(u32, u32)>>,
    mix: Option<(u32, u32)>,
    reads: usize,
    calls: Vec<Call>,
}

impl Model {
    fn with_parent(scene: Scene) -> Self {
        Self {
            parent: Some(0),
            scenes: vec![scene],
            ..Self::default()
        }
    }

    fn base(&self, canvas: Option<u32>) -> Option<(u32, u32)> {
        canvas.and_then(|weak| self.canvases.get(weak as usize).copied().flatten())
    }
}

impl Dimensions for Model {
    type Item = ();
    type Scene = usize;
    type Canvas = u32;
    type Mix = ();

    fn parent(&mut self, _item: ()) -> Option<usize> {
        self.calls.push(Parent);
        self.parent
    }

    fn is_group(&mut self, scene: usize) -> bool {
        self.calls.push(IsGroup(scene));
        self.scenes[scene].group
    }

    fn canvas(&mut self, scene: usize) -> Option<u32> {
        self.calls.push(Canvas(scene));
        let reads = &self.scenes[scene].canvas;
        let weak = reads[self.reads.min(reads.len() - 1)];
        self.reads += 1;
        weak
    }

    fn main_mix(&mut self) -> Option<()> {
        self.calls.push(MainMix);
        self.mix.map(|_| ())
    }

    fn mix_width(&mut self, _mix: ()) -> u32 {
        self.calls.push(MixWidth);
        self.mix.expect("only with a mix").0
    }

    fn mix_height(&mut self, _mix: ()) -> u32 {
        self.calls.push(MixHeight);
        self.mix.expect("only with a mix").1
    }

    fn canvas_width(&mut self, canvas: Option<u32>) -> u32 {
        self.calls.push(CanvasWidth(canvas));
        self.base(canvas).map_or(0, |base| base.0)
    }

    fn canvas_height(&mut self, canvas: Option<u32>) -> u32 {
        self.calls.push(CanvasHeight(canvas));
        self.base(canvas).map_or(0, |base| base.1)
    }

    fn scene_width(&mut self, scene: usize) -> u32 {
        self.calls.push(SceneWidth(scene));
        self.scenes[scene].size.0
    }

    fn scene_height(&mut self, scene: usize) -> u32 {
        self.calls.push(SceneHeight(scene));
        self.scenes[scene].size.1
    }
}

fn run(model: &mut Model) -> (f32, f32) {
    model.calls.clear();
    model.reads = 0;
    scene_dimensions(model, ())
}

fn scene(size: (u32, u32), canvas: Option<u32>) -> Scene {
    Scene {
        group: false,
        canvas: vec![canvas],
        size,
    }
}

fn group(canvas: Option<u32>) -> Scene {
    Scene {
        group: true,
        canvas: vec![canvas],
        // A group's own size, which no branch reads.
        size: (0, 0),
    }
}

/// An item of a scene reads the scene's size (its custom size, its canvas's
/// or the main canvas's, all inside `scene_getwidth()`), never the canvas or
/// the main mix itself.
#[test]
fn scene_item_reads_its_scene_size() {
    let mut model = Model::with_parent(scene((1280, 720), Some(0)));
    model.canvases = vec![Some((640, 360))];
    model.mix = Some((800, 600));
    assert_eq!(run(&mut model), (1280.0, 720.0));
    assert_eq!(
        model.calls,
        [Parent, IsGroup(0), SceneWidth(0), SceneHeight(0)]
    );

    // Width and height are read on their own.
    model.scenes[0].size = (300, 0);
    assert_eq!(run(&mut model), (300.0, 0.0));
}

/// A group with a canvas: that canvas's base size through the weak
/// reference, read again for each axis; not the group's own size, not the
/// main mix.
#[test]
fn group_item_reads_group_canvas() {
    let mut model = Model::with_parent(group(Some(0)));
    model.canvases = vec![Some((1280, 720))];
    model.mix = Some((800, 600));
    assert_eq!(run(&mut model), (1280.0, 720.0));
    assert_eq!(
        model.calls,
        [
            Parent,
            IsGroup(0),
            Canvas(0),
            Canvas(0),
            CanvasWidth(Some(0)),
            Canvas(0),
            CanvasHeight(Some(0)),
        ]
    );
}

/// A canvas that is gone answers 0x0, with no fallback to the main mix.
#[test]
fn group_item_reads_zero_when_canvas_gone() {
    let mut model = Model::with_parent(group(Some(0)));
    model.canvases = vec![None];
    model.mix = Some((800, 600));
    assert_eq!(run(&mut model), (0.0, 0.0));
    assert!(!model.calls.contains(&MainMix));
}

/// The reference is read again for each axis: a change between the reads
/// is seen, down to NULL.
#[test]
fn group_canvas_read_again_for_each_axis() {
    let mut model = Model::with_parent(Scene {
        group: true,
        canvas: vec![Some(0), Some(0), Some(1)],
        size: (0, 0),
    });
    model.canvases = vec![Some((10, 20)), Some((30, 40))];
    assert_eq!(run(&mut model), (10.0, 40.0));
    assert_eq!(model.calls[6], CanvasHeight(Some(1)));

    model.scenes[0].canvas = vec![Some(0), Some(1), None];
    assert_eq!(run(&mut model), (30.0, 0.0));
    assert_eq!(model.calls[4], CanvasWidth(Some(1)));
    assert_eq!(model.calls[6], CanvasHeight(None));
}

/// A group with no canvas: the main canvas mix's base size, 0x0 with no mix.
#[test]
fn group_item_without_canvas_reads_main_mix() {
    let mut model = Model::with_parent(group(None));
    assert_eq!(run(&mut model), (0.0, 0.0));
    assert_eq!(model.calls, [Parent, IsGroup(0), Canvas(0), MainMix]);

    model.mix = Some((800, 600));
    assert_eq!(run(&mut model), (800.0, 600.0));
    assert_eq!(
        model.calls,
        [Parent, IsGroup(0), Canvas(0), MainMix, MixWidth, MixHeight]
    );

    model.mix = Some((1024, 0));
    assert_eq!(run(&mut model), (1024.0, 0.0));
}

/// An item with no parent: the main canvas mix, 0x0 with no mix (#2253).
#[test]
fn item_without_parent_reads_main_mix() {
    let mut model = Model::default();
    assert_eq!(run(&mut model), (0.0, 0.0));
    assert_eq!(model.calls, [Parent, MainMix]);

    model.mix = Some((800, 600));
    assert_eq!(run(&mut model), (800.0, 600.0));
    assert_eq!(model.calls, [Parent, MainMix, MixWidth, MixHeight]);
}

/// A plain scene with no canvas still asks the scene, not the main mix.
#[test]
fn plain_scene_without_canvas_asks_the_scene() {
    let mut model = Model::with_parent(scene((5, 7), None));
    model.mix = Some((800, 600));
    assert_eq!(run(&mut model), (5.0, 7.0));
    assert_eq!(
        model.calls,
        [Parent, IsGroup(0), SceneWidth(0), SceneHeight(0)]
    );
}

/// `(float)` of a `uint32_t`: rounded to nearest, ties to even.
#[test]
fn sizes_convert_as_c_casts() {
    let mut model = Model::with_parent(scene((u32::MAX, 16_777_217), None));
    assert_eq!(run(&mut model), (4_294_967_296.0, 16_777_216.0));
    model.scenes[0].size = (16_777_219, 16_777_221);
    assert_eq!(run(&mut model), (16_777_220.0, 16_777_220.0));
}

/// What the original answers for a model: the spec, written out.
fn expected(model: &Model) -> (f32, f32) {
    let main = || model.mix.map_or((0.0, 0.0), |(w, h)| (w as f32, h as f32));
    let Some(parent) = model.parent else {
        return main();
    };
    let scene = &model.scenes[parent];
    let read = |n: usize| scene.canvas[n.min(scene.canvas.len() - 1)];
    if scene.group && read(0).is_none() {
        main()
    } else if scene.group {
        (
            model.base(read(1)).map_or(0, |b| b.0) as f32,
            model.base(read(2)).map_or(0, |b| b.1) as f32,
        )
    } else {
        (scene.size.0 as f32, scene.size.1 as f32)
    }
}

fn weak() -> impl Strategy<Value = Option<u32>> {
    prop_oneof![Just(None), (0u32..3).prop_map(Some)]
}

proptest! {
    #![proptest_config(ProptestConfig {
        cases: obs_c_oracle::parity::cases(256), failure_persistence: None,
        ..ProptestConfig::default()
    })]
    #[test]
    fn every_branch_answers_the_spec(
        has_parent in any::<bool>(),
        group in any::<bool>(),
        canvas in proptest::collection::vec(weak(), 1..=3),
        size in any::<(u32, u32)>(),
        canvases in proptest::collection::vec(proptest::option::of(any::<(u32, u32)>()), 3),
        mix in proptest::option::of(any::<(u32, u32)>()),
    ) {
        let mut model = Model {
            parent: has_parent.then_some(0),
            scenes: vec![Scene { group, canvas, size }],
            canvases,
            mix,
            ..Model::default()
        };
        let want = expected(&model);
        let got = run(&mut model);
        prop_assert_eq!(got.0.to_bits(), want.0.to_bits());
        prop_assert_eq!(got.1.to_bits(), want.1.to_bits());
        prop_assert_eq!(model.calls[0], Parent);
    }
}
