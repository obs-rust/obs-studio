//! Tier 1 for `obs_core::gpu_encode_gate` and its `obs_gpu_encode_gate_*`
//! entries (#7707): the teardown gate of a mix's GPU encoders.
use std::ptr;
use std::sync::Arc;
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use obs_core::ffi::gpu_encode_gate::{
    obs_gpu_encode_gate_add_waiter, obs_gpu_encode_gate_create, obs_gpu_encode_gate_destroy,
    obs_gpu_encode_gate_has_waiters, obs_gpu_encode_gate_lock, obs_gpu_encode_gate_remove_waiter,
    obs_gpu_encode_gate_set_tearing_down, obs_gpu_encode_gate_tearing_down,
    obs_gpu_encode_gate_unlock, obs_gpu_encode_gate_wait, obs_gpu_encode_gate_wake,
};
use obs_core::gpu_encode_gate::TeardownGate;

/// Long enough for a call that should return; a call that should block is
/// given a short look only.
const RETURNS: Duration = Duration::from_secs(5);
const BLOCKS: Duration = Duration::from_millis(50);

#[test]
fn a_new_gate_is_open_and_idle() {
    let gate = TeardownGate::new();
    assert!(!gate.is_locked());
    assert!(!gate.tearing_down());
    assert!(!gate.has_waiters());
    assert_eq!(gate.waiters(), 0);
}

#[test]
fn the_lock_is_held_until_unlocked() {
    let gate = Arc::new(TeardownGate::new());
    gate.lock();
    assert!(gate.is_locked());

    let (tx, rx) = mpsc::channel();
    let other = Arc::clone(&gate);
    let thread = thread::spawn(move || {
        other.lock();
        tx.send(()).unwrap();
        other.unlock();
    });
    assert!(rx.recv_timeout(BLOCKS).is_err(), "a second lock waits");
    gate.unlock();
    rx.recv_timeout(RETURNS).expect("the unlock lets it in");
    thread.join().unwrap();
    assert!(!gate.is_locked());
}

#[test]
fn a_wait_lets_the_lock_go_and_returns_after_a_wake_with_the_lock() {
    let gate = Arc::new(TeardownGate::new());
    let (tx, rx) = mpsc::channel();
    let (started_tx, started_rx) = mpsc::channel();
    let waiter = Arc::clone(&gate);
    let thread = thread::spawn(move || {
        waiter.lock();
        started_tx.send(()).unwrap();
        let woke = waiter.wait();
        tx.send((woke, waiter.is_locked())).unwrap();
        waiter.unlock();
    });

    // The waiter has the lock, so this lock gets in once the wait lets it go.
    started_rx.recv_timeout(RETURNS).expect("the wait started");
    let (locked_tx, locked_rx) = mpsc::channel();
    let locker = Arc::clone(&gate);
    let lock_thread = thread::spawn(move || {
        locker.lock();
        locked_tx.send(()).unwrap();
    });
    locked_rx
        .recv_timeout(RETURNS)
        .expect("the wait let the lock go");
    lock_thread.join().unwrap();
    assert!(rx.recv_timeout(BLOCKS).is_err(), "no wake yet");

    assert!(gate.wake());
    assert!(
        rx.recv_timeout(BLOCKS).is_err(),
        "woken, the wait still needs the lock back"
    );
    gate.unlock();
    assert_eq!(rx.recv_timeout(RETURNS).expect("woken"), (true, true));
    thread.join().unwrap();
    assert!(!gate.is_locked());
}

#[test]
fn a_wake_before_the_wait_is_not_kept() {
    let gate = Arc::new(TeardownGate::new());
    assert!(gate.wake(), "a wake with no wait succeeds");

    let (tx, rx) = mpsc::channel();
    let (started_tx, started_rx) = mpsc::channel();
    let waiter = Arc::clone(&gate);
    let thread = thread::spawn(move || {
        waiter.lock();
        started_tx.send(()).unwrap();
        tx.send(waiter.wait()).unwrap();
        waiter.unlock();
    });
    started_rx.recv_timeout(RETURNS).expect("the wait started");
    // Sent with the lock held: this lock proves the wait let it go.
    gate.lock();
    gate.unlock();
    assert!(rx.recv_timeout(BLOCKS).is_err(), "the earlier wake is gone");
    assert!(gate.wake());
    assert_eq!(rx.recv_timeout(RETURNS), Ok(true));
    thread.join().unwrap();
}

