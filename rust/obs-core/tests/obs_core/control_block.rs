//! Tier 1 (#7689): the one control block behind every libobs object. Carries
//! the count assertions of `test_canvas_ref.c`, `test_canvas_release.c`,
//! `test_object_ref.c`, `test_weak_object_{refs,expired,identity}.c`,
//! `test_source_{refs,weak_refs,get_weak,weak_predicates}.c`,
//! `test_output_{strong_ref,weak_lifetime}.c`, `test_encoder_weak_refs.c`,
//! `test_weak_encoder_identity.c` and `test_service_lifecycle.c`, which used
//! to be repeated against one Rust copy of the rule per object type.
use obs_core::control_block::{CoreCheck, Counts, Object, references, release};
use obs_util::platform::CLong;
use std::sync::Barrier;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    Alive,
    Warn,
    Control,
    /// The counts during the destroy, and whether it could upgrade.
    Destroy(CLong, CLong, bool),
    Free,
}

struct Fixture<'a> {
    null: bool,
    core: bool,
    control: bool,
    counts: &'a Counts,
    steps: Vec<Step>,
}

impl<'a> Fixture<'a> {
    fn new(counts: &'a Counts) -> Self {
        Self {
            null: false,
            core: true,
            control: true,
            counts,
            steps: Vec::new(),
        }
    }
    /// Release once and take the steps it made.
    fn release(&mut self, check: CoreCheck) -> Vec<Step> {
        release(self, check);
        std::mem::take(&mut self.steps)
    }
}

impl Object for Fixture<'_> {
    type Control = ();
    fn is_null(&self) -> bool {
        self.null
    }
    fn core_alive(&mut self) -> bool {
        self.steps.push(Step::Alive);
        self.core
    }
    fn warn_shutdown(&mut self) {
        self.steps.push(Step::Warn);
    }
    fn control(&mut self) -> Option<()> {
        assert!(!self.null, "the control of a NULL object");
        self.steps.push(Step::Control);
        self.control.then_some(())
    }
    fn counts(&self, (): ()) -> &Counts {
        self.counts
    }
    fn destroy(&mut self) {
        let (refs, weak_refs) = self.counts.load();
        let upgraded = self.counts.try_upgrade();
        self.steps.push(Step::Destroy(refs, weak_refs, upgraded));
    }
    fn free(&mut self, (): ()) {
        self.steps.push(Step::Free);
    }
}

const CHECKS: [CoreCheck; 3] = [CoreCheck::None, CoreCheck::AfterNull, CoreCheck::BeforeNull];

/// The steps before the counts are touched.
fn entry(check: CoreCheck) -> Vec<Step> {
    match check {
        CoreCheck::None => vec![Step::Control],
        CoreCheck::AfterNull | CoreCheck::BeforeNull => vec![Step::Alive, Step::Control],
    }
}

#[test]
fn a_live_object_is_upgraded_and_only_its_strong_count_moves() {
    for refs in [0, 1, 7, 1023] {
        let counts = Counts::new(refs, 3);
        assert!(!counts.expired());
        assert!(counts.try_upgrade());
        assert!(counts.try_upgrade());
        assert_eq!(counts.load(), (refs + 2, 3));
        counts.addref();
        assert_eq!(counts.load(), (refs + 3, 3));
        for left in (refs..refs + 3).rev() {
            assert!(!counts.release());
            assert_eq!(counts.load(), (left, 3));
        }
    }
}

#[test]
fn an_expired_object_is_never_upgraded() {
    for refs in [-1, -2, -3, CLong::MIN] {
        let counts = Counts::new(refs, 3);
        assert!(counts.expired());
        assert!(!counts.try_upgrade());
        assert_eq!(counts.load(), (refs, 3));
    }
}

#[test]
fn only_the_step_from_zero_is_the_last_release() {
    let counts = Counts::new(1, 5);
    assert!(!counts.release());
    assert!(!counts.expired());
    assert!(counts.release());
    assert!(counts.expired());
    assert_eq!(counts.load(), (-1, 5));
    // Outside the contract, and as the C: below zero nothing happens again.
    assert!(!counts.release());
    assert_eq!(counts.load(), (-2, 5));
}

#[test]
fn weak_references_move_only_the_weak_count() {
    for refs in [-1, 0, 7] {
        let counts = Counts::new(refs, 0);
        for held in 1..=3 {
            counts.weak_addref();
            assert_eq!(counts.load(), (refs, held));
        }
        for left in (0..3).rev() {
            assert!(!counts.weak_release());
            assert_eq!(counts.load(), (refs, left));
        }
        assert!(counts.weak_release());
        assert_eq!(counts.load(), (refs, -1));
        assert!(!counts.weak_release());
        assert_eq!(counts.load(), (refs, -2));
        counts.weak_addref();
        counts.weak_addref();
        assert_eq!(counts.load(), (refs, 0));
        assert!(counts.weak_release());
    }
}

#[test]
fn identity_compares_the_named_object_and_rejects_null() {
    assert!(references(Some(7), 7));
    assert!(!references(Some(7), 8));
    assert!(!references(Some(7), 0));
    assert!(!references(None, 7));
    assert!(!references(None, 0));
    assert!(!references(Some(0), 7));
    assert!(!references(Some(0), 0));
}

