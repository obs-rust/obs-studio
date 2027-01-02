//! The uploads of an HLS stream (#8322). FFmpeg writes each segment and each
//! playlist to memory, and the helper sends it with one request and waits for
//! the server's answer. So a playlist is only sent once its segments are
//! complete, and the end of the stream is known to have arrived or not.

use std::sync::Arc;
use std::time::Duration;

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

/// One stream's uploads: how long each may take, and what became of them.
pub struct Uploads;

impl Uploads {
    #[must_use]
    pub fn new(_log: Arc<dyn Log>, _limits: Limits) -> Self {
        Self
    }

    /// OBS has sent its last packet. What is left shares one limit.
    pub fn end(&self) {
        todo!("#8322")
    }

    /// Send one file. `send` gets the time it may take, and returns why it
    /// failed. A lost file does not end the stream: the next ones may arrive.
    pub fn put(&self, _send: impl FnOnce(Duration) -> Result<(), Vec<u8>>) {
        todo!("#8322")
    }

    /// Whether every file since [`Self::end`] arrived.
    #[must_use]
    pub fn end_arrived(&self) -> bool {
        todo!("#8322")
    }
}
