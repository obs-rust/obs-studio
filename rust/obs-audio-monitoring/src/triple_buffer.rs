//! Wait-free triple buffer for lock-free control-to-RT routing snapshot swaps.
//!
//! RED stub for #6353 — implementation follows in the GREEN commit.

/// Wait-free single-writer / single-reader triple buffer.
pub struct TripleBuffer<T> {
    initial: T,
}

impl<T: Clone> TripleBuffer<T> {
    #[must_use]
    pub fn new(initial: T) -> Self {
        Self { initial }
    }

    pub fn publish(&self, _value: T) {}

    #[must_use]
    pub fn read(&self) -> T {
        self.initial.clone()
    }
}
