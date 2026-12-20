//! Tier 1 for `start_gpu_encode()` / `stop_gpu_encode()` (#6432): every
//! path of both functions over a recording host, checking each step in the
//! original's order, the result, the encoder count and the teardown flag.
//!
//! #7093: a stop that is not the last counts itself as a waiter while it
//! waits for the pool to go inactive, and unpins after; the last stop frees
//! the pool only once no stop waits. The upstream C freed it while such a
//! stop could still be about to wait on the pool's event; the C reference
//! has the same fix since #7191.
use obs_core::gpu_encode_start_stop::{GpuEncode, start, stop};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Step {
    Mix,
    Pin,
    Unpin,
    LockLifecycle,
    UnlockLifecycle,
    TearingDown,
    SetTearingDown(bool),
    WaitTeardown,
    WakeStarts,
    LogWaitFailed,
    LogWakeFailed,
    EnterGraphics,
    LeaveGraphics,
    LockEncoders,
    UnlockEncoders,
    Count,
    Push,
    Erase,
    InitPool,
    FreePool,
    StopPoolThread,
    RaiseTextures,
    LowerTextures,
    WaitInactive,
    AddWaiter,
    RemoveWaiter,
    HasWaiters,
}

use Step::*;

/// A recording host: whether the lookup finds the mix, the encoders in the
/// mix (this call's encoder is `held`), the teardown flag and pin count, the
/// wait that fails and the wait that ends the teardown, and the pool and
/// broadcast answers.
struct Host {
    found: bool,
    others: usize,
    held: bool,
    tearing_down: bool,
    active: i64,
    waits: u32,
    fail_at: u32,
    clear_at: u32,
    init: bool,
    wake: bool,
    /// Stops that are not the last and still wait on the pool; a teardown
    /// wait lets one of them finish.
    waiters: i64,
    steps: Vec<Step>,
}

impl Host {
    fn new() -> Self {
        Self {
            found: true,
            others: 0,
            held: false,
            tearing_down: false,
            active: 0,
            waits: 0,
            fail_at: 0,
            clear_at: 1,
            init: true,
            wake: true,
            waiters: 0,
            steps: Vec::new(),
        }
    }
    fn count(&self) -> usize {
        self.others + usize::from(self.held)
    }
}

impl GpuEncode for Host {
    type Mix = bool;
    fn mix(&mut self) -> bool {
        self.steps.push(Mix);
        self.found
    }
    fn found(&self, mix: bool) -> bool {
        mix
    }
    fn pin(&mut self, mix: bool) {
        assert!(mix);
        self.steps.push(Pin);
        self.active += 1;
    }
    fn unpin(&mut self, mix: bool) {
        assert!(mix);
        self.steps.push(Unpin);
        self.active -= 1;
    }
    fn lock_lifecycle(&mut self, _: bool) {
        self.steps.push(LockLifecycle);
    }
    fn unlock_lifecycle(&mut self, _: bool) {
        self.steps.push(UnlockLifecycle);
    }
    fn tearing_down(&mut self, _: bool) -> bool {
        self.steps.push(TearingDown);
        self.tearing_down
    }
    fn set_tearing_down(&mut self, _: bool, tearing_down: bool) {
        self.steps.push(SetTearingDown(tearing_down));
        self.tearing_down = tearing_down;
    }
    fn wait_teardown(&mut self, _: bool) -> bool {
        self.steps.push(WaitTeardown);
        self.waits += 1;
        if self.waits == self.fail_at {
            return false;
        }
        if self.waits >= self.clear_at {
            self.tearing_down = false;
        }
        if self.waiters > 0 {
            self.waiters -= 1;
        }
        true
    }
    fn wake_starts(&mut self, _: bool) -> bool {
        self.steps.push(WakeStarts);
        self.wake
    }
    fn log_wait_failed(&mut self) {
        self.steps.push(LogWaitFailed);
    }
    fn log_wake_failed(&mut self) {
        self.steps.push(LogWakeFailed);
    }
    fn enter_graphics(&mut self) {
        self.steps.push(EnterGraphics);
    }
    fn leave_graphics(&mut self) {
        self.steps.push(LeaveGraphics);
    }
    fn lock_encoders(&mut self, _: bool) {
        self.steps.push(LockEncoders);
    }
    fn unlock_encoders(&mut self, _: bool) {
        self.steps.push(UnlockEncoders);
    }
    fn encoder_count(&mut self, _: bool) -> usize {
        self.steps.push(Count);
        self.count()
    }
    fn push_encoder(&mut self, _: bool) {
        self.steps.push(Push);
        self.held = true;
    }
    fn erase_encoder(&mut self, _: bool) {
        self.steps.push(Erase);
        self.held = false;
    }
    fn init_pool(&mut self, _: bool) -> bool {
        self.steps.push(InitPool);
        self.init
    }
    fn free_pool(&mut self, _: bool) {
        self.steps.push(FreePool);
    }
    fn stop_pool_thread(&mut self, _: bool) {
        self.steps.push(StopPoolThread);
    }
    fn raise_textures(&mut self, _: bool) {
        self.steps.push(RaiseTextures);
    }
    fn lower_textures(&mut self, _: bool) {
        self.steps.push(LowerTextures);
    }
    fn wait_inactive(&mut self, _: bool) {
        self.steps.push(WaitInactive);
    }
    fn add_waiter(&mut self, _: bool) {
        self.steps.push(AddWaiter);
        self.waiters += 1;
    }
    fn remove_waiter(&mut self, _: bool) -> bool {
        self.steps.push(RemoveWaiter);
        self.waiters -= 1;
        self.waiters == 0
    }
    fn has_waiters(&mut self, _: bool) -> bool {
        self.steps.push(HasWaiters);
        self.waiters != 0
    }
}