#[test]
fn a_null_object_is_silent_except_for_obs_object_release_after_shutdown() {
    let counts = Counts::new(0, 0);
    let mut object = Fixture::new(&counts);
    object.null = true;
    for core in [true, false] {
        object.core = core;
        assert_eq!(object.release(CoreCheck::None), []);
        assert_eq!(object.release(CoreCheck::AfterNull), []);
        let steps: &[Step] = if core {
            &[Step::Alive]
        } else {
            &[Step::Alive, Step::Warn]
        };
        assert_eq!(object.release(CoreCheck::BeforeNull), steps);
    }
    assert_eq!(counts.load(), (0, 0));
}

#[test]
fn a_release_after_shutdown_warns_and_touches_nothing() {
    for check in [CoreCheck::AfterNull, CoreCheck::BeforeNull] {
        let counts = Counts::new(0, 0);
        let mut object = Fixture::new(&counts);
        object.core = false;
        assert_eq!(object.release(check), [Step::Alive, Step::Warn]);
        assert_eq!(counts.load(), (0, 0));
    }
    // Outputs and encoders do not look at the core.
    let counts = Counts::new(1, 0);
    let mut object = Fixture::new(&counts);
    object.core = false;
    assert_eq!(object.release(CoreCheck::None), [Step::Control]);
    assert_eq!(counts.load(), (0, 0));
}

#[test]
fn the_last_release_destroys_then_gives_back_the_objects_weak_reference() {
    for check in CHECKS {
        // One external weak owner keeps the block.
        let counts = Counts::new(2, 1);
        let mut object = Fixture::new(&counts);
        for left in [1, 0] {
            assert_eq!(object.release(check), entry(check));
            assert_eq!(counts.load(), (left, 1));
        }
        let mut last = entry(check);
        last.push(Step::Destroy(-1, 1, false));
        assert_eq!(object.release(check), last);
        assert_eq!(counts.load(), (-1, 0));
        assert!(!counts.try_upgrade());
        assert!(counts.weak_release());

        // Without one, the release frees it, after the destroy.
        let counts = Counts::new(0, 0);
        let mut object = Fixture::new(&counts);
        let mut last = entry(check);
        last.extend([Step::Destroy(-1, 0, false), Step::Free]);
        assert_eq!(object.release(check), last);
        assert_eq!(counts.load(), (-1, -1));
    }
}

#[test]
fn an_object_without_a_control_block_is_left_alone() {
    for check in CHECKS {
        let counts = Counts::new(0, 0);
        let mut object = Fixture::new(&counts);
        object.control = false;
        assert_eq!(object.release(check), entry(check));
        assert_eq!(counts.load(), (0, 0));
    }
}

/// An object that several threads hold.
struct Shared {
    counts: Counts,
    destroyed: AtomicBool,
    destroys: AtomicUsize,
    frees: AtomicUsize,
}

struct Handle<'a>(&'a Shared);

impl Object for Handle<'_> {
    type Control = ();
    fn is_null(&self) -> bool {
        false
    }
    fn core_alive(&mut self) -> bool {
        true
    }
    fn warn_shutdown(&mut self) {}
    fn control(&mut self) -> Option<()> {
        Some(())
    }
    fn counts(&self, (): ()) -> &Counts {
        &self.0.counts
    }
    fn destroy(&mut self) {
        self.0.destroyed.store(true, SeqCst);
        self.0.destroys.fetch_add(1, SeqCst);
    }
    fn free(&mut self, (): ()) {
        self.0.frees.fetch_add(1, SeqCst);
    }
}

/// Upgrades race the last release. An upgrade that succeeds holds an object
/// that nobody destroys until it is given back; exactly one release destroys,
/// and exactly one frees.
#[test]
fn an_upgrade_never_wins_against_the_last_release() {
    const UPGRADERS: usize = 3;
    const ROUNDS: usize = 4000;
    // A lost update leaves a count that never ends: without a bound the test
    // would hang instead of failing.
    const ATTEMPTS: usize = 10_000;
    // Each upgrader holds a weak reference, besides the object's own.
    let rounds: Vec<Shared> = (0..ROUNDS)
        .map(|_| Shared {
            counts: Counts::new(0, 3),
            destroyed: AtomicBool::new(false),
            destroys: AtomicUsize::new(0),
            frees: AtomicUsize::new(0),
        })
        .collect();
    let used_after_destroy = AtomicUsize::new(0);
    let start = Barrier::new(UPGRADERS + 1);
    std::thread::scope(|scope| {
        for _ in 0..UPGRADERS {
            scope.spawn(|| {
                for shared in &rounds {
                    start.wait();
                    for _ in 0..ATTEMPTS {
                        if !shared.counts.try_upgrade() {
                            break;
                        }
                        // Counted, not asserted: a panic here would leave the
                        // other threads waiting at the barrier.
                        if shared.destroyed.load(SeqCst) {
                            used_after_destroy.fetch_add(1, SeqCst);
                        }
                        release(&mut Handle(shared), CoreCheck::None);
                    }
                    if shared.counts.weak_release() {
                        Handle(shared).free(());
                    }
                }
            });
        }
        scope.spawn(|| {
            for shared in &rounds {
                start.wait();
                release(&mut Handle(shared), CoreCheck::None);
            }
        });
    });
    assert_eq!(used_after_destroy.load(SeqCst), 0);
    for shared in &rounds {
        assert_eq!(shared.destroys.load(SeqCst), 1);
        assert_eq!(shared.frees.load(SeqCst), 1);
        assert_eq!(shared.counts.load(), (-1, -1));
    }
}
