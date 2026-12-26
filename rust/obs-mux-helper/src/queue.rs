//! The queue between FFmpeg and the thread that writes the file.
//!
//! FFmpeg writes at most 64 KiB at a time and goes back to earlier positions
//! to fill in sizes and indexes. A slow disk must not stop it, so its writes
//! wait here, and [`Batch`] joins those that follow each other in the file.

use std::collections::VecDeque;
use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};

use crate::tsan;

/// The most data that waits for the disk. A write that does not fit blocks.
pub const LIMIT: usize = 256 * 1024 * 1024;
/// The most a [`Batch`] writes at once.
pub const CHUNK: usize = 1024 * 1024;
/// A smaller batch waits for more data, except at the end and in a
/// [`Queue::sync`].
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
    /// [`Queue::sync`] waits.
    sync: bool,
    failed: bool,
    panicked: bool,
}

/// What the writer does next.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    /// Write the batch.
    Write,
    /// Everything is written: flush the file and call [`Queue::synced`].
    Sync,
    /// The recording ended and nothing is left.
    End,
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
        let mut state = self.state();
        while !state.failed
            && !state.bytes.is_empty()
            && state.bytes.len() + data.len() > self.limit
        {
            state = self
                .space
                .wait(state)
                .unwrap_or_else(PoisonError::into_inner);
        }
        if state.failed {
            return false;
        }
        if !data.is_empty() {
            tsan::acquire(self);
            let offset = state.position;
            state.bytes.extend(data);
            state.writes.push_back(Write {
                offset,
                len: data.len(),
            });
            state.position += data.len() as u64;
            tsan::release(self);
            self.data.notify_one();
        }
        true
    }

    /// FFmpeg's seek callback: the new position, or `None` for what a file
    /// that is still being written cannot answer.
    pub fn seek(&self, offset: i64, whence: i32) -> Option<i64> {
        let mut state = self.state();
        if state.failed {
            return None;
        }
        let base = match whence & !SEEK_FORCE {
            SEEK_SET => 0,
            SEEK_CUR => i64::try_from(state.position).ok()?,
            _ => return None,
        };
        let position = base.checked_add(offset)?;
        state.position = u64::try_from(position).ok()?;
        Some(position)
    }

    /// Wait until everything queued is in the file, for a muxer that is about
    /// to read the file. False once the writer failed.
    pub fn sync(&self) -> bool {
        let mut state = self.state();
        state.sync = true;
        self.data.notify_one();
        while state.sync && !state.failed {
            state = self
                .space
                .wait(state)
                .unwrap_or_else(PoisonError::into_inner);
        }
        !state.failed
    }

    /// The writer did [`Step::Sync`].
    pub fn synced(&self) {
        self.state().sync = false;
        self.space.notify_all();
    }

    /// The writer takes what is left and ends.
    pub fn shut_down(&self) {
        self.state().shutdown = true;
        self.data.notify_one();
    }

    /// The writer ended early: every later write and seek fails.
    pub fn fail(&self) {
        self.state().failed = true;
        self.space.notify_all();
    }

    /// As [`Self::fail`], after a panic.
    pub fn fail_after_panic(&self) {
        self.state().panicked = true;
        self.fail();
    }

    #[must_use]
    pub fn panicked(&self) -> bool {
        self.state().panicked
    }

    /// Wait for enough data to write, and move it to `batch`.
    pub fn next(&self, batch: &mut Batch) -> Step {
        let mut state = self.state();
        loop {
            tsan::acquire(self);
            let full = batch.fill(&mut state);
            tsan::release(self);
            self.space.notify_one();
            if full || batch.data.len() >= MIN_WRITE {
                return Step::Write;
            }
            if state.sync || state.shutdown {
                return if !batch.data.is_empty() {
                    Step::Write
                } else if state.sync {
                    Step::Sync
                } else {
                    Step::End
                };
            }
            state = self
                .data
                .wait(state)
                .unwrap_or_else(PoisonError::into_inner);
        }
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