/// The steps after a successful add: both inner unlocks, the texture
/// encoder count, then the lifecycle mutex.
fn add_tail() -> [Step; 4] {
    [
        UnlockEncoders,
        LeaveGraphics,
        RaiseTextures,
        UnlockLifecycle,
    ]
}

#[test]
fn a_start_without_a_mix_fails_and_does_nothing_else() {
    let mut host = Host::new();
    host.found = false;
    assert!(!start(&mut host));
    assert_eq!(host.steps, [Mix]);
    assert_eq!(host.active, 0);
}

#[test]
fn the_first_start_creates_the_pool_and_adds_the_encoder() {
    let mut host = Host::new();
    assert!(start(&mut host));
    let mut want = vec![
        Mix,
        Pin,
        LockLifecycle,
        TearingDown,
        EnterGraphics,
        LockEncoders,
        Count,
        InitPool,
        Push,
    ];
    want.extend(add_tail());
    assert_eq!(host.steps, want);
    assert_eq!((host.count(), host.active), (1, 1));
}

#[test]
fn a_later_start_reuses_the_pool() {
    let mut host = Host::new();
    host.others = 2;
    host.active = 2;
    assert!(start(&mut host));
    let mut want = vec![
        Mix,
        Pin,
        LockLifecycle,
        TearingDown,
        EnterGraphics,
        LockEncoders,
        Count,
        Push,
    ];
    want.extend(add_tail());
    assert_eq!(host.steps, want);
    assert_eq!((host.count(), host.active), (3, 3));
}

#[test]
fn a_failed_pool_creation_frees_it_and_unpins() {
    let mut host = Host::new();
    host.init = false;
    assert!(!start(&mut host));
    assert_eq!(
        host.steps,
        [
            Mix,
            Pin,
            LockLifecycle,
            TearingDown,
            EnterGraphics,
            LockEncoders,
            Count,
            InitPool,
            FreePool,
            UnlockEncoders,
            LeaveGraphics,
            UnlockLifecycle,
            Unpin,
        ]
    );
    assert_eq!((host.count(), host.active), (0, 0));
}

#[test]
fn a_start_waits_out_a_running_teardown_rechecking_after_each_wait() {
    let mut host = Host::new();
    host.tearing_down = true;
    host.clear_at = 3;
    assert!(start(&mut host));
    let mut want = vec![Mix, Pin, LockLifecycle, TearingDown];
    for _ in 0..3 {
        want.extend([WaitTeardown, TearingDown]);
    }
    want.extend([EnterGraphics, LockEncoders, Count, InitPool, Push]);
    want.extend(add_tail());
    assert_eq!(host.steps, want);
}

