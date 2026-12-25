//! The packets a stream still has to decode.

use std::collections::VecDeque;

/// A first-in, first-out queue that owns what is in it.
///
/// It takes the place of the C's `struct deque packets` in
/// `struct mp_decode`, so it has that struct's size, and all zeros are a valid
/// empty queue (the media code clears `struct mp_decode` with `memset`). C
/// code never looks inside it.
#[repr(C)]
#[derive(Debug)]
pub struct Queue<T> {
    #[allow(
        clippy::box_collection,
        reason = "a NULL-able pointer: zeroed memory is a valid empty queue"
    )]
    items: Option<Box<VecDeque<T>>>,
    /// The rest of `struct deque`: `size`, `start_pos`, `end_pos`, `capacity`.
    _deque: [usize; 4],
}

impl<T> Default for Queue<T> {
    fn default() -> Self {
        Self {
            items: None,
            _deque: [0; 4],
        }
    }
}

impl<T> Queue<T> {
    pub fn is_empty(&self) -> bool {
        self.items.as_ref().is_none_or(|items| items.is_empty())
    }

    pub fn push(&mut self, item: T) {
        self.items.get_or_insert_default().push_back(item);
    }

    pub fn pop(&mut self) -> Option<T> {
        self.items.as_mut()?.pop_front()
    }
}
