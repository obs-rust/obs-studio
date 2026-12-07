//! Tier 1 mirrors test_scene_size.c through the safe core. The model is a
//! scene's custom-size flag and stored size, its weak canvas reference (none,
//! a live canvas with a base size, or one whose canvas is gone) and the main
//! canvas mix (none, or one with a base size). Every read is recorded, so the
//! order and the reads the original skips are pinned too. The real scenes,
//! canvases and mixes stay Tier 2 and Tier 3.
use obs_scene::scene_size::{Axis, Size, scene_size};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Call {
    Custom,
    Stored(Axis),
    Canvas,
    CanvasBase(u32, Axis),
    MainMix,
    MainBase(Axis),
}

/// A scene's weak canvas reference: the reference's id and, while its
/// canvas lives, the canvas's base size.
#[derive(Clone, Copy, Debug)]
struct Weak {
    id: u32,
    base: Option<(u32, u32)>,
}

#[derive(Default)]
struct Model {
    custom: bool,
    stored: (u32, u32),
    canvas: Option<Weak>,
    main: Option<(u32, u32)>,
    calls: Vec<Call>,
}

fn pick((cx, cy): (u32, u32), axis: Axis) -> u32 {
    match axis {
        Axis::Width => cx,
        Axis::Height => cy,
    }
}

impl Size for Model {
    type Canvas = u32;

    fn custom_size(&mut self) -> bool {
        self.calls.push(Call::Custom);
        self.custom
    }

    fn stored(&mut self, axis: Axis) -> u32 {
        self.calls.push(Call::Stored(axis));
        pick(self.stored, axis)
    }

    fn canvas(&mut self) -> Option<u32> {
        self.calls.push(Call::Canvas);
        self.canvas.map(|weak| weak.id)
    }

    fn canvas_base(&mut self, canvas: u32, axis: Axis) -> u32 {
        self.calls.push(Call::CanvasBase(canvas, axis));
        let weak = self.canvas.expect("a weak reference was read");
        assert_eq!(weak.id, canvas, "the reference read just before");
        weak.base.map_or(0, |base| pick(base, axis))
    }

    fn main_mix(&mut self) -> bool {
        self.calls.push(Call::MainMix);
        self.main.is_some()
    }

    fn main_base(&mut self, axis: Axis) -> u32 {
        self.calls.push(Call::MainBase(axis));
        pick(self.main.expect("only with a main mix"), axis)
    }
}

/// Both callbacks, each from a fresh log: the answers and each call's reads.
fn sizes(model: &mut Model) -> ((u32, u32), Vec<Call>, Vec<Call>) {
    model.calls.clear();
    let cx = scene_size(model, Axis::Width);
    let width_calls = std::mem::take(&mut model.calls);
    let cy = scene_size(model, Axis::Height);
    let height_calls = std::mem::take(&mut model.calls);
    ((cx, cy), width_calls, height_calls)
}

fn live(id: u32, cx: u32, cy: u32) -> Option<Weak> {
    Some(Weak {
        id,
        base: Some((cx, cy)),
    })
}

/// scene_answers_its_canvas_size and scene_answers_its_own_canvas_not_main:
/// the canvas's base size, the main mix never read.
#[test]
fn scene_on_canvas_answers_canvas_base() {
    let mut model = Model {
        canvas: live(7, 640, 360),
        main: Some((1280, 720)),
        ..Model::default()
    };
    let (size, width, height) = sizes(&mut model);
    assert_eq!(size, (640, 360));
    assert_eq!(
        width,
        [Call::Custom, Call::Canvas, Call::CanvasBase(7, Axis::Width)]
    );
    assert_eq!(
        height,
        [
            Call::Custom,
            Call::Canvas,
            Call::CanvasBase(7, Axis::Height)
        ]
    );

    // Read at the call: a new base size is seen at once; 0 stays 0.
    model.canvas = live(7, 300, 200);
    assert_eq!(sizes(&mut model).0, (300, 200));
    model.canvas = live(7, 0, 0);
    assert_eq!(sizes(&mut model).0, (0, 0));
}

