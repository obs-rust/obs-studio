//! Tier 1 mirrors test_scene_canvas_size.c through the safe core. The model is
//! one weak reference whose canvas is there or gone, with a base size. Every
//! call is recorded, so the order (enter the gate, look, read, leave) and the one
//! axis each read touches are pinned too. A read takes no strong reference
//! (#7763), and the canvas is looked at only inside the gate. The real canvases
//! stay Tier 2 and Tier 3.
use std::cell::RefCell;
use std::rc::Rc;

use obs_scene::canvas_size::{CanvasSize, canvas_height, canvas_width};
use proptest::prelude::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Call {
    Enter,
    Look,
    Width,
    Height,
    Leave,
}
use Call::*;

#[derive(Clone, Debug, Default)]
struct Model {
    alive: bool,
    cx: u32,
    cy: u32,
    calls: Rc<RefCell<Vec<Call>>>,
}

/// Leaves the gate when dropped.
struct Inside(Rc<RefCell<Vec<Call>>>);

impl Drop for Inside {
    fn drop(&mut self) {
        self.0.borrow_mut().push(Leave);
    }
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

    fn call(&self, call: Call) {
        let mut calls = self.calls.borrow_mut();
        let entered = calls.iter().filter(|&&call| call == Enter).count();
        let left = calls.iter().filter(|&&call| call == Leave).count();
        assert_eq!(entered, left + 1, "{call:?} outside the gate");
        calls.push(call);
    }

    fn calls(&self) -> Vec<Call> {
        self.calls.borrow().clone()
    }
}

impl CanvasSize for Model {
    type Weak = ();
    type Canvas = ();
    type Reading = Inside;

    fn enter(&mut self) -> Inside {
        self.calls.borrow_mut().push(Enter);
        Inside(Rc::clone(&self.calls))
    }

    fn live(&mut self, _weak: ()) -> Option<()> {
        self.call(Look);
        self.alive.then_some(())
    }

    fn base_width(&mut self, _canvas: ()) -> u32 {
        self.call(Width);
        self.cx
    }

    fn base_height(&mut self, _canvas: ()) -> u32 {
        self.call(Height);
        self.cy
    }
}

#[test]
fn width_reads_the_canvas_base_width() {
    let mut m = Model::alive(640, 360);
    assert_eq!(canvas_width(&mut m, ()), 640);
    assert_eq!(m.calls(), [Enter, Look, Width, Leave]);
}

#[test]
fn height_reads_the_canvas_base_height() {
    let mut m = Model::alive(640, 360);
    assert_eq!(canvas_height(&mut m, ()), 360);
    assert_eq!(m.calls(), [Enter, Look, Height, Leave]);
}

#[test]
fn each_axis_on_its_own() {
    let mut m = Model::alive(0, 480);
    assert_eq!(canvas_width(&mut m, ()), 0);
    assert_eq!(canvas_height(&mut m, ()), 480);
    let mut m = Model::alive(720, 0);
    assert_eq!(canvas_width(&mut m, ()), 720);
    assert_eq!(canvas_height(&mut m, ()), 0);
    assert_eq!(
        m.calls(),
        [Enter, Look, Width, Leave, Enter, Look, Height, Leave]
    );
}

#[test]
fn a_gone_canvas_reads_zero() {
    let mut m = Model {
        cx: 640,
        cy: 360,
        ..Model::default()
    };
    assert_eq!(canvas_width(&mut m, ()), 0);
    assert_eq!(canvas_height(&mut m, ()), 0);
    assert_eq!(m.calls(), [Enter, Look, Leave, Enter, Look, Leave]);
}

#[test]
fn repeated_reads_leave_the_gate_each_time() {
    let mut m = Model::alive(320, 240);
    for _ in 0..16 {
        assert_eq!(canvas_width(&mut m, ()), 320);
        assert_eq!(canvas_height(&mut m, ()), 240);
    }
    assert_eq!(m.calls().len(), 16 * 8);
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
            vec![Enter, Look, Width, Leave, Enter, Look, Height, Leave]
        } else {
            vec![Enter, Look, Leave, Enter, Look, Leave]
        };
        prop_assert_eq!(m.calls(), expected);
    }
}