#[test]
fn a_wake_releases_every_wait() {
    let gate = Arc::new(TeardownGate::new());
    let (tx, rx) = mpsc::channel();
    let mut threads = Vec::new();
    for _ in 0..3 {
        let waiter = Arc::clone(&gate);
        let tx = tx.clone();
        threads.push(thread::spawn(move || {
            waiter.lock();
            tx.send(()).unwrap();
            let woke = waiter.wait();
            waiter.unlock();
            tx.send(()).unwrap();
            assert!(woke);
        }));
    }
    for _ in 0..3 {
        rx.recv_timeout(RETURNS).expect("each wait started");
    }
    // Each sent before its wait; the lock proves each is now asleep.
    gate.lock();
    gate.unlock();
    assert!(gate.wake());
    for _ in 0..3 {
        rx.recv_timeout(RETURNS).expect("each wait woke");
    }
    for thread in threads {
        thread.join().unwrap();
    }
}

#[test]
fn the_flag_is_set_and_cleared() {
    let gate = TeardownGate::new();
    gate.set_tearing_down(true);
    assert!(gate.tearing_down());
    gate.set_tearing_down(false);
    assert!(!gate.tearing_down());
}

#[test]
fn the_waiter_count_goes_up_and_down_and_below_zero() {
    let gate = TeardownGate::new();
    gate.add_waiter();
    gate.add_waiter();
    assert!(gate.has_waiters());
    assert!(!gate.remove_waiter(), "one still waits");
    assert!(gate.remove_waiter(), "none waits any more");
    assert!(!gate.has_waiters());
    assert!(!gate.remove_waiter(), "below zero, as the C long");
    assert_eq!(gate.waiters(), -1);
    assert!(gate.has_waiters());
}

#[test]
fn the_entries_reach_one_gate() {
    let gate = obs_gpu_encode_gate_create();
    assert!(!gate.is_null());
    // SAFETY: the gate of `create()`, destroyed last.
    unsafe {
        obs_gpu_encode_gate_lock(gate);
        assert!(!obs_gpu_encode_gate_tearing_down(gate));
        obs_gpu_encode_gate_set_tearing_down(gate, true);
        assert!(obs_gpu_encode_gate_tearing_down(gate));
        obs_gpu_encode_gate_add_waiter(gate);
        assert!(obs_gpu_encode_gate_has_waiters(gate));
        assert!(obs_gpu_encode_gate_remove_waiter(gate));
        assert!(!obs_gpu_encode_gate_has_waiters(gate));
        assert!(obs_gpu_encode_gate_wake(gate));
        obs_gpu_encode_gate_unlock(gate);
        obs_gpu_encode_gate_destroy(gate);
    }
}

#[test]
fn the_entries_wait_for_a_wake() {
    struct Gate(*mut obs_core::ffi::gpu_encode_gate::GpuEncodeGate);
    // SAFETY: the gate is made for calls from several threads and outlives
    // the thread (joined before destroy).
    unsafe impl Send for Gate {}

    let gate = obs_gpu_encode_gate_create();
    let (tx, rx) = mpsc::channel();
    let (started_tx, started_rx) = mpsc::channel();
    let waiter = Gate(gate);
    let thread = thread::spawn(move || {
        let waiter = waiter;
        // SAFETY: a live gate (see `Send`).
        unsafe {
            obs_gpu_encode_gate_lock(waiter.0);
            started_tx.send(()).unwrap();
            tx.send(obs_gpu_encode_gate_wait(waiter.0)).unwrap();
            obs_gpu_encode_gate_unlock(waiter.0);
        }
    });
    started_rx.recv_timeout(RETURNS).expect("the wait started");
    assert!(rx.recv_timeout(BLOCKS).is_err(), "no wake yet");
    // SAFETY: a live gate. The waiter sent with the lock held, so this lock
    // proves that its wait let it go.
    unsafe {
        obs_gpu_encode_gate_lock(gate);
        assert!(obs_gpu_encode_gate_wake(gate));
        obs_gpu_encode_gate_unlock(gate);
    }
    assert_eq!(rx.recv_timeout(RETURNS), Ok(true));
    thread.join().unwrap();
    // SAFETY: the gate of `create()`, every thread joined.
    unsafe { obs_gpu_encode_gate_destroy(gate) };
}

