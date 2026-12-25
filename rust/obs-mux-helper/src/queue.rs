//! The queue between FFmpeg and the thread that writes the file.
//!
//! FFmpeg writes at most 64 KiB at a time and goes back to earlier positions
//! to fill in sizes and indexes. A slow disk must not stop it, so its writes
//! wait here, and [`Batch`] joins those that follow each other in the file.

use std::collections::VecDeque;
use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};

/// The most data that waits for the disk. A write that does not fit blocks.
pub const LIMIT: usize = 256 * 1024 * 1024;
/// The most a [`Batch`] writes at once.
pub const CHUNK: usize = 1024 * 1024;
/// A smaller batch waits for more data, except at the end.
const MIN_WRITE: usize = 64 * 1024;

/// `SEEK_SET` and `SEEK_CUR` (the same on every supported OS), and FFmpeg's
/// `AVSEEK_FORCE`.
const SEEK_SET: i32 = 0;
const SEEK_CUR: i32 = 1;
const SEEK_FORCE: i32 = 0x20000;

/// One waiting write: `len` bytes of [`State::bytes`] for `offset`.
struct Write {
    offset: u64,
    len: usize,
}

#[derive(Default)]
struct State {
    bytes: VecDeque<u8>,
    writes: VecDeque<Write>,
    /// Where the next write goes.
    position: u64,
    shutdown: bool,
    failed: bool,
    panicked: bool,
}

/// See the module's documentation.
pub struct Queue {
    limit: usize,
    state: Mutex<State>,
    data: Condvar,
    space: Condvar,
}

impl Queue {
    /// At most `limit` bytes wait, unless one write alone is larger.
    #[must_use]
    pub fn new(limit: usize) -> Self {
        Self {
            limit,
            state: Mutex::default(),
            data: Condvar::new(),
            space: Condvar::new(),
        }
    }

    /// A panic elsewhere must not stop the file from being closed, and no
    /// update of [`State`] can be left half done by one.
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Queue `data` for the current position. False once the writer failed.
    /// Blocks while it does not fit.
    pub fn write(&self, data: &[u8]) -> bool {
        let _ = data;
        false
    }

    /// FFmpeg's seek callback: the new position, or `None` for what a file
    /// that is still being written cannot answer.
    pub fn seek(&self, offset: i64, whence: i32) -> Option<i64> {
        let _ = (offset, whence);
        None
    }

    /// The writer takes what is left and ends.
    pub fn shut_down(&self) {}

    /// The writer ended early: every later write and seek fails.
    pub fn fail(&self) {}

    /// As [`Self::fail`], after a panic.
    pub fn fail_after_panic(&self) {}

    #[must_use]
    pub fn panicked(&self) -> bool {
        false
    }

    /// Wait for enough data to write, and move it to `batch`. False when the
    /// recording ended and nothing is left.
    pub fn next(&self, batch: &mut Batch) -> bool {
        let _ = batch;
        false
    }
}

/// Data that belongs in one place of the file.
#[derive(Default)]
pub struct Batch {
    data: Vec<u8>,
    offset: u64,
}

impl Batch {
    /// Its room is reserved at once, so that no write allocates. `None` when
    /// there is no memory.
    #[must_use]
    pub fn new() -> Option<Self> {
        let mut data = Vec::new();
        data.try_reserve_exact(CHUNK).ok()?;
        Some(Self { data, offset: 0 })
    }

    #[must_use]
    pub fn offset(&self) -> u64 {
        self.offset
    }

    #[must_use]
    pub fn data(&self) -> &[u8] {
        &self.data
    }

    /// The data is written: go on after it.
    pub fn clear(&mut self) {
        self.offset += self.data.len() as u64;
        self.data.clear();
    }

    /// Take writes while they continue this batch and fit in it. True when
    /// one did not, so this batch has to be written first.
    fn fill(&mut self, state: &mut State) -> bool {
        while let Some(&Write { offset, len }) = state.writes.front() {
            let empty = self.data.is_empty();
            if offset != self.offset + self.data.len() as u64 {
                if !empty {
                    return true;
                }
                self.offset = offset;
            }
            if !empty && self.data.len() + len > CHUNK {
                return true;
            }
            let (front, back) = state.bytes.as_slices();
            let split = len.min(front.len());
            self.data.extend_from_slice(&front[..split]);
            self.data.extend_from_slice(&back[..len - split]);
            state.bytes.drain(..len);
            state.writes.pop_front();
        }
        false
    }
}
