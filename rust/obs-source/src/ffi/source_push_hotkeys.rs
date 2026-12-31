//! The source remains opaque. The queue goes through its owner in obs-core;
//! the clock and the user flag use their live C adapters.
use crate::push_hotkeys::{self, Host, Kind};
use core::ffi::c_void;
use core::ptr::NonNull;
use obs_core::ffi::source_audio_actions::{Action, ActionKind, AudioActions};

struct Source {
    source: *mut c_void,
    /// The queue, while the core holds its mutex.
    actions: Option<AudioActions>,
    clock: unsafe extern "C" fn() -> u64,
    store: unsafe extern "C" fn(*mut c_void, bool, bool),
}
impl Host for Source {
    fn clock(&mut self) -> u64 {
        // SAFETY: registration supplies the live libobs monotonic clock.
        unsafe { (self.clock)() }
    }
    fn lock(&mut self) {
        // SAFETY: dispatch's caller supplies a live source for this entire
        // event, and the core locks once.
        self.actions =
            NonNull::new(self.source).map(|source| unsafe { AudioActions::lock(source) });
    }
    fn append(&mut self, timestamp: u64, kind: Kind, pressed: bool) {
        let kind = match kind {
            Kind::Talk => ActionKind::PushToTalk(pressed),
            Kind::Mute => ActionKind::PushToMute(pressed),
        };
        if let Some(actions) = &self.actions {
            actions.push(Action { timestamp, kind });
        }
    }
    fn unlock(&mut self) {
        self.actions = None;
    }
    fn store(&mut self, kind: Kind, pressed: bool) {
        // SAFETY: the source is live and the core has released the queue mutex.
        unsafe { (self.store)(self.source, kind == Kind::Talk, pressed) }
    }
}
/// # Safety
/// `source` must be a live registered hotkey's source, under the C callback contract.
/// Callbacks must be the live C source adapters and clock for this event.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_source_push_hotkey_dispatch(
    source: *mut c_void,
    talk: bool,
    pressed: bool,
    clock: unsafe extern "C" fn() -> u64,
    store: unsafe extern "C" fn(*mut c_void, bool, bool),
) {
    push_hotkeys::event(
        &mut Source {
            source,
            clock,
            actions: None,
            store,
        },
        if talk { Kind::Talk } else { Kind::Mute },
        pressed,
    );
}
