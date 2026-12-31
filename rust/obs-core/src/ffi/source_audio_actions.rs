//! The owner of a source's queue of audio actions (#7708): the volume, mute
//! and push-to-talk changes that the settings and the hotkeys queue with a
//! timestamp, and that the audio thread applies at that time.
//!
//! The queue stays a `DARRAY` in `struct obs_source`, with no copy here: the
//! unchanged C tests read and write it on live sources ("C-stored" in the
//! ownership rules of `docs/rust-port/testing-policy.md`).
//!
//! [`AudioActions`] is the way to it. [`AudioActions::lock`] takes the
//! source's own `audio_actions_mutex` and dropping the value unlocks it.
//!
//! `audio_actions_mutex` is not recursive and is an innermost lock: while a
//! value lives, its thread locks nothing else and calls no callback, signal or
//! log handler. No method here does.
//!
//! ThreadSanitizer builds instrument only the C, so they see the mutex but not
//! the reads and writes made here. The guard and
//! `ci/test_audio_actions_field_access.py` are what keep them under the lock.
//!
//! No intentional differences from C.

use core::ffi::{c_int, c_void};
use core::marker::PhantomData;
use core::mem::ManuallyDrop;
use core::ptr::NonNull;

use obs_util::ffi::darray::{darray, darray_ensure_capacity};

/// What a queued `struct audio_action` does: its `type` and the union member
/// that type reads.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ActionKind {
    /// `AUDIO_ACTION_VOL`: `source->volume = vol`.
    Volume(f32),
    /// `AUDIO_ACTION_MUTE`: `source->muted = set`.
    Mute(bool),
    /// `AUDIO_ACTION_PTT`: `source->push_to_talk_pressed = set`.
    PushToTalk(bool),
    /// `AUDIO_ACTION_PTM`: `source->push_to_mute_pressed = set`.
    PushToMute(bool),
    /// Any other `type`, which nothing in libobs queues: the C's switch has no
    /// case for it.
    Other(i32),
}

/// A copy of one queued `struct audio_action`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Action {
    /// `timestamp`.
    pub timestamp: u64,
    /// `type` and its value.
    pub kind: ActionKind,
}

/// `struct audio_action`; the adapters check the layout.
#[repr(C)]
#[derive(Clone, Copy)]
struct Raw {
    timestamp: u64,
    kind: c_int,
    /// The union of `float vol` and `bool set`, as bytes.
    value: [u8; 4],
}

const VOL: c_int = 0;
const MUTE: c_int = 1;
const PTT: c_int = 2;
const PTM: c_int = 3;

impl From<Raw> for Action {
    #[inline]
    fn from(raw: Raw) -> Self {
        let set = raw.value[0] != 0;
        Self {
            timestamp: raw.timestamp,
            kind: match raw.kind {
                VOL => ActionKind::Volume(f32::from_ne_bytes(raw.value)),
                MUTE => ActionKind::Mute(set),
                PTT => ActionKind::PushToTalk(set),
                PTM => ActionKind::PushToMute(set),
                other => ActionKind::Other(other),
            },
        }
    }
}

impl From<Action> for Raw {
    #[inline]
    fn from(action: Action) -> Self {
        let set = |set: bool| [u8::from(set), 0, 0, 0];
        let (kind, value) = match action.kind {
            ActionKind::Volume(vol) => (VOL, vol.to_ne_bytes()),
            ActionKind::Mute(value) => (MUTE, set(value)),
            ActionKind::PushToTalk(value) => (PTT, set(value)),
            ActionKind::PushToMute(value) => (PTM, set(value)),
            ActionKind::Other(kind) => (kind, [0; 4]),
        };
        Self {
            timestamp: action.timestamp,
            kind,
            value,
        }
    }
}

unsafe extern "C" {
    fn obs_source_audio_actions_queue(source: *mut c_void) -> *mut darray;
    // C locks its own mutex: on Windows, Rust can link another pthread library.
    fn obs_source_audio_actions_lock(source: *mut c_void);
    fn obs_source_audio_actions_unlock(source: *mut c_void);
}

/// A source's queue of audio actions, for as long as this thread holds
/// `audio_actions_mutex`.
#[derive(Debug)]
pub struct AudioActions {
    source: NonNull<c_void>,
    /// The thread that locks the mutex unlocks it: neither `Send` nor `Sync`.
    thread: PhantomData<*mut ()>,
}

impl Drop for AudioActions {
    #[inline]
    fn drop(&mut self) {
        // SAFETY: a live source whose mutex `lock` took on this thread. `held`
        // hands out no value that is dropped.
        unsafe { obs_source_audio_actions_unlock(self.source.as_ptr()) };
    }
}

// SAFETY (every method): the queue of the live source, which this thread has to
// itself until the value is dropped (`lock`, `held`). Its array has `num` valid
// `struct audio_action`, allocated by bmem. No method keeps a reference.
impl AudioActions {
    /// Takes `audio_actions_mutex` until the value is dropped.
    ///
    /// # Safety
    /// `source` is a live source that outlives the value. This thread does not
    /// hold its `audio_actions_mutex`.
    #[inline]
    pub unsafe fn lock(source: NonNull<c_void>) -> Self {
        // SAFETY: a live source whose mutex this thread does not hold.
        unsafe { obs_source_audio_actions_lock(source.as_ptr()) };
        Self {
            source,
            thread: PhantomData,
        }
    }

    /// The queue of a source whose `audio_actions_mutex` is not this value's to
    /// unlock, so it is never dropped.
    ///
    /// # Safety
    /// `source` is a live source that outlives the value. This thread holds its
    /// `audio_actions_mutex` for as long as the value lives, or nothing else
    /// can reach the source.
    #[inline]
    pub const unsafe fn held(source: NonNull<c_void>) -> ManuallyDrop<Self> {
        ManuallyDrop::new(Self {
            source,
            thread: PhantomData,
        })
    }

    #[inline]
    fn queue(&self) -> *mut darray {
        // SAFETY: a live source.
        unsafe { obs_source_audio_actions_queue(self.source.as_ptr()) }
    }

    /// `da_push_back(audio_actions, &action)`.
    #[inline]
    pub fn push(&self, action: Action) {
        let queue = self.queue();
        // SAFETY: see the impl; the capacity covers the new element.
        unsafe {
            let num = (*queue).num;
            darray_ensure_capacity(size_of::<Raw>(), queue, num + 1);
            (*queue).array.cast::<Raw>().add(num).write(action.into());
            (*queue).num = num + 1;
        }
    }

    /// `audio_actions.array[0]`, `None` for an empty queue.
    #[inline]
    pub fn first(&self) -> Option<Action> {
        let queue = self.queue();
        // SAFETY: see the impl; read only when there is an element.
        unsafe { ((*queue).num > 0).then(|| (*queue).array.cast::<Raw>().read().into()) }
    }

    /// `da_erase(audio_actions, 0)`; nothing for an empty queue.
    #[inline]
    pub fn pop_first(&self) {
        let queue = self.queue();
        // SAFETY: see the impl; the elements after the first move down by one.
        unsafe {
            if let Some(left) = (*queue).num.checked_sub(1) {
                let first = (*queue).array.cast::<Raw>();
                first.copy_from(first.add(1), left);
                (*queue).num = left;
            }
        }
    }
}