/// custom_size_wins: the stored size, nothing else read; a stored 0 too.
#[test]
fn custom_size_answers_stored_size() {
    for stored in [(500, 400), (0, 0), (7, 0), (u32::MAX, 1)] {
        for canvas in [None, live(3, 1920, 1080)] {
            for main in [None, Some((800, 600))] {
                let mut model = Model {
                    custom: true,
                    stored,
                    canvas,
                    main,
                    ..Model::default()
                };
                let (size, width, height) = sizes(&mut model);
                assert_eq!(size, stored);
                assert_eq!(width, [Call::Custom, Call::Stored(Axis::Width)]);
                assert_eq!(height, [Call::Custom, Call::Stored(Axis::Height)]);
            }
        }
    }
}

/// group_answers_its_stored_size: a group always has a custom size, so an
/// empty group answers 0x0 on a sized canvas.
#[test]
fn empty_group_answers_zero_on_sized_canvas() {
    let mut model = Model {
        custom: true,
        canvas: live(1, 1280, 720),
        main: Some((1280, 720)),
        ..Model::default()
    };
    assert_eq!(sizes(&mut model).0, (0, 0));
    model.stored = (40, 30);
    assert_eq!(sizes(&mut model).0, (40, 30));
}

/// gone_canvas_answers_zero: the canvas branch answers 0 on its own, the
/// main mix never read.
#[test]
fn gone_canvas_answers_zero_without_fallback() {
    let mut model = Model {
        canvas: Some(Weak { id: 9, base: None }),
        main: Some((800, 600)),
        ..Model::default()
    };
    let (size, width, height) = sizes(&mut model);
    assert_eq!(size, (0, 0));
    assert_eq!(
        width,
        [Call::Custom, Call::Canvas, Call::CanvasBase(9, Axis::Width)]
    );
    assert_eq!(
        height,
        [
            Call::Custom,
            Call::Canvas,
            Call::CanvasBase(9, Axis::Height)
        ]
    );
}

/// no_canvas_answers_main_mix: the main mix's base size, then 0 without a
/// mix.
#[test]
fn no_canvas_answers_main_mix_base() {
    let mut model = Model {
        main: Some((800, 600)),
        ..Model::default()
    };
    let (size, width, height) = sizes(&mut model);
    assert_eq!(size, (800, 600));
    assert_eq!(
        width,
        [
            Call::Custom,
            Call::Canvas,
            Call::MainMix,
            Call::MainBase(Axis::Width)
        ]
    );
    assert_eq!(
        height,
        [
            Call::Custom,
            Call::Canvas,
            Call::MainMix,
            Call::MainBase(Axis::Height)
        ]
    );

    model.main = Some((1024, 768));
    assert_eq!(sizes(&mut model).0, (1024, 768));

    // A custom size still wins.
    model.custom = true;
    model.stored = (50, 60);
    assert_eq!(sizes(&mut model).0, (50, 60));
}

/// No canvas and no main mix yet (#2253): 0x0, no size read.
#[test]
fn no_canvas_no_mix_answers_zero() {
    let mut model = Model::default();
    let (size, width, height) = sizes(&mut model);
    assert_eq!(size, (0, 0));
    assert_eq!(width, [Call::Custom, Call::Canvas, Call::MainMix]);
    assert_eq!(height, [Call::Custom, Call::Canvas, Call::MainMix]);
}

/// Every combination answers as the original's branches in order.
#[test]
fn every_combination_follows_the_branch_order() {
    for custom in [false, true] {
        for canvas in [None, live(2, 11, 12), Some(Weak { id: 2, base: None })] {
            for main in [None, Some((21, 22))] {
                let mut model = Model {
                    custom,
                    stored: (31, 32),
                    canvas,
                    main,
                    ..Model::default()
                };
                let expected = if custom {
                    (31, 32)
                } else if let Some(weak) = canvas {
                    weak.base.unwrap_or((0, 0))
                } else {
                    main.unwrap_or((0, 0))
                };
                assert_eq!(
                    sizes(&mut model).0,
                    expected,
                    "{custom} {canvas:?} {main:?}"
                );
            }
        }
    }
}