#[test]
fn null_does_nothing() {
    let null = ptr::null_mut();
    // SAFETY: NULL is allowed everywhere.
    unsafe {
        obs_gpu_encode_gate_lock(null);
        obs_gpu_encode_gate_unlock(null);
        assert!(!obs_gpu_encode_gate_wait(null), "a NULL wait fails at once");
        assert!(obs_gpu_encode_gate_wake(null));
        assert!(!obs_gpu_encode_gate_tearing_down(null));
        obs_gpu_encode_gate_set_tearing_down(null, true);
        assert!(!obs_gpu_encode_gate_tearing_down(null));
        obs_gpu_encode_gate_add_waiter(null);
        assert!(!obs_gpu_encode_gate_has_waiters(null));
        assert!(!obs_gpu_encode_gate_remove_waiter(null));
        obs_gpu_encode_gate_destroy(null);
    }
}

/// One mix's encoders and pool, next to its gate, for real `start()` and
/// `stop()` calls on several threads.
#[derive(Default)]
struct Mix {
    encoders: usize,
    pool: bool,
    pool_inits: u32,
    pins: i64,
    /// Starts that entered the teardown wait.
    start_waits: u32,
    /// The held stop reached its inactive wait (its teardown is marked).
    stop_held: bool,
    release_stop: bool,
}

struct World {
    gate: TeardownGate,
    mix: std::sync::Mutex<Mix>,
    cv: std::sync::Condvar,
}

/// `start_gpu_encode()` / `stop_gpu_encode()` over the real gate; `hold`
/// keeps a stop in its inactive wait, as a texture encoder still inside its
/// callback keeps the worker busy.
struct Caller {
    world: Arc<World>,
    hold: bool,
}

impl Caller {
    fn mix(&self) -> std::sync::MutexGuard<'_, Mix> {
        self.world.mix.lock().unwrap()
    }
}

impl obs_core::gpu_encode_start_stop::GpuEncode for Caller {
    type Mix = bool;
    fn mix(&mut self) -> bool {
        true
    }
    fn found(&self, mix: bool) -> bool {
        mix
    }
    fn pin(&mut self, _: bool) {
        Caller::mix(self).pins += 1;
    }
    fn unpin(&mut self, _: bool) {
        Caller::mix(self).pins -= 1;
    }
    fn lock_lifecycle(&mut self, _: bool) {
        self.world.gate.lock();
    }
    fn unlock_lifecycle(&mut self, _: bool) {
        self.world.gate.unlock();
    }
    fn tearing_down(&mut self, _: bool) -> bool {
        self.world.gate.tearing_down()
    }
    fn set_tearing_down(&mut self, _: bool, tearing_down: bool) {
        self.world.gate.set_tearing_down(tearing_down);
    }
    fn wait_teardown(&mut self, _: bool) -> bool {
        // Counted with the gate's lock held, so a lock taken after the count
        // proves the wait let it go.
        Caller::mix(self).start_waits += 1;
        self.world.cv.notify_all();
        self.world.gate.wait()
    }
    fn wake_starts(&mut self, _: bool) -> bool {
        self.world.gate.wake()
    }
    fn log_wait_failed(&mut self) {}
    fn log_wake_failed(&mut self) {}
    fn enter_graphics(&mut self) {}
    fn leave_graphics(&mut self) {}
    fn lock_encoders(&mut self, _: bool) {}
    fn unlock_encoders(&mut self, _: bool) {}
    fn encoder_count(&mut self, _: bool) -> usize {
        Caller::mix(self).encoders
    }
    fn push_encoder(&mut self, _: bool) {
        Caller::mix(self).encoders += 1;
    }
    fn erase_encoder(&mut self, _: bool) {
        Caller::mix(self).encoders -= 1;
    }
    fn init_pool(&mut self, _: bool) -> bool {
        let mut mix = Caller::mix(self);
        assert!(!mix.pool, "a pool is built over a live one");
        mix.pool = true;
        mix.pool_inits += 1;
        true
    }
    fn free_pool(&mut self, _: bool) {
        Caller::mix(self).pool = false;
    }
    fn stop_pool_thread(&mut self, _: bool) {}
    fn raise_textures(&mut self, _: bool) {}
    fn lower_textures(&mut self, _: bool) {}
    fn wait_inactive(&mut self, _: bool) {
        if !self.hold {
            return;
        }
        let mut mix = Caller::mix(self);
        mix.stop_held = true;
        self.world.cv.notify_all();
        let (mix, timeout) = self
            .world
            .cv
            .wait_timeout_while(mix, RETURNS, |mix| !mix.release_stop)
            .unwrap();
        assert!(!timeout.timed_out() && mix.release_stop);
    }
    fn add_waiter(&mut self, _: bool) {
        self.world.gate.add_waiter();
    }
    fn remove_waiter(&mut self, _: bool) -> bool {
        self.world.gate.remove_waiter()
    }
    fn has_waiters(&mut self, _: bool) -> bool {
        self.world.gate.has_waiters()
    }
}

