//! Tier 1 for `obs-core::gpu_encode_queue` and its hidden entries (#7707):
//! the texture frames of a mix's GPU encode.
use std::ptr;

use obs_core::ffi::gpu_encode_queue::{
    obs_gpu_encode_queue_add, obs_gpu_encode_queue_available, obs_gpu_encode_queue_create,
    obs_gpu_encode_queue_destroy, obs_gpu_encode_queue_drain, obs_gpu_encode_queue_pop,
    obs_gpu_encode_queue_push, obs_gpu_encode_queue_queued, obs_gpu_encode_queue_repeat_last,
    obs_gpu_encode_queue_requeue, obs_gpu_encode_queue_take,
};
use obs_core::gpu_encode_queue::{FrameQueue, TexFrame};

fn frame(n: u64) -> TexFrame {
    TexFrame {
        tex: ptr::without_provenance_mut(0x1000 + usize::try_from(n).unwrap()),
        tex_uv: ptr::without_provenance_mut(0x2000 + usize::try_from(n).unwrap()),
        handle: u32::try_from(n).unwrap(),
        timestamp: n * 10,
        lock_key: n * 100,
        count: 1,
        released: n % 2 == 0,
    }
}

#[test]
fn gpu_encode_queue_render_and_thread_hand_frames_on() {
    let mut q = FrameQueue::new();
    for n in 0..3 {
        q.add(frame(n));
    }
    assert_eq!((q.available(), q.queued()), (3, 0));
    assert!(!q.repeat_last(), "nothing queued to repeat");

    // the render takes the oldest free frame and queues it
    let taken = q.take().unwrap();
    assert_eq!(taken, frame(0));
    q.push(taken);
    assert!(q.repeat_last());
    assert_eq!((q.available(), q.queued()), (2, 1));

    // the thread pops it with its repeat, puts it back in front, then frees it
    let mut popped = q.pop().unwrap();
    assert_eq!(popped.count, 2);
    q.push(frame(7));
    popped.count = 1;
    q.requeue(popped);
    assert_eq!(q.pop().unwrap().handle, 0, "requeued ahead of newer frames");
    q.add(popped);
    assert_eq!(q.pop(), Some(frame(7)));
    assert_eq!(q.pop(), None);

    // the frees keep their order: 1, 2, then the returned 0
    assert_eq!(q.take().unwrap().handle, 1);
    q.push(frame(1));
    let drained: Vec<u32> = std::iter::from_fn(|| q.drain()).map(|f| f.handle).collect();
    assert_eq!(
        drained,
        [1, 2, 0],
        "queued frames first, then the available ones"
    );
    assert_eq!((q.available(), q.queued()), (0, 0));
    assert_eq!(q.take(), None);
}

#[test]
fn gpu_encode_queue_repeat_wraps_at_int_max() {
    let mut q = FrameQueue::new();
    q.push(TexFrame {
        count: i32::MAX,
        ..TexFrame::default()
    });
    assert!(q.repeat_last());
    assert_eq!(q.pop().unwrap().count, i32::MIN);
}

#[test]
fn gpu_encode_queue_entries() {
    let q = obs_gpu_encode_queue_create();
    assert!(!q.is_null());
    // SAFETY: `q` is live until the destroy below; frames are locals.
    unsafe {
        for n in 0..2 {
            obs_gpu_encode_queue_add(q, &frame(n));
        }
        assert_eq!(obs_gpu_encode_queue_available(q), 2);
        assert!(!obs_gpu_encode_queue_repeat_last(q));

        let mut tf = TexFrame::default();
        obs_gpu_encode_queue_take(q, &mut tf);
        assert_eq!(tf, frame(0));
        obs_gpu_encode_queue_push(q, &tf);
        assert!(obs_gpu_encode_queue_repeat_last(q));
        assert_eq!(obs_gpu_encode_queue_queued(q), 1);

        let mut out = TexFrame::default();
        obs_gpu_encode_queue_pop(q, &mut out);
        assert_eq!(out.count, 2);
        obs_gpu_encode_queue_requeue(q, &out);

        // an empty side leaves the frame alone
        let mut keep = frame(9);
        obs_gpu_encode_queue_take(q, &mut tf);
        obs_gpu_encode_queue_take(q, &mut keep);
        assert_eq!(keep, frame(9));
        assert_eq!(tf, frame(1));

        let mut drained = Vec::new();
        while obs_gpu_encode_queue_drain(q, &mut out) {
            drained.push(out.handle);
        }
        assert_eq!(drained, [0]);
        obs_gpu_encode_queue_pop(q, &mut keep);
        assert_eq!(keep, frame(9));
        obs_gpu_encode_queue_destroy(q);
    }
}

#[test]
fn gpu_encode_queue_entries_take_null() {
    // SAFETY: NULL queues and frames are allowed.
    unsafe {
        let mut tf = frame(3);
        assert_eq!(obs_gpu_encode_queue_available(ptr::null()), 0);
        assert_eq!(obs_gpu_encode_queue_queued(ptr::null()), 0);
        assert!(!obs_gpu_encode_queue_repeat_last(ptr::null()));
        assert!(!obs_gpu_encode_queue_drain(ptr::null(), &mut tf));
        obs_gpu_encode_queue_add(ptr::null(), &tf);
        obs_gpu_encode_queue_take(ptr::null(), &mut tf);
        obs_gpu_encode_queue_push(ptr::null(), &tf);
        obs_gpu_encode_queue_pop(ptr::null(), &mut tf);
        obs_gpu_encode_queue_requeue(ptr::null(), &tf);
        obs_gpu_encode_queue_destroy(ptr::null_mut());
        assert_eq!(tf, frame(3));

        let q = obs_gpu_encode_queue_create();
        obs_gpu_encode_queue_add(q, ptr::null());
        obs_gpu_encode_queue_push(q, ptr::null());
        obs_gpu_encode_queue_requeue(q, ptr::null());
        assert_eq!(obs_gpu_encode_queue_available(q), 0);
        assert_eq!(obs_gpu_encode_queue_queued(q), 0);
        obs_gpu_encode_queue_add(q, &tf);
        assert!(!obs_gpu_encode_queue_drain(q, ptr::null_mut()));
        obs_gpu_encode_queue_take(q, ptr::null_mut());
        assert_eq!(
            obs_gpu_encode_queue_available(q),
            1,
            "a NULL frame takes nothing"
        );
        obs_gpu_encode_queue_destroy(q);
    }
}
