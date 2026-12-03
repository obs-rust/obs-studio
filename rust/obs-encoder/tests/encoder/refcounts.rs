//! Tier 1: encoder strong release and weak-control promotion on a recording
//! model.
//!
//! The `characterization_*` cases port the encoder weak-reference and identity
//! assertions of the unchanged `test/cmocka/test_encoder_weak_refs.c` and
//! `test_weak_encoder_identity.c` that reach these three functions: NULL
//! handles are silent, promotion raises only the strong count and preserves
//! identity, an expired control is not promoted, and the final release
//! destroys the encoder and then drops the control's weak reference. The
//! `edge_*` cases are new: every release below the last owner keeps the
//! encoder, and the destroy-before-weak-release order is asserted exactly.

use obs_encoder::refcounts::{self, Host};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Op {
    Control,
    ReleaseStrong,
    Destroy,
    ReleaseWeak,
    Promote,
    Encoder,
}

const ENCODER: u32 = 7;
const CONTROL: u8 = 3;

/// The C fixture's encoder and its weak control: both counts, the stored
/// encoder pointer, whether destroy ran, and the call order.
struct Model {
    refs: i64,
    weak_refs: i64,
    stored: Option<u32>,
    destroyed: bool,
    trace: Vec<Op>,
}

impl Model {
    fn new(refs: i64, weak_refs: i64, stored: Option<u32>) -> Self {
        Self {
            refs,
            weak_refs,
            stored,
            destroyed: false,
            trace: Vec::new(),
        }
    }
}

impl Host for Model {
    type Encoder = u32;
    type Control = u8;

    fn control(&mut self, encoder: Self::Encoder) -> Self::Control {
        assert_eq!(encoder, ENCODER, "a live encoder is the fixture's");
        self.trace.push(Op::Control);
        CONTROL
    }

    fn release_strong(&mut self, control: Self::Control) -> bool {
        assert_eq!(control, CONTROL);
        self.trace.push(Op::ReleaseStrong);
        self.refs -= 1;
        self.refs == -1
    }

    fn destroy(&mut self, encoder: Self::Encoder) {
        assert_eq!(encoder, ENCODER);
        assert_eq!(self.refs, -1, "destroy follows the final strong release");
        self.trace.push(Op::Destroy);
        self.destroyed = true;
    }

    fn release_weak(&mut self, control: Self::Control) {
        assert_eq!(control, CONTROL);
        assert!(self.destroyed, "the weak owner outlives destroy");
        self.trace.push(Op::ReleaseWeak);
        self.weak_refs -= 1;
    }

    fn promote(&mut self, control: Self::Control) -> bool {
        assert_eq!(control, CONTROL);
        self.trace.push(Op::Promote);
        if self.refs >= 0 {
            self.refs += 1;
            true
        } else {
            false
        }
    }

    fn encoder(&mut self, control: Self::Control) -> Option<Self::Encoder> {
        assert_eq!(control, CONTROL);
        self.trace.push(Op::Encoder);
        self.stored
    }
}

#[test]
fn characterization_null_handles_do_nothing() {
    let mut model = Model::new(3, 2, Some(ENCODER));
    refcounts::release(&mut model, None);
    assert_eq!(refcounts::get_ref(&mut model, None), None);
    assert_eq!(refcounts::get_encoder(&mut model, None), None);
    assert!(model.trace.is_empty());
    assert_eq!(model.refs, 3);
    assert_eq!(model.weak_refs, 2);
    assert!(!model.destroyed);
}

#[test]
fn characterization_promotion_raises_only_the_strong_count() {
    // test_encoder_weak_refs.c: exact_counts_and_identity keeps the weak
    // count and the stored encoder while acquisition raises the strong one.
    let mut model = Model::new(7, 3, Some(ENCODER));
    for expected in 8..=10 {
        assert_eq!(
            refcounts::get_encoder(&mut model, Some(CONTROL)),
            Some(ENCODER)
        );
        assert_eq!(model.refs, expected);
        assert_eq!(model.weak_refs, 3);
        assert_eq!(model.stored, Some(ENCODER));
    }
    assert_eq!(
        model.trace,
        [
            Op::Promote,
            Op::Encoder,
            Op::Promote,
            Op::Encoder,
            Op::Promote,
            Op::Encoder
        ]
    );
}

