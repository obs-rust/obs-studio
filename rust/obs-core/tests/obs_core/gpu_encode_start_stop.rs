//! Tier 1 for `start_gpu_encode()` / `stop_gpu_encode()` (#6432): every
//! path of both functions over a recording host, checking each step in the
//! original's order, the result, the encoder count and the teardown flag.
use obs_core::gpu_encode_start_stop::{GpuEncode, start, stop};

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

#[test]
fn a_non_last_stop_unpins_before_the_inactive_wait() {
    let mut host = Host::new();
    host.held = true;
    host.others = 1;
    host.active = 2;
    stop(&mut host);
    assert_eq!(
        host.steps,
        [
            Mix,
            LockLifecycle,
            TearingDown,
            LockEncoders,
            Erase,
            Count,
            Unpin,
            LowerTextures,
            UnlockEncoders,
            UnlockLifecycle,
            WaitInactive,
        ]
    );
    assert_eq!((host.count(), host.active), (1, 1));
    assert!(!host.tearing_down);
}

fn last_stop_steps(wake: bool) -> Vec<Step> {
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
        StopPoolThread,
        EnterGraphics,
        LockEncoders,
        FreePool,
        UnlockEncoders,
        LeaveGraphics,
        LockLifecycle,
        SetTearingDown(false),
        WakeStarts,
    ];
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
    assert_eq!(host.steps[4..8], [Erase, Count, Unpin, LowerTextures]);
    assert_eq!((host.count(), host.active), (1, 0));
}
