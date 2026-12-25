//! The thread that writes the recording file.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;
use std::thread::JoinHandle;

use crate::host::{File, Host, Log};
use crate::queue::{Batch, LIMIT, Queue};

/// The running writer. Dropping it writes what is queued and closes the file.
pub struct Writer {
    queue: Arc<Queue>,
    thread: Option<JoinHandle<()>>,
}

impl Writer {
    /// Start writing to `file`. `None` when the thread cannot start; the file
    /// is closed then.
    pub fn start<H: Host>(host: &H, file: H::File, name: Vec<u8>) -> Option<Self> {
        let queue = Arc::new(Queue::new(LIMIT));
        let log = host.log();
        let shared = Arc::clone(&queue);
        let body = move || {
            // The file is closed in there, also by a panic.
            let result = catch_unwind(AssertUnwindSafe(|| {
                write_file(&shared, file, &name, log.as_ref())
            }));
            match result {
                Ok(true) => {}
                Ok(false) => shared.fail(),
                Err(_) => shared.fail_after_panic(),
            }
        };
        let thread = host.spawn(Box::new(body)).ok()?;
        Some(Self {
            queue,
            thread: Some(thread),
        })
    }

    #[must_use]
    pub fn queue(&self) -> &Arc<Queue> {
        &self.queue
    }

    /// Write what is queued and close the file.
    pub fn finish(&mut self) {
        if let Some(thread) = self.thread.take() {
            self.queue.shut_down();
            // The body catches its panics.
            let _ = thread.join();
        }
    }
}

impl Drop for Writer {
    fn drop(&mut self) {
        self.finish();
    }
}

/// The thread's body. False when the file could not be written.
fn write_file(queue: &Queue, mut file: impl File, name: &[u8], log: &dyn Log) -> bool {
    let Some(mut batch) = Batch::new() else {
        log.error(b"Error allocating memory for output\n");
        return false;
    };
    let mut position = 0;
    while queue.next(&mut batch) {
        if batch.offset() != position {
            file.seek(batch.offset());
        }
        if let Err(reason) = file.write(batch.data()) {
            log.error(&[b"Error writing to '", name, b"', ", &reason, b"\n"].concat());
            return false;
        }
        batch.clear();
        position = batch.offset();
    }
    true
}