#[test]
fn a_failed_teardown_wait_logs_unlocks_unpins_and_fails() {
    let mut host = Host::new();
    host.tearing_down = true;
    host.clear_at = 9;
    host.fail_at = 2;
    host.active = 1;
    assert!(!start(&mut host));
    assert_eq!(
        host.steps,
        [
            Mix,
            Pin,
            LockLifecycle,
            TearingDown,
            WaitTeardown,
            TearingDown,
            WaitTeardown,
            LogWaitFailed,
            UnlockLifecycle,
            Unpin,
        ]
    );
    assert_eq!((host.count(), host.active), (0, 1));
    assert!(host.tearing_down);
}

fn non_last_stop_steps(none_left: bool, wake: bool) -> Vec<Step> {
    let mut want = vec![
        Mix,
        LockLifecycle,
        TearingDown,
        LockEncoders,
        Erase,
        Count,
        AddWaiter,
        LowerTextures,
        UnlockEncoders,
        UnlockLifecycle,
        WaitInactive,
        LockLifecycle,
        RemoveWaiter,
    ];
    if none_left {
        want.push(WakeStarts);
        if !wake {
            want.push(LogWakeFailed);
        }
    }
    want.extend([UnlockLifecycle, Unpin]);
    want
}

/// #7093: a stop that is not the last waits as a counted waiter, with no
/// lock held, then wakes a last stop that waits for it, and unpins last.
#[test]
fn a_non_last_stop_waits_as_a_waiter_and_unpins_after() {
    let mut host = Host::new();
    host.held = true;
    host.others = 1;
    host.active = 2;
    stop(&mut host);
    assert_eq!(host.steps, non_last_stop_steps(true, true));
    assert_eq!((host.count(), host.active, host.waiters), (1, 1, 0));
    assert!(!host.tearing_down);
}

/// Another stop still waits: no wake; a failed wake is logged.
#[test]
fn a_non_last_stop_wakes_only_when_no_waiter_is_left() {
    let mut host = Host::new();
    host.held = true;
    host.others = 2;
    host.active = 3;
    host.waiters = 1;
    stop(&mut host);
    assert_eq!(host.steps, non_last_stop_steps(false, true));
    assert_eq!(host.waiters, 1);

    let mut host = Host::new();
    host.held = true;
    host.others = 1;
    host.active = 2;
    host.wake = false;
    stop(&mut host);
    assert_eq!(host.steps, non_last_stop_steps(true, false));
}

fn last_stop_steps(wake: bool) -> Vec<Step> {
    last_stop_steps_waiting(0, None, wake)
}

/// The last stop: `waits` teardown waits for other stops' waits (the
/// `fail` one, 1-based, failing), then the teardown.
fn last_stop_steps_waiting(waits: usize, fail: Option<usize>, wake: bool) -> Vec<Step> {
    let mut want = vec![
        Mix,
        LockLifecycle,
        TearingDown,
        LockEncoders,
        Erase,
        Count,
        SetTearingDown(true),
        LowerTextures,
        UnlockEncoders,
        UnlockLifecycle,
        WaitInactive,
        LockLifecycle,
        HasWaiters,
    ];
    for i in 1..=waits {
        want.push(WaitTeardown);
        if fail == Some(i) {
            want.push(LogWaitFailed);
            break;
        }
        want.push(HasWaiters);
    }
    want.extend([
        UnlockLifecycle,
        StopPoolThread,
        EnterGraphics,
        LockEncoders,
        FreePool,
        UnlockEncoders,
        LeaveGraphics,
        LockLifecycle,
        SetTearingDown(false),
        WakeStarts,
    ]);
    if !wake {
        want.push(LogWakeFailed);
    }
    want.extend([UnlockLifecycle, Unpin]);
    want
}

#[test]
fn the_last_stop_tears_the_pool_down_and_unpins_last() {
    let mut host = Host::new();
    host.held = true;
    host.active = 1;
    stop(&mut host);
    assert_eq!(host.steps, last_stop_steps(true));
    assert_eq!((host.count(), host.active), (0, 0));
    assert!(!host.tearing_down);
}

