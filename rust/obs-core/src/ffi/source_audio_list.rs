//! The owner of the core's list of audio sources (#7708): the steps of
//! [`crate::source_audio_list`] on `obs->data.first_audio_source` and the links
//! in each `struct obs_source`.
//!
//! The links stay in the C structs, with no copy here: the unchanged C tests
//! read them ("C-stored" in the ownership rules of
//! `docs/rust-port/testing-policy.md`).
//!
//! [`AudioSources::lock`] takes `audio_sources_mutex` and dropping the value
//! unlocks it. The audio thread takes the `audio_buf_mutex` of a source while
//! it holds this mutex, so a thread that holds an `audio_buf_mutex` must not
//! come here.
//!
//! No intentional differences from C.

use core::ffi::c_void;
use core::marker::PhantomData;
use core::ptr::{NonNull, null_mut};

use crate::source_audio_list::{self, Links};

/// `struct obs_source_audio_list_offsets` (`obs-internal.h`): the offset of
/// each link in `struct obs_source`.
#[repr(C)]
struct Offsets {
    next: usize,
    prev_next: usize,
}

unsafe extern "C" {
    #[link_name = "obs_source_audio_list_offsets"]
    safe static OFFSETS: Offsets;
    fn obs_source_audio_list_head() -> NonNull<*mut c_void>;
    // C locks its own mutex: on Windows, Rust can link another pthread library.
    fn obs_source_audio_list_lock();
    fn obs_source_audio_list_unlock();
}

/// A non-NULL `obs_source_t *`.
pub type Source = NonNull<c_void>;
type Slot = NonNull<*mut c_void>;

/// The links in the C structs.
#[derive(Debug)]
pub struct RawLinks {
    head: Slot,
    /// They belong to the thread that holds the mutex.
    thread: PhantomData<*mut ()>,
}

impl RawLinks {
    /// The links, without the mutex.
    ///
    /// # Safety
    /// The core is live for as long as the value is used, and nothing else
    /// reads or writes the list in that time. Every source passed to the value
    /// is live, and so is every source on the list.
    #[must_use]
    pub unsafe fn unguarded() -> Self {
        Self {
            // SAFETY: the live core.
            head: unsafe { obs_source_audio_list_head() },
            thread: PhantomData,
        }
    }
}

// SAFETY (every method): `unguarded`'s caller promises live sources and that
// this value has the links to itself. The offsets are C's `offsetof`.
impl Links for RawLinks {
    type Source = Source;
    type Slot = Slot;
    fn head(&self) -> Slot {
        self.head
    }
    fn next_slot(&self, source: Source) -> Slot {
        // SAFETY: see the impl.
        unsafe { source.byte_add(OFFSETS.next).cast() }
    }
    fn read(&self, slot: Slot) -> Option<Source> {
        // SAFETY: see the impl; the head or a live source's link.
        NonNull::new(unsafe { slot.read() })
    }
    fn write(&mut self, slot: Slot, source: Option<Source>) {
        // SAFETY: see the impl; the head or a live source's link.
        unsafe { slot.write(source.map_or(null_mut(), Source::as_ptr)) };
    }
    fn slot_of(&self, source: Source) -> Option<Slot> {
        // SAFETY: see the impl.
        unsafe {
            source
                .byte_add(OFFSETS.prev_next)
                .cast::<Option<Slot>>()
                .read()
        }
    }
    fn set_slot_of(&mut self, source: Source, slot: Slot) {
        // SAFETY: see the impl.
        unsafe {
            source
                .byte_add(OFFSETS.prev_next)
                .cast::<Slot>()
                .write(slot)
        };
    }
}

/// The list, for as long as this thread holds `audio_sources_mutex`.
#[derive(Debug)]
pub struct AudioSources(RawLinks);

impl AudioSources {
    /// Takes `audio_sources_mutex` until the value is dropped.
    ///
    /// # Safety
    /// The core is live and outlives the value.
    #[must_use]
    pub unsafe fn lock() -> Self {
        // SAFETY: the live core. A source leaves the list, under this mutex,
        // before it is freed, so every source on it is live.
        unsafe {
            obs_source_audio_list_lock();
            Self(RawLinks::unguarded())
        }
    }

    /// The first source, `None` for an empty list. It stays alive for as long
    /// as this value lives.
    #[must_use]
    pub fn first(&self) -> Option<Source> {
        self.0.read(self.0.head())
    }

    /// The source after `source`, `None` for the last one.
    ///
    /// # Safety
    /// `source` came from this value ([`Self::first`], `next`).
    #[must_use]
    pub unsafe fn next(&self, source: Source) -> Option<Source> {
        self.0.read(self.0.next_slot(source))
    }

    /// Puts a source at the front.
    ///
    /// # Safety
    /// `source` is a live source that is on no list, and it is taken off this
    /// one ([`Self::unlink`]) before it is freed.
    pub unsafe fn link_front(&mut self, source: Source) {
        source_audio_list::link_front(&mut self.0, source);
    }

    /// Takes a source off the list, if it is on it.
    ///
    /// # Safety
    /// `source` is a live source. It is not taken off a second time: it keeps
    /// its own links.
    pub unsafe fn unlink(&mut self, source: Source) {
        source_audio_list::unlink(&mut self.0, source);
    }
}

impl Drop for AudioSources {
    fn drop(&mut self) {
        // SAFETY: the mutex `lock` took on this thread.
        unsafe { obs_source_audio_list_unlock() };
    }
}
