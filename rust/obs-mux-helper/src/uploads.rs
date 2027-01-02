//! The uploads of an HLS stream (#8322). FFmpeg writes each segment and each
//! playlist to memory, and the helper sends it with one request and waits for
//! the server's answer. So a playlist is only sent once its segments are
//! complete, and the end of the stream is known to have arrived or not.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use crate::host::Log;

/// How long the helper waits for the server.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    /// For one file.
    pub each: Duration,
    /// For everything that is left when OBS has sent its last packet.
    pub end: Duration,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            each: Duration::from_secs(15),
            end: Duration::from_secs(15),
        }
    }
}

#[derive(Default)]
struct State {
    /// The stream is ending, and must have ended by then.
    deadline: Option<Instant>,
    /// The last upload failed, and that is reported.
    failing: bool,
    /// An upload failed after the stream's last packet.
    lost_end: bool,
}

/// One stream's uploads: how long each may take, and what became of them.
pub struct Uploads {
    log: Arc<dyn Log>,
    limits: Limits,
    state: Mutex<State>,
}

impl Uploads {
    #[must_use]
    pub fn new(log: Arc<dyn Log>, limits: Limits) -> Self {
        Self {
            log,
            limits,
            state: Mutex::default(),
        }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// OBS has sent its last packet. What is left shares one limit.
    pub fn end(&self) {
        self.state().deadline = Some(Instant::now() + self.limits.end);
    }

    /// Send one file. `send` gets the time it may take, and returns why it
    /// failed. A lost file does not end the stream: the next ones may arrive.
    pub fn put(&self, send: impl FnOnce(Duration) -> Result<(), Vec<u8>>) {
        let deadline = self.state().deadline;
        let limit = deadline.map_or(self.limits.each, |deadline| {
            let left = deadline.saturating_duration_since(Instant::now());
            left.min(self.limits.each)
        });
        // curl takes whole milliseconds, and 0 as no limit.
        let sent = if limit < Duration::from_millis(1) {
            Err(b"no time left".to_vec())
        } else {
            catch_unwind(AssertUnwindSafe(|| send(limit)))
                .unwrap_or_else(|_| Err(b"internal error in the muxer".to_vec()))
        };
        let mut state = self.state();
        let Err(reason) = sent else {
            state.failing = false;
            return;
        };
        // One message for a series: OBS reads them only when the helper ends.
        let reported = core::mem::replace(&mut state.failing, true);
        let first_at_end = deadline.is_some() && !core::mem::replace(&mut state.lost_end, true);
        drop(state);
        // Without the address, which has the stream key in it.
        if first_at_end {
            let message: [&[u8]; 3] = [b"Couldn't upload the end of the stream: ", &reason, b"\n"];
            self.log.error(&message.concat());
        } else if !reported {
            let message: [&[u8]; 3] = [b"Couldn't upload a part of the stream: ", &reason, b"\n"];
            self.log.error(&message.concat());
        }
    }

    /// Whether every file since [`Self::end`] arrived.
    #[must_use]
    pub fn end_arrived(&self) -> bool {
        !self.state().lost_end
    }
}
