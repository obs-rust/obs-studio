//! The gate between `obs_source_output_audio()` and the core's audio output
//! (#7877).
//!
//! A packet reads the core's audio output (its format, planes, block size
//! and channels) from the source's own thread, with no lock and no
//! reference. `obs_reset_audio2()` refused only while something received
//! the mix, so a reset with sources still sending closed and freed the
//! output under a packet: a use after free, or a NULL read once the audio
//! was closed.
//!
//! A packet enters the gate before it reads the output and leaves when it is
//! done. `stop_audio()` and `obs_free_audio()` close the gate and wait for the
//! packets inside before they close the output; a successful
//! `obs_init_audio()` opens it again. A packet that finds the gate closed is
//! dropped: there is no output to put it in.
//!
//! Nothing waits on the packet side, so the audio path never blocks on it. A
//! closing thread waits only for packets already inside, and new ones turn
//! back at once, so a source that sends without pause cannot hold a reset up.
//! The enter and the close are each a sequentially consistent store then a
//! load (a Dekker pair): either the packet sees the gate closed, or the
//! closing thread sees the packet.
use core::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use core::time::Duration;
use obs_util::ffi::tsan;

/// How long a closing thread sleeps between looks at the packets inside.
const POLL: Duration = Duration::from_millis(1);

/// The packets inside and whether the output may be read.
pub struct OutputGate {
    users: AtomicUsize,
    open: AtomicBool,
}

/// The core's one gate.
pub static SOURCE_OUTPUT: OutputGate = OutputGate::new();

/// A packet inside the gate; it leaves when this is dropped.
#[must_use]
pub struct Entered<'a>(&'a OutputGate);

impl Drop for Entered<'_> {
    fn drop(&mut self) {
        tsan::release(&self.0.users);
        self.0.users.fetch_sub(1, Ordering::SeqCst);
    }
}

impl OutputGate {
    /// A closed gate: there is no output before the first `obs_init_audio()`.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            users: AtomicUsize::new(0),
            open: AtomicBool::new(false),
        }
    }

    /// Enter to read the output, or `None` while there is none.
    pub fn enter(&self) -> Option<Entered<'_>> {
        self.users.fetch_add(1, Ordering::SeqCst);
        if self.open.load(Ordering::SeqCst) {
            tsan::acquire(&self.open);
            return Some(Entered(self));
        }
        self.users.fetch_sub(1, Ordering::SeqCst);
        None
    }

    /// The output is open: packets may enter.
    pub fn open(&self) {
        tsan::release(&self.open);
        self.open.store(true, Ordering::SeqCst);
    }

    /// Keep new packets out, then wait until the ones inside have left.
    pub fn close(&self) {
        self.open.store(false, Ordering::SeqCst);
        while self.users.load(Ordering::SeqCst) != 0 {
            std::thread::sleep(POLL);
        }
        tsan::acquire(&self.users);
    }

    /// Whether packets may enter now.
    #[must_use]
    pub fn is_open(&self) -> bool {
        self.open.load(Ordering::SeqCst)
    }

    /// The packets inside now.
    #[must_use]
    pub fn inside(&self) -> usize {
        self.users.load(Ordering::SeqCst)
    }
}

impl Default for OutputGate {
    fn default() -> Self {
        Self::new()
    }
}
