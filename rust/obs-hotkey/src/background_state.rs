//! Query orchestration over the existing C-owned hotkey mutex and core.
use std::cell::Cell;

pub const NATIVE: i32 = 0;

pub trait Backend {
    fn lock(&mut self) -> bool;
    fn state(&mut self) -> i32;
    fn flags(&mut self) -> u32;
    fn unlock(&mut self);
}

pub fn query(backend: &mut impl Backend, flags: Option<&Cell<u32>>) -> i32 {
    if let Some(flags) = flags {
        flags.set(0);
    }
    if !backend.lock() {
        return NATIVE;
    }
    let state = backend.state();
    if let Some(flags) = flags {
        flags.set(backend.flags());
    }
    backend.unlock();
    state
}