#[test]
fn characterization_get_ref_reads_the_encoder_control() {
    let mut model = Model::new(4, 2, Some(ENCODER));
    assert_eq!(refcounts::get_ref(&mut model, Some(ENCODER)), Some(ENCODER));
    assert_eq!(model.refs, 5);
    assert_eq!(model.weak_refs, 2);
    assert_eq!(model.stored, Some(ENCODER));
    assert_eq!(model.trace, [Op::Control, Op::Promote, Op::Encoder]);
}

#[test]
fn characterization_expired_control_is_not_promoted() {
    // test_encoder_weak_refs.c: handles_survive_encoder_destruction leaves
    // refs at -1 and the weak acquisition can no longer return the encoder.
    for refs in [-1, -2, -7] {
        let mut model = Model::new(refs, 1, Some(ENCODER));
        assert_eq!(refcounts::get_encoder(&mut model, Some(CONTROL)), None);
        assert_eq!(model.refs, refs);
        assert_eq!(model.weak_refs, 1);
        assert_eq!(model.trace, [Op::Promote]);
    }
}

#[test]
fn characterization_null_stored_encoder_is_preserved() {
    // test_encoder_weak_identity.c: promotion never inspects or replaces the
    // stored pointer; a NULL target answers NULL after the count rises.
    let mut model = Model::new(0, 1, None);
    assert_eq!(refcounts::get_encoder(&mut model, Some(CONTROL)), None);
    assert_eq!(model.refs, 1);
    assert_eq!(model.trace, [Op::Promote, Op::Encoder]);
}

#[test]
fn characterization_final_release_destroys_then_releases_weak() {
    // test_encoder_weak_refs.c: final_release_frees_control and
    // handles_survive_encoder_destruction.
    let mut model = Model::new(0, 2, Some(ENCODER));
    refcounts::release(&mut model, Some(ENCODER));
    assert_eq!(model.refs, -1);
    assert_eq!(model.weak_refs, 1);
    assert!(model.destroyed);
    assert_eq!(
        model.trace,
        [Op::Control, Op::ReleaseStrong, Op::Destroy, Op::ReleaseWeak]
    );
}

#[test]
fn edge_release_below_the_last_owner_keeps_the_encoder() {
    for refs in [1, 2, 7] {
        let mut model = Model::new(refs, 3, Some(ENCODER));
        refcounts::release(&mut model, Some(ENCODER));
        assert_eq!(model.refs, refs - 1);
        assert_eq!(model.weak_refs, 3);
        assert!(!model.destroyed);
        assert_eq!(model.trace, [Op::Control, Op::ReleaseStrong]);
    }
}

#[test]
fn edge_destroy_strictly_precedes_the_weak_release() {
    // The order is the compatibility requirement: get_context_by_name in
    // obs.c reads the weak reference while the context is still listed.
    let mut model = Model::new(0, 1, Some(ENCODER));
    refcounts::release(&mut model, Some(ENCODER));
    let destroy = model.trace.iter().position(|op| *op == Op::Destroy);
    let weak = model.trace.iter().position(|op| *op == Op::ReleaseWeak);
    assert!(matches!((destroy, weak), (Some(d), Some(w)) if d < w));
}

#[test]
fn edge_the_calling_sequence_matches_the_c_counts() {
    // Counts are biased by one: 2 is three owners, so the first two releases
    // only decrement, 0 is the last owner, and the third reaches -1 and
    // destroys then releases the control's weak reference.
    let mut model = Model::new(2, 2, Some(ENCODER));
    refcounts::release(&mut model, Some(ENCODER));
    assert_eq!((model.refs, model.weak_refs), (1, 2));
    assert!(!model.destroyed);
    refcounts::release(&mut model, Some(ENCODER));
    assert_eq!((model.refs, model.weak_refs), (0, 2));
    assert!(!model.destroyed);
    refcounts::release(&mut model, Some(ENCODER));
    assert_eq!((model.refs, model.weak_refs), (-1, 1));
    assert!(model.destroyed);
    assert_eq!(
        model.trace,
        [
            Op::Control,
            Op::ReleaseStrong,
            Op::Control,
            Op::ReleaseStrong,
            Op::Control,
            Op::ReleaseStrong,
            Op::Destroy,
            Op::ReleaseWeak
        ]
    );
}
