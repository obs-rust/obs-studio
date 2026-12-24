//! The reference counts of every libobs object (#7689): sources, scenes
//! (through their source), outputs, encoders, services, canvases and the
//! generic `obs_object_t`. One rule for all of them.
//!
//! Both counts are biased by one: 0 is one owner, and the step from 0 to -1
//! is the last one. The object owns one weak reference to its own control
//! block and gives it back after the destroy, because a lookup by name relies
//! on the block being alive while the object is still listed.
//!
//! The counts stay in `struct obs_weak_ref`, as atomics in place: C tests
//! write them on live objects, so a copy in Rust would go stale.
use core::mem::{align_of, offset_of, size_of};
use obs_util::ffi::tsan;
use obs_util::platform::{CLong, CLongAtomic};
use std::sync::atomic::Ordering::SeqCst;

/// One `SeqCst` step on a count, told to ThreadSanitizer as the
/// acquire-release that the C `os_atomic_*` on the same count gave it
/// (#5874). The tsan pass does not instrument Rust (#3507): without this, the
/// last release's destroy races every earlier owner's accesses.
fn counted<R>(count: &CLongAtomic, op: impl FnOnce(&CLongAtomic) -> R) -> R {
    tsan::release(count);
    let result = op(count);
    tsan::acquire(count);
    result
}

/// `struct obs_weak_ref`.
#[repr(C)]
pub struct Counts {
    refs: CLongAtomic,
    weak_refs: CLongAtomic,
}

impl Counts {
    /// Size and alignment, then the offsets of the strong and the weak count,
    /// for the layout test.
    pub const LAYOUT: [usize; 4] = [
        size_of::<Self>(),
        align_of::<Self>(),
        offset_of!(Self, refs),
        offset_of!(Self, weak_refs),
    ];

    pub const fn new(refs: CLong, weak_refs: CLong) -> Self {
        Self {
            refs: CLongAtomic::new(refs),
            weak_refs: CLongAtomic::new(weak_refs),
        }
    }

    /// Both counts as stored, strong first.
    pub fn load(&self) -> (CLong, CLong) {
        (self.refs.load(SeqCst), self.weak_refs.load(SeqCst))
    }

    /// One more strong reference for a caller that already holds one.
    pub fn addref(&self) {
        counted(&self.refs, |refs| refs.fetch_add(1, SeqCst));
    }

    /// A new strong reference, unless the last one is gone.
    pub fn try_upgrade(&self) -> bool {
        counted(&self.refs, |refs| {
            refs.try_update(SeqCst, SeqCst, |owners| {
                (owners >= 0).then(|| owners.wrapping_add(1))
            })
            .is_ok()
        })
    }

    /// Give back a strong reference: true for the last one, whose caller must
    /// destroy the object.
    pub fn release(&self) -> bool {
        counted(&self.refs, |refs| refs.fetch_sub(1, SeqCst)) == 0
    }

    /// One more weak reference.
    pub fn weak_addref(&self) {
        counted(&self.weak_refs, |refs| refs.fetch_add(1, SeqCst));
    }

    /// Give back a weak reference: true for the last one, whose caller must
    /// free the block.
    pub fn weak_release(&self) -> bool {
        counted(&self.weak_refs, |refs| refs.fetch_sub(1, SeqCst)) == 0
    }

    /// Whether the last strong reference is gone.
    pub fn expired(&self) -> bool {
        self.refs.load(SeqCst) < 0
    }
}

/// Whether the object a block names is `object`. Neither is read, so both may
/// be gone; NULL is no object.
pub fn references(named: Option<usize>, object: usize) -> bool {
    object != 0 && named == Some(object)
}

/// What a release does when the core is shut down.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CoreCheck {
    /// Nothing special (outputs, encoders).
    None,
    /// Warn and leave the object alone; a NULL object is silent (sources,
    /// canvases).
    AfterNull,
    /// As `AfterNull`, but a NULL object warns too (`obs_object_release()`).
    BeforeNull,
}

/// One object handle, and the steps around its counts.
pub trait Object {
    type Control: Copy;
    fn is_null(&self) -> bool;
    fn core_alive(&mut self) -> bool;
    fn warn_shutdown(&mut self);
    /// The object's block, which every live object has.
    fn control(&mut self) -> Option<Self::Control>;
    fn counts(&self, control: Self::Control) -> &Counts;
    /// Destroy the object, which may free it. The block outlives this.
    fn destroy(&mut self);
    /// Free the block.
    fn free(&mut self, control: Self::Control);
}

/// Give back one strong reference. The last one destroys the object and then
/// gives back the object's own weak reference.
pub fn release<O: Object>(object: &mut O, check: CoreCheck) {
    match check {
        CoreCheck::BeforeNull if !object.core_alive() => return object.warn_shutdown(),
        _ if object.is_null() => return,
        CoreCheck::AfterNull if !object.core_alive() => return object.warn_shutdown(),
        _ => {}
    }
    // Read before the destroy, which may free the object.
    let Some(control) = object.control() else {
        return;
    };
    if object.counts(control).release() {
        object.destroy();
        if object.counts(control).weak_release() {
            object.free(control);
        }
    }
}
