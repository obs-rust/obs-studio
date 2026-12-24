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
use obs_util::platform::{CLong, CLongAtomic};

/// `struct obs_weak_ref`.
#[repr(C)]
pub struct Counts {
    refs: CLongAtomic,
    weak_refs: CLongAtomic,
}

impl Counts {
    pub const fn new(refs: CLong, weak_refs: CLong) -> Self {
        Self {
            refs: CLongAtomic::new(refs),
            weak_refs: CLongAtomic::new(weak_refs),
        }
    }

    /// Both counts as stored, strong first.
    pub fn load(&self) -> (CLong, CLong) {
        todo!("#7689")
    }

    /// One more strong reference for a caller that already holds one.
    pub fn addref(&self) {
        todo!("#7689")
    }

    /// A new strong reference, unless the last one is gone.
    pub fn try_upgrade(&self) -> bool {
        todo!("#7689")
    }

    /// Give back a strong reference: true for the last one, whose caller must
    /// destroy the object.
    pub fn release(&self) -> bool {
        todo!("#7689")
    }

    /// One more weak reference.
    pub fn weak_addref(&self) {
        todo!("#7689")
    }

    /// Give back a weak reference: true for the last one, whose caller must
    /// free the block.
    pub fn weak_release(&self) -> bool {
        todo!("#7689")
    }

    /// Whether the last strong reference is gone.
    pub fn expired(&self) -> bool {
        todo!("#7689")
    }
}

/// Whether the object a block names is `object`. Neither is read, so both may
/// be gone; NULL is no object.
pub fn references(_named: Option<usize>, _object: usize) -> bool {
    todo!("#7689")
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
pub fn release<O: Object>(_object: &mut O, _check: CoreCheck) {
    todo!("#7689")
}
