//! Tier 3: the original texture frame queues of a mix's GPU encode
//! (`oracle_obs_gpu_encode_queue_*`, two `struct deque`s) and the Rust
//! entries (#7707), over the same steps. After each step the log records the
//! frame that came out (or whether a repeat was added) and both counts; the
//! logs must match, and so must the `struct obs_tex_frame` layout. Taking or
//! popping from an empty side is in the steps (both leave the frame alone),
//! and so is a NULL queue, which the render can still meet after the encode
//! was freed.
//!
//! Excluded: a repeat past `INT_MAX` (undefined in the C; the Rust wraps).
use std::mem::{offset_of, size_of};
use std::ptr;

use obs_core::ffi::gpu_encode_queue::{
    GpuEncodeQueue, obs_gpu_encode_queue_add, obs_gpu_encode_queue_available,
    obs_gpu_encode_queue_create, obs_gpu_encode_queue_destroy, obs_gpu_encode_queue_drain,
    obs_gpu_encode_queue_pop, obs_gpu_encode_queue_push, obs_gpu_encode_queue_queued,
    obs_gpu_encode_queue_repeat_last, obs_gpu_encode_queue_requeue, obs_gpu_encode_queue_take,
};
use obs_core::gpu_encode_queue::TexFrame;
use proptest::prelude::*;

/// `struct gpu_encode_queue` of the original, opaque.
#[repr(C)]
struct OracleQueue {
    _private: [u8; 0],
}

unsafe extern "C" {
    fn oracle_obs_gpu_encode_queue_create() -> *mut OracleQueue;
    fn oracle_obs_gpu_encode_queue_destroy(queue: *mut OracleQueue);
    fn oracle_obs_gpu_encode_queue_drain(queue: *mut OracleQueue, frame: *mut TexFrame) -> bool;
    fn oracle_obs_gpu_encode_queue_add(queue: *mut OracleQueue, frame: *const TexFrame);
    fn oracle_obs_gpu_encode_queue_available(queue: *const OracleQueue) -> usize;
    fn oracle_obs_gpu_encode_queue_queued(queue: *const OracleQueue) -> usize;
    fn oracle_obs_gpu_encode_queue_repeat_last(queue: *mut OracleQueue) -> bool;
    fn oracle_obs_gpu_encode_queue_take(queue: *mut OracleQueue, frame: *mut TexFrame);
    fn oracle_obs_gpu_encode_queue_push(queue: *mut OracleQueue, frame: *const TexFrame);
    fn oracle_obs_gpu_encode_queue_pop(queue: *mut OracleQueue, frame: *mut TexFrame);
    fn oracle_obs_gpu_encode_queue_requeue(queue: *mut OracleQueue, frame: *const TexFrame);
    fn oracle_obs_gpu_encode_queue_frame_size() -> usize;
    fn oracle_obs_gpu_encode_queue_frame_count_offset() -> usize;
}

#[derive(Clone, Copy)]
enum Queue {
    Original(*mut OracleQueue),
    Ported(*mut GpuEncodeQueue),
}

// SAFETY (every method): a live queue from `create()` of its side, and frames
// that are locals.
impl Queue {
    fn drain(self, f: &mut TexFrame) -> bool {
        // SAFETY: see the impl.
        unsafe {
            match self {
                Self::Original(q) => oracle_obs_gpu_encode_queue_drain(q, f),
                Self::Ported(q) => obs_gpu_encode_queue_drain(q, f),
            }
        }
    }
    fn add(self, f: &TexFrame) {
        // SAFETY: see the impl.
        unsafe {
            match self {
                Self::Original(q) => oracle_obs_gpu_encode_queue_add(q, f),
                Self::Ported(q) => obs_gpu_encode_queue_add(q, f),
            }
        }
    }
    fn counts(self) -> (usize, usize) {
        // SAFETY: see the impl.
        unsafe {
            match self {
                Self::Original(q) => (
                    oracle_obs_gpu_encode_queue_available(q),
                    oracle_obs_gpu_encode_queue_queued(q),
                ),
                Self::Ported(q) => (
                    obs_gpu_encode_queue_available(q),
                    obs_gpu_encode_queue_queued(q),
                ),
            }
        }
    }
    fn repeat_last(self) -> bool {
        // SAFETY: see the impl.
        unsafe {
            match self {
                Self::Original(q) => oracle_obs_gpu_encode_queue_repeat_last(q),
                Self::Ported(q) => obs_gpu_encode_queue_repeat_last(q),
            }
        }
    }
    fn take(self, f: &mut TexFrame) {
        // SAFETY: see the impl.
        unsafe {
            match self {
                Self::Original(q) => oracle_obs_gpu_encode_queue_take(q, f),
                Self::Ported(q) => obs_gpu_encode_queue_take(q, f),
            }
        }
    }
    fn push(self, f: &TexFrame) {
        // SAFETY: see the impl.
        unsafe {
            match self {
                Self::Original(q) => oracle_obs_gpu_encode_queue_push(q, f),
                Self::Ported(q) => obs_gpu_encode_queue_push(q, f),
            }
        }
    }
    fn pop(self, f: &mut TexFrame) {
        // SAFETY: see the impl.
        unsafe {
            match self {
                Self::Original(q) => oracle_obs_gpu_encode_queue_pop(q, f),
                Self::Ported(q) => obs_gpu_encode_queue_pop(q, f),
            }
        }
    }
    fn requeue(self, f: &TexFrame) {
        // SAFETY: see the impl.
        unsafe {
            match self {
                Self::Original(q) => oracle_obs_gpu_encode_queue_requeue(q, f),
                Self::Ported(q) => obs_gpu_encode_queue_requeue(q, f),
            }
        }
    }
    fn destroy(self) {
        // SAFETY: see the impl.
        unsafe {
            match self {
                Self::Original(q) => oracle_obs_gpu_encode_queue_destroy(q),
                Self::Ported(q) => obs_gpu_encode_queue_destroy(q),
            }
        }
    }
}