#[test]
fn a_failed_wake_is_logged_and_the_teardown_still_ends() {
    let mut host = Host::new();
    host.held = true;
    host.active = 1;
    host.wake = false;
    stop(&mut host);
    assert_eq!(host.steps, last_stop_steps(false));
    assert_eq!(host.active, 0);
    assert!(!host.tearing_down);
}

/// #7093: the last stop frees the pool only after every stop that still
/// waits on it is done.
#[test]
fn the_last_stop_waits_for_the_other_stops_before_the_teardown() {
    let mut host = Host::new();
    host.held = true;
    host.active = 3;
    host.waiters = 2;
    stop(&mut host);
    assert_eq!(host.steps, last_stop_steps_waiting(2, None, true));
    assert_eq!((host.active, host.waiters), (2, 0));
}

/// A failed wait for the other stops is logged; the teardown goes on.
#[test]
fn a_failed_wait_for_the_other_stops_is_logged() {
    let mut host = Host::new();
    host.held = true;
    host.active = 3;
    host.waiters = 3;
    host.fail_at = 2;
    stop(&mut host);
    assert_eq!(host.steps, last_stop_steps_waiting(3, Some(2), true));
    assert!(!host.tearing_down);
}

#[test]
fn a_stop_during_a_teardown_returns_at_once() {
    let mut host = Host::new();
    host.held = true;
    host.tearing_down = true;
    host.active = 2;
    stop(&mut host);
    assert_eq!(
        host.steps,
        [Mix, LockLifecycle, TearingDown, UnlockLifecycle]
    );
    assert_eq!((host.count(), host.active), (1, 2));
}

#[test]
fn a_stop_of_an_encoder_not_held_still_counts_down() {
    let mut host = Host::new();
    host.others = 1;
    host.active = 1;
    stop(&mut host);
    assert_eq!(host.steps[4..8], [Erase, Count, AddWaiter, LowerTextures]);
    assert_eq!(host.steps.last(), Some(&Unpin));
    assert_eq!((host.count(), host.active), (1, 0));
}

/// Two stops of one mix on real threads, over one shared mix: the
/// lifecycle mutex, the teardown condition and the pool as a flag.
#[derive(Default)]
struct World {
    lifecycle: bool,
    encoders: usize,
    tearing_down: bool,
    waiters: i64,
    active: i64,
    pool: bool,
    broadcasts: u64,
    /// The non-last stop reached its inactive wait.
    paused: bool,
    /// The last stop waits for the other stops.
    last_waiting: bool,
    last_done: bool,
    /// The non-last stop's wait found the pool already freed.
    waited_on_freed_pool: bool,
}

struct Shared {
    world: Mutex<World>,
    cv: Condvar,
}

/// Long enough for a stop to reach its next step on a loaded runner; the
/// test never waits it out when the code is right.
const STEP: Duration = Duration::from_secs(10);

struct Stopper {
    shared: Arc<Shared>,
    /// Hold the inactive wait until the other stop finished or waits.
    pause: bool,
}

impl Stopper {
    fn world(&self) -> std::sync::MutexGuard<'_, World> {
        self.shared.world.lock().unwrap()
    }
}

