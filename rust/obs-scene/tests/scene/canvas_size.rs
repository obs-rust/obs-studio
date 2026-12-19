//! Tier 1 mirrors test_scene_canvas_size.c through the safe core. The model is
//! one weak reference whose canvas is there or gone, with a base size. Every
//! call is recorded, so the order (upgrade, read, release), the one axis each
//! read touches and the release that follows only a successful upgrade are
//! pinned too, and the strong count is checked balanced. The real canvases
//! stay Tier 2 and Tier 3.
use obs_scene::canvas_size::{CanvasSize, canvas_height, canvas_width};
use proptest::prelude::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Call {
    Upgrade,
    Width,
    Height,
    Release,
}
use Call::*;

#[derive(Clone, Debug, Default)]
struct Model {
    alive: bool,
    cx: u32,
    cy: u32,
    strong: i64,
    calls: Vec<Call>,
}

impl Model {
    fn alive(cx: u32, cy: u32) -> Self {
        Self {
            alive: true,
            cx,
            cy,
            ..Self::default()
        }
    }
}

impl CanvasSize for Model {
    type Weak = ();
    type Canvas = ();

    fn upgrade(&mut self, _weak: ()) -> Option<()> {
        self.calls.push(Upgrade);
        if self.alive {
            self.strong += 1;
            Some(())
        } else {
            None
        }
    }

    fn base_width(&mut self, _canvas: ()) -> u32 {
        self.calls.push(Width);
        assert!(self.strong > 0, "width read without a reference");
        self.cx
    }

    fn base_height(&mut self, _canvas: ()) -> u32 {
        self.calls.push(Height);
        assert!(self.strong > 0, "height read without a reference");
        self.cy
    }

    fn release(&mut self, _canvas: ()) {
        self.calls.push(Release);
        self.strong -= 1;
    }
}

#[test]
fn width_reads_the_canvas_base_width() {
    let mut m = Model::alive(640, 360);
    assert_eq!(canvas_width(&mut m, ()), 640);
    assert_eq!(m.calls, [Upgrade, Width, Release]);
    assert_eq!(m.strong, 0);
}

#[test]
fn height_reads_the_canvas_base_height() {
    let mut m = Model::alive(640, 360);
    assert_eq!(canvas_height(&mut m, ()), 360);
    assert_eq!(m.calls, [Upgrade, Height, Release]);
    assert_eq!(m.strong, 0);
}

#[test]
fn each_axis_on_its_own() {
    let mut m = Model::alive(0, 480);
    assert_eq!(canvas_width(&mut m, ()), 0);
    assert_eq!(canvas_height(&mut m, ()), 480);
    let mut m = Model::alive(720, 0);
    assert_eq!(canvas_width(&mut m, ()), 720);
    assert_eq!(canvas_height(&mut m, ()), 0);
    assert_eq!(m.calls, [Upgrade, Width, Release, Upgrade, Height, Release]);
}

#[test]
fn a_gone_canvas_reads_zero_and_releases_nothing() {
    let mut m = Model {
        cx: 640,
        cy: 360,
        ..Model::default()
    };
    assert_eq!(canvas_width(&mut m, ()), 0);
    assert_eq!(canvas_height(&mut m, ()), 0);
    assert_eq!(m.calls, [Upgrade, Upgrade]);
    assert_eq!(m.strong, 0);
}

#[test]
fn repeated_reads_leave_the_count_balanced() {
    let mut m = Model::alive(320, 240);
    for _ in 0..16 {
        assert_eq!(canvas_width(&mut m, ()), 320);
        assert_eq!(canvas_height(&mut m, ()), 240);
    }
    assert_eq!(m.strong, 0);
    assert_eq!(m.calls.len(), 16 * 6);
}

proptest! {
    #![proptest_config(ProptestConfig {
        failure_persistence: None,
        ..ProptestConfig::default()
    })]
    #[test]
    fn matches_the_original(alive: bool, cx: u32, cy: u32) {
        let mut m = Model { alive, cx, cy, ..Model::default() };
        let w = canvas_width(&mut m, ());
        let h = canvas_height(&mut m, ());
        prop_assert_eq!((w, h), if alive { (cx, cy) } else { (0, 0) });
        let expected: Vec<Call> = if alive {
            vec![Upgrade, Width, Release, Upgrade, Height, Release]
        } else {
            vec![Upgrade, Upgrade]
        };
        prop_assert_eq!(m.calls, expected);
        prop_assert_eq!(m.strong, 0);
    }
}