#[derive(Clone, Copy, Debug)]
enum Step {
    Add,
    Repeat,
    Take,
    Push,
    Pop,
    Requeue,
    Drain,
}

fn new_frame(serial: u64) -> TexFrame {
    let n = usize::try_from(serial).unwrap();
    TexFrame {
        tex: ptr::without_provenance_mut(0x10 * (n + 1)),
        tex_uv: ptr::without_provenance_mut(0x10 * (n + 1) + 8),
        handle: u32::try_from(serial).unwrap(),
        timestamp: serial * 1000,
        lock_key: serial * 7,
        count: 1,
        released: serial % 3 == 0,
    }
}

fn show(f: &TexFrame) -> String {
    format!(
        "{:?}/{:?} h{} ts{} k{} c{} r{}",
        f.tex, f.tex_uv, f.handle, f.timestamp, f.lock_key, f.count, f.released
    )
}

fn trace(q: Queue, steps: &[Step]) -> Vec<String> {
    let mut log = Vec::new();
    let mut serial = 0;
    // the frame in the caller's hands (the render's or the thread's)
    let mut held: Option<TexFrame> = None;
    for &step in steps {
        let line = match step {
            Step::Add => {
                let f = held.take().unwrap_or_else(|| {
                    serial += 1;
                    new_frame(serial)
                });
                q.add(&f);
                format!("add {}", show(&f))
            }
            Step::Repeat => format!("repeat {}", q.repeat_last()),
            Step::Take if held.is_none() => {
                let mut f = TexFrame::default();
                q.take(&mut f);
                let line = format!("take {}", show(&f));
                held = Some(f);
                line
            }
            Step::Push => {
                let mut f = held.take().unwrap_or_else(|| {
                    serial += 1;
                    new_frame(serial)
                });
                f.timestamp += 1;
                q.push(&f);
                format!("push {}", show(&f))
            }
            Step::Pop if held.is_none() => {
                let mut f = TexFrame::default();
                q.pop(&mut f);
                let line = format!("pop {}", show(&f));
                held = Some(f);
                line
            }
            Step::Requeue => match held.take() {
                Some(mut f) => {
                    f.count -= 1;
                    q.requeue(&f);
                    format!("requeue {}", show(&f))
                }
                None => continue,
            },
            Step::Drain => {
                let mut f = TexFrame::default();
                let got = q.drain(&mut f);
                format!("drain {got} {}", show(&f))
            }
            _ => continue,
        };
        let (available, queued) = q.counts();
        log.push(format!("{line} | {available} {queued}"));
    }
    let mut f = TexFrame::default();
    while q.drain(&mut f) {
        log.push(format!("end drain {}", show(&f)));
    }
    q.destroy();
    log
}

fn both(steps: &[Step]) -> (Vec<String>, Vec<String>) {
    // SAFETY: fresh queues, destroyed by `trace`.
    let original = trace(
        Queue::Original(unsafe { oracle_obs_gpu_encode_queue_create() }),
        steps,
    );
    let ported = trace(Queue::Ported(obs_gpu_encode_queue_create()), steps);
    (original, ported)
}

#[test]
fn gpu_encode_queue_frame_layout_matches() {
    // SAFETY: plain getters.
    let (size, count) = unsafe {
        (
            oracle_obs_gpu_encode_queue_frame_size(),
            oracle_obs_gpu_encode_queue_frame_count_offset(),
        )
    };
    assert_eq!(size, size_of::<TexFrame>());
    assert_eq!(count, offset_of!(TexFrame, count));
}

#[test]
fn gpu_encode_queue_parity_null_queue() {
    let sides = [
        Queue::Original(ptr::null_mut()),
        Queue::Ported(ptr::null_mut()),
    ];
    let logs = sides.map(|q| {
        let mut f = new_frame(4);
        q.add(&f);
        q.push(&f);
        q.requeue(&f);
        q.take(&mut f);
        q.pop(&mut f);
        let drained = q.drain(&mut f);
        (q.counts(), q.repeat_last(), drained, show(&f))
    });
    assert_eq!(logs[0], ((0, 0), false, false, show(&new_frame(4))));
    assert_eq!(logs[0], logs[1]);
}

#[test]
fn gpu_encode_queue_parity_render_and_thread() {
    use Step::*;
    let steps = [
        Take, Pop, Repeat, Add, Add, Add, Take, Push, Repeat, Repeat, Take, Push, Pop, Requeue,
        Pop, Add, Pop, Requeue, Take, Push, Drain, Pop, Add, Drain, Drain, Drain, Drain, Drain,
        Repeat,
    ];
    let (original, ported) = both(&steps);
    assert!(original.len() > 20, "{original:#?}");
    assert_eq!(original, ported);
}

fn step() -> impl Strategy<Value = Step> {
    prop_oneof![
        Just(Step::Add),
        Just(Step::Repeat),
        Just(Step::Take),
        Just(Step::Push),
        Just(Step::Pop),
        Just(Step::Requeue),
        Just(Step::Drain),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]
    #[test]
    fn gpu_encode_queue_parity_any_steps(steps in prop::collection::vec(step(), 0..64)) {
        let (original, ported) = both(&steps);
        prop_assert_eq!(original, ported);
    }
}
