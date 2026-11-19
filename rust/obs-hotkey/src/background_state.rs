//! Query orchestration over the existing C-owned hotkey mutex and core.
use std::cell::Cell;

pub const NATIVE: i32 = 0;

pub trait Backend {
    fn lock(&mut self) -> bool;
    fn state(&mut self) -> i32;
    fn flags(&mut self) -> u32;
    fn unlock(&mut self);
}

pub fn query(_backend: &mut impl Backend, _flags: Option<&Cell<u32>>) -> i32 {
    todo!("port background state query")
}