/// Replaces the Tier 2 case `test_encoder_error_stop` /
/// `gpu_encoder_teardown_wakes_every_waiting_start` (#7707). The last
/// encoder's stop (A) is held in its inactive wait, with its teardown marked.
/// Two starts (B, C) on their own threads must both enter the teardown wait
/// and stay there; once A's teardown ends, both must resume, the first
/// builds a new pool, the second joins it, and both encoders are in the mix.
/// With a wake that lets only one wait go, C never returns. Then both stop
/// and the mix is empty, without a pool, pin or teardown. Four threads of
/// its own, at most a few `RETURNS` long.
#[test]
fn a_teardown_lets_every_waiting_start_resume_and_add_its_encoder() {
    use obs_core::gpu_encode_start_stop::{start, stop};

    let world = Arc::new(World {
        gate: TeardownGate::new(),
        mix: std::sync::Mutex::new(Mix {
            encoders: 1,
            pool: true,
            pool_inits: 0,
            pins: 1,
            ..Mix::default()
        }),
        cv: std::sync::Condvar::new(),
    });
    let wait_for = |what: &str, done: &dyn Fn(&Mix) -> bool| {
        let mix = world.mix.lock().unwrap();
        let (mix, timeout) = world
            .cv
            .wait_timeout_while(mix, RETURNS, |mix| !done(mix))
            .unwrap();
        assert!(!timeout.timed_out() && done(&mix), "{what}");
    };

    let stop_a = {
        let world = Arc::clone(&world);
        thread::spawn(move || stop(&mut Caller { world, hold: true }))
    };
    wait_for("A's stop never reached its inactive wait", &|mix| {
        mix.stop_held
    });
    assert!(world.gate.tearing_down(), "A's stop marked the teardown");
    assert_eq!(world.mix.lock().unwrap().encoders, 0);

    let (tx, rx) = mpsc::channel();
    let starts: Vec<_> = ["B", "C"]
        .into_iter()
        .map(|name| {
            let world = Arc::clone(&world);
            let tx = tx.clone();
            thread::spawn(move || {
                let added = start(&mut Caller { world, hold: false });
                tx.send((name, added)).unwrap();
            })
        })
        .collect();
    wait_for("B and C did not both enter the teardown wait", &|mix| {
        mix.start_waits == 2
    });
    // Both counted with the gate's lock held: taking it proves both waits
    // let it go and sleep.
    world.gate.lock();
    world.gate.unlock();
    assert!(
        rx.recv_timeout(BLOCKS).is_err(),
        "a start returned during the teardown"
    );

    {
        world.mix.lock().unwrap().release_stop = true;
        world.cv.notify_all();
    }
    let mut resumed = Vec::new();
    for _ in 0..2 {
        let (name, added) = rx
            .recv_timeout(RETURNS)
            .expect("a start stayed in the teardown wait after it ended");
        assert!(added, "start {name} failed");
        resumed.push(name);
    }
    resumed.sort_unstable();
    assert_eq!(resumed, ["B", "C"]);
    stop_a.join().unwrap();
    for thread in starts {
        thread.join().unwrap();
    }
    {
        let mix = world.mix.lock().unwrap();
        assert_eq!((mix.encoders, mix.pool, mix.pool_inits), (2, true, 1));
        assert_eq!(mix.pins, 2, "A unpinned, B and C keep theirs");
        assert_eq!(mix.start_waits, 2, "each start waited once");
    }
    assert!(!world.gate.tearing_down() && !world.gate.is_locked());

    for _ in 0..2 {
        let world = Arc::clone(&world);
        thread::spawn(move || stop(&mut Caller { world, hold: false }))
            .join()
            .unwrap();
    }
    let mix = world.mix.lock().unwrap();
    assert_eq!((mix.encoders, mix.pool, mix.pins), (0, false, 0));
    assert!(!world.gate.tearing_down() && !world.gate.is_locked());
    assert_eq!(world.gate.waiters(), 0);
}
