//! One pipe message from the reads it took: the part of the server with no
//! host code.
//!
//! A message-mode pipe read returns at most [`READ_SIZE`] bytes; the rest of
//! a longer message comes with the next reads (Windows reports
//! `ERROR_MORE_DATA` until the last one). The assembler appends each read
//! and hands out the message when its last read arrives.

/// The read size, `IPC_PIPE_BUF_SIZE` in the C.
pub const READ_SIZE: usize = 1024;

/// The longest message handed to the callback. The graphics hook's log
/// lines are at most 1024 bytes with their NUL; a longer message is dropped
/// whole and the server goes on with the next one.
pub const MAX_MESSAGE_SIZE: usize = 64 * 1024;

/// What one read did to the message being assembled.
#[derive(Debug, PartialEq, Eq)]
pub enum Step<'a> {
    /// More reads of the same message follow.
    Pending,
    /// The message was over [`MAX_MESSAGE_SIZE`]; it was dropped.
    Dropped,
    /// The finished message, followed in memory by one NUL that the slice
    /// does not include (see [`MessageAssembler::push`]).
    Message(&'a mut [u8]),
}

/// Collects the reads of one message at a time.
#[derive(Debug, Default)]
pub struct MessageAssembler {
    /// The message so far; while a finished message is handed out, it also
    /// holds the NUL after it.
    buffer: Vec<u8>,
    /// The message passed [`MAX_MESSAGE_SIZE`]: its remaining reads are
    /// skipped and it is dropped at its last read.
    oversized: bool,
    /// The buffer holds a message already handed out (and its NUL); the
    /// next read starts a new one.
    handed_out: bool,
}

impl MessageAssembler {
    /// An empty assembler.
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds the bytes of one read. `last` is false when the read ended
    /// with more of the same message to come (`ERROR_MORE_DATA`).
    ///
    /// For the last read of a message within the limit, returns the
    /// message. Its slice is valid until the next call, and the byte right
    /// after it is a NUL, so `slice.as_mut_ptr()` is a C string even when
    /// the sender left out its terminator.
    pub fn push(&mut self, bytes: &[u8], last: bool) -> Step<'_> {
        if self.handed_out {
            self.buffer.clear();
            self.handed_out = false;
        }
        if !self.oversized {
            if self.buffer.len() + bytes.len() > MAX_MESSAGE_SIZE {
                self.oversized = true;
                self.buffer = Vec::new();
            } else {
                self.buffer.extend_from_slice(bytes);
            }
        }
        if !last {
            return Step::Pending;
        }
        if self.oversized {
            self.oversized = false;
            return Step::Dropped;
        }
        let len = self.buffer.len();
        self.buffer.push(0);
        self.handed_out = true;
        Step::Message(&mut self.buffer[..len])
    }
}
