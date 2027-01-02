//! `obs_gpu_encode_queue_*` (#7707): the hidden entries of
//! `libobs/obs-video-gpu-encode-queue.c.h` that a mix's render
//! (`obs-video.c.h`) and GPU encode thread (`obs-video-gpu-encode.c.h`) call
//! under the mix's `gpu_encoder_mutex`. The frames are
//! [`crate::gpu_encode_queue::FrameQueue`], owned by a `Box` behind the
//! opaque `struct gpu_encode_queue *`. A `Mutex` around it keeps a call that
//! broke that rule from racing; it is never contended.
//!
//! NULL queues and frames: the getters return 0 or false, the rest do
//! nothing, as in the C. The mix's queue is NULL once its encode was freed,
//! and the render can still queue one frame then (the emptied deques of the
//! mix had no frame either).
use std::sync::{Mutex, MutexGuard, PoisonError};

use crate::gpu_encode_queue::{FrameQueue, TexFrame};

/// `struct gpu_encode_queue`, opaque to C.
pub struct GpuEncodeQueue(Mutex<FrameQueue>);

/// # Safety
/// `queue` is NULL or comes from [`obs_gpu_encode_queue_create`] and is not
/// destroyed.
unsafe fn lock<'a>(queue: *const GpuEncodeQueue) -> Option<MutexGuard<'a, FrameQueue>> {
    // SAFETY: the caller's contract.
    let queue = unsafe { queue.as_ref() }?;
    Some(queue.0.lock().unwrap_or_else(PoisonError::into_inner))
}

/// Copies `frame` in.
///
/// # Safety
/// `frame` is NULL or points to a valid `struct obs_tex_frame`.
unsafe fn read(frame: *const TexFrame) -> Option<TexFrame> {
    // SAFETY: the caller's contract.
    unsafe { frame.as_ref() }.copied()
}

/// Copies `value` out to `frame`; false when there is none.
///
/// # Safety
/// `frame` is NULL or points to a writable `struct obs_tex_frame`.
unsafe fn write(frame: *mut TexFrame, value: Option<TexFrame>) -> bool {
    // SAFETY: the caller's contract.
    match (unsafe { frame.as_mut() }, value) {
        (Some(out), Some(value)) => {
            *out = value;
            true
        }
        _ => false,
    }
}

/// `obs_gpu_encode_queue_create()`: no frame. Never NULL.
#[unsafe(no_mangle)]
pub extern "C" fn obs_gpu_encode_queue_create() -> *mut GpuEncodeQueue {
    Box::into_raw(Box::new(GpuEncodeQueue(Mutex::new(FrameQueue::new()))))
}

/// `obs_gpu_encode_queue_destroy()`: frees the queue, not the textures of
/// frames still in it (the caller drains them first). NULL does nothing.
///
/// # Safety
/// `queue` is NULL or comes from [`obs_gpu_encode_queue_create`], is not
/// destroyed, and no other call on it runs or follows.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_gpu_encode_queue_destroy(queue: *mut GpuEncodeQueue) {
    if !queue.is_null() {
        // SAFETY: the caller's contract: the queue's own box, last use.
        drop(unsafe { Box::from_raw(queue) });
    }
}

/// `obs_gpu_encode_queue_drain()`: pops the oldest queued frame, else the
/// oldest available one, into `frame`; false when the queue is empty.
///
/// # Safety
/// As for [`lock`] and [`write`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_gpu_encode_queue_drain(
    queue: *const GpuEncodeQueue,
    frame: *mut TexFrame,
) -> bool {
    // SAFETY: the caller's contract.
    let Some(mut q) = (unsafe { lock(queue) }) else {
        return false;
    };
    if frame.is_null() {
        return false;
    }
    // SAFETY: the caller's contract.
    unsafe { write(frame, q.drain()) }
}

/// `obs_gpu_encode_queue_add()`: makes a copy of `frame` available.
///
/// # Safety
/// As for [`lock`] and [`read`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_gpu_encode_queue_add(
    queue: *const GpuEncodeQueue,
    frame: *const TexFrame,
) {
    // SAFETY: the caller's contract.
    if let (Some(mut q), Some(frame)) = unsafe { (lock(queue), read(frame)) } {
        q.add(frame);
    }
}

/// `obs_gpu_encode_queue_available()`: the available frames.
///
/// # Safety
/// As for [`lock`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_gpu_encode_queue_available(queue: *const GpuEncodeQueue) -> usize {
    // SAFETY: the caller's contract.
    unsafe { lock(queue) }.map_or(0, |q| q.available())
}

/// `obs_gpu_encode_queue_queued()`: the queued frames.
///
/// # Safety
/// As for [`lock`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_gpu_encode_queue_queued(queue: *const GpuEncodeQueue) -> usize {
    // SAFETY: the caller's contract.
    unsafe { lock(queue) }.map_or(0, |q| q.queued())
}

/// `obs_gpu_encode_queue_repeat_last()`: adds a repeat to the newest queued
/// frame; false when none is queued.
///
/// # Safety
/// As for [`lock`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_gpu_encode_queue_repeat_last(queue: *const GpuEncodeQueue) -> bool {
    // SAFETY: the caller's contract.
    unsafe { lock(queue) }.is_some_and(|mut q| q.repeat_last())
}

/// `obs_gpu_encode_queue_take()`: pops the oldest available frame into
/// `frame`; an empty side leaves `frame` as it was.
///
/// # Safety
/// As for [`lock`] and [`write`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_gpu_encode_queue_take(
    queue: *const GpuEncodeQueue,
    frame: *mut TexFrame,
) {
    if frame.is_null() {
        return;
    }
    // SAFETY: the caller's contract.
    if let Some(mut q) = unsafe { lock(queue) } {
        // SAFETY: the caller's contract.
        unsafe { write(frame, q.take()) };
    }
}

/// `obs_gpu_encode_queue_push()`: queues a copy of `frame`, after the
/// others.
///
/// # Safety
/// As for [`lock`] and [`read`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_gpu_encode_queue_push(
    queue: *const GpuEncodeQueue,
    frame: *const TexFrame,
) {
    // SAFETY: the caller's contract.
    if let (Some(mut q), Some(frame)) = unsafe { (lock(queue), read(frame)) } {
        q.push(frame);
    }
}

/// `obs_gpu_encode_queue_pop()`: pops the oldest queued frame into `frame`;
/// an empty side leaves `frame` as it was.
///
/// # Safety
/// As for [`lock`] and [`write`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_gpu_encode_queue_pop(
    queue: *const GpuEncodeQueue,
    frame: *mut TexFrame,
) {
    if frame.is_null() {
        return;
    }
    // SAFETY: the caller's contract.
    if let Some(mut q) = unsafe { lock(queue) } {
        // SAFETY: the caller's contract.
        unsafe { write(frame, q.pop()) };
    }
}

/// `obs_gpu_encode_queue_requeue()`: queues a copy of `frame` again, before
/// the others.
///
/// # Safety
/// As for [`lock`] and [`read`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_gpu_encode_queue_requeue(
    queue: *const GpuEncodeQueue,
    frame: *const TexFrame,
) {
    // SAFETY: the caller's contract.
    if let (Some(mut q), Some(frame)) = unsafe { (lock(queue), read(frame)) } {
        q.requeue(frame);
    }
}
