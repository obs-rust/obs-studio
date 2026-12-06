//! Tier 1: `obs_output_release()` and `obs_output_get_ref()` on a recording
//! model of the output's weak control.
//!
//! The `characterization_*` cases port the unchanged
//! `test/cmocka/test_output_strong_ref.c`: NULL handles are silent, promotion
//! raises only the strong count and keeps identity, a negative strong count
//! refuses promotion, and the final release destroys the output (during which
//! the output can no longer be promoted) and then drops the control's weak
//! reference. The `edge_*` cases are new: every release above the last owner
//! keeps the output, and the call order is asserted exactly.

use obs_output::output_strong_ref::{self, Host};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Op {
    Control,
    ReleaseStrong,
    Destroy,
    ReleaseWeak,
    GetOutput,
}

const OUTPUT: u32 = 7;
const CONTROL: u8 = 3;

/// The C fixture's output and its weak control: both counts (owners minus
/// one), whether destroy ran, and the call order.
struct Model {
    refs: i64,
    weak_refs: i64,
    destroyed: bool,
    promoted_during_destroy: Option<Option<u32>>,
    trace: Vec<Op>,
}

impl Model {
    fn new(refs: i64, weak_refs: i64) -> Self {
        Self {
            refs,
            weak_refs,
            destroyed: false,
            promoted_during_destroy: None,
            trace: Vec::new(),
        }
    }

    /// `obs_weak_ref_get_ref`: raise the strong count unless it is negative.
    fn promote(&mut self) -> Option<u32> {
        if self.refs >= 0 {
            self.refs += 1;
            Some(OUTPUT)
        } else {
            None
        }
    }
}

impl Host for Model {
    type Output = u32;
    type Control = u8;

    fn control(&mut self, output: Self::Output) -> Self::Control {
        assert_eq!(output, OUTPUT, "a live output is the fixture's");
        self.trace.push(Op::Control);
        CONTROL
    }

    fn release_strong(&mut self, control: Self::Control) -> bool {
        assert_eq!(control, CONTROL);
        self.trace.push(Op::ReleaseStrong);
        self.refs -= 1;
        self.refs == -1
    }

    fn destroy(&mut self, output: Self::Output) {
        assert_eq!(output, OUTPUT);
        assert_eq!(self.refs, -1, "destroy follows the final strong release");
        self.trace.push(Op::Destroy);
        self.destroyed = true;
        // test_output_strong_ref.c's destroy callback: the output being
        // destroyed can no longer be promoted, and the counts stay put.
        let promoted = self.promote();
        self.promoted_during_destroy = Some(promoted);
        assert_eq!(self.refs, -1);
    }

    fn release_weak(&mut self, control: Self::Control) {
        assert_eq!(control, CONTROL);
        assert!(self.destroyed, "the weak owner outlives destroy");
        self.trace.push(Op::ReleaseWeak);
        self.weak_refs -= 1;
    }

    fn get_output(&mut self, control: Self::Control) -> Option<Self::Output> {
        assert_eq!(control, CONTROL);
        self.trace.push(Op::GetOutput);
        self.promote()
    }
}

#[test]
fn characterization_null_handles_do_nothing() {
    let mut model = Model::new(3, 2);
    output_strong_ref::release(&mut model, None);
    assert_eq!(output_strong_ref::get_ref(&mut model, None), None);
    assert!(model.trace.is_empty());
    assert_eq!((model.refs, model.weak_refs), (3, 2));
    assert!(!model.destroyed);
}

#[test]
fn characterization_promotion_and_release_round_trip() {
    // promotion_and_release: get_ref raises only the strong count and keeps
    // identity; the matching release restores it without destroying.
    for refs in [0, 1, 7, 1023] {
        let mut model = Model::new(refs, 3);
        let retained = output_strong_ref::get_ref(&mut model, Some(OUTPUT));
        assert_eq!(retained, Some(OUTPUT));
        assert_eq!((model.refs, model.weak_refs), (refs + 1, 3));
        output_strong_ref::release(&mut model, retained);
        assert_eq!((model.refs, model.weak_refs), (refs, 3));
        assert!(!model.destroyed);
        assert_eq!(
            model.trace,
            [Op::Control, Op::GetOutput, Op::Control, Op::ReleaseStrong]
        );
    }
}

#[test]
fn characterization_negative_count_refuses_promotion() {
    for refs in [-1, -2, -3] {
        let mut model = Model::new(refs, 3);
        assert_eq!(output_strong_ref::get_ref(&mut model, Some(OUTPUT)), None);
        assert_eq!((model.refs, model.weak_refs), (refs, 3));
        assert_eq!(model.trace, [Op::Control, Op::GetOutput]);
    }
}

#[test]
fn characterization_final_release_destroys_then_drops_the_weak_owner() {
    // final_release_with_weak_owner: one extra strong owner, released twice.
    let mut model = Model::new(0, 1);
    assert_eq!(
        output_strong_ref::get_ref(&mut model, Some(OUTPUT)),
        Some(OUTPUT)
    );
    assert_eq!(model.refs, 1);
    output_strong_ref::release(&mut model, Some(OUTPUT));
    assert!(!model.destroyed);
    assert_eq!(model.refs, 0);
    model.trace.clear();
    output_strong_ref::release(&mut model, Some(OUTPUT));
    assert!(model.destroyed);
    assert_eq!(model.promoted_during_destroy, Some(None));
    assert_eq!((model.refs, model.weak_refs), (-1, 0));
    assert_eq!(
        model.trace,
        [Op::Control, Op::ReleaseStrong, Op::Destroy, Op::ReleaseWeak]
    );
    // The control has expired: a later promotion through it fails.
    assert_eq!(model.promote(), None);
}

#[test]
fn characterization_sole_owner_release_destroys() {
    // final_release_without_weak_owner.
    let mut model = Model::new(0, 0);
    output_strong_ref::release(&mut model, Some(OUTPUT));
    assert!(model.destroyed);
    assert_eq!((model.refs, model.weak_refs), (-1, -1));
    assert_eq!(
        model.trace,
        [Op::Control, Op::ReleaseStrong, Op::Destroy, Op::ReleaseWeak]
    );
}

#[test]
fn edge_nonfinal_releases_never_destroy() {
    for refs in [1, 2, 7, 1023] {
        let mut model = Model::new(refs, 4);
        output_strong_ref::release(&mut model, Some(OUTPUT));
        assert_eq!((model.refs, model.weak_refs), (refs - 1, 4));
        assert!(!model.destroyed);
        assert_eq!(model.trace, [Op::Control, Op::ReleaseStrong]);
    }
}