impl GpuEncode for Stopper {
    type Mix = bool;
    fn mix(&mut self) -> bool {
        true
    }
    fn found(&self, mix: bool) -> bool {
        mix
    }
    fn pin(&mut self, _: bool) {
        self.world().active += 1;
    }
    fn unpin(&mut self, _: bool) {
        self.world().active -= 1;
    }
    fn lock_lifecycle(&mut self, _: bool) {
        let w = self.world();
        let mut w = self.shared.cv.wait_while(w, |w| w.lifecycle).unwrap();
        w.lifecycle = true;
    }
    fn unlock_lifecycle(&mut self, _: bool) {
        self.world().lifecycle = false;
        self.shared.cv.notify_all();
    }
    fn tearing_down(&mut self, _: bool) -> bool {
        self.world().tearing_down
    }
    fn set_tearing_down(&mut self, _: bool, tearing_down: bool) {
        self.world().tearing_down = tearing_down;
    }
    fn wait_teardown(&mut self, _: bool) -> bool {
        let mut w = self.world();
        let seen = w.broadcasts;
        w.lifecycle = false;
        w.last_waiting = true;
        self.shared.cv.notify_all();
        let (w, timeout) = self
            .shared
            .cv
            .wait_timeout_while(w, STEP, |w| w.broadcasts == seen)
            .unwrap();
        let mut w = self.shared.cv.wait_while(w, |w| w.lifecycle).unwrap();
        w.lifecycle = true;
        w.last_waiting = false;
        !timeout.timed_out()
    }
    fn wake_starts(&mut self, _: bool) -> bool {
        self.world().broadcasts += 1;
        self.shared.cv.notify_all();
        true
    }
    fn log_wait_failed(&mut self) {}
    fn log_wake_failed(&mut self) {}
    fn enter_graphics(&mut self) {}
    fn leave_graphics(&mut self) {}
    fn lock_encoders(&mut self, _: bool) {}
    fn unlock_encoders(&mut self, _: bool) {}
    fn encoder_count(&mut self, _: bool) -> usize {
        self.world().encoders
    }
    fn push_encoder(&mut self, _: bool) {
        self.world().encoders += 1;
    }
    fn erase_encoder(&mut self, _: bool) {
        self.world().encoders -= 1;
    }
    fn init_pool(&mut self, _: bool) -> bool {
        self.world().pool = true;
        true
    }
    fn free_pool(&mut self, _: bool) {
        self.world().pool = false;
    }
    fn stop_pool_thread(&mut self, _: bool) {}
    fn raise_textures(&mut self, _: bool) {}
    fn lower_textures(&mut self, _: bool) {}
    fn wait_inactive(&mut self, _: bool) {
        let mut w = self.world();
        if self.pause {
            w.paused = true;
            self.shared.cv.notify_all();
            w = self
                .shared
                .cv
                .wait_timeout_while(w, STEP, |w| !w.last_done && !w.last_waiting)
                .unwrap()
                .0;
        }
        if !w.pool {
            w.waited_on_freed_pool = true;
        }
    }
    fn add_waiter(&mut self, _: bool) {
        self.world().waiters += 1;
    }
    fn remove_waiter(&mut self, _: bool) -> bool {
        let mut w = self.world();
        w.waiters -= 1;
        w.waiters == 0
    }
    fn has_waiters(&mut self, _: bool) -> bool {
        self.world().waiters != 0
    }
}

/// #7093: stop B (not the last) is held between its unlock and its
/// inactive wait while stop A (the last) runs. A must not free the pool
/// before B's wait is over: B never waits on a freed pool, and the pool is
/// gone after both. Two threads of its own, at most 2 × `STEP` long.
#[test]
fn the_last_stop_never_frees_the_pool_under_a_waiting_stop() {
    let shared = Arc::new(Shared {
        world: Mutex::new(World {
            encoders: 2,
            active: 2,
            pool: true,
            ..World::default()
        }),
        cv: Condvar::new(),
    });
    let b = {
        let shared = Arc::clone(&shared);
        std::thread::spawn(move || {
            stop(&mut Stopper {
                shared,
                pause: true,
            })
        })
    };
    {
        let w = shared.world.lock().unwrap();
        let (w, timeout) = shared
            .cv
            .wait_timeout_while(w, STEP, |w| !w.paused)
            .unwrap();
        assert!(
            !timeout.timed_out() && w.paused,
            "stop B never reached its wait"
        );
    }
    let a = {
        let shared = Arc::clone(&shared);
        std::thread::spawn(move || {
            stop(&mut Stopper {
                shared: Arc::clone(&shared),
                pause: false,
            });
            shared.world.lock().unwrap().last_done = true;
            shared.cv.notify_all();
        })
    };
    a.join().unwrap();
    b.join().unwrap();
    let w = shared.world.lock().unwrap();
    assert!(!w.waited_on_freed_pool, "stop B waited on a freed pool");
    assert!(!w.pool);
    assert_eq!((w.encoders, w.active, w.waiters), (0, 0, 0));
    assert!(!w.tearing_down && !w.lifecycle);
}
