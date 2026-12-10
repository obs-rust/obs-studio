//! Safe core of `libobs/obs-core-data-init.c.h`: `obs_init_data()` (#6539).
//!
//! [`init_data`]: the displays and draw-callbacks mutexes set to their init
//! value (so a later `obs_free_data()` can destroy them even when their
//! recursive init was never reached), then the eight data mutexes made
//! recursive in the original's order, stopping at the first that fails;
//! then empty source and canvas tables, a new private data object and the
//! data marked valid. The answer is the core's `valid` flag either way, as
//! in the original: a failure returns whatever it already held.
//!
//! [`Host`] is the seam: every method is one step of the original, in the
//! order the original took it.

#![deny(
    clippy::arithmetic_side_effects,
    clippy::as_conversions,
    clippy::indexing_slicing,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::todo,
    clippy::unimplemented,
    clippy::unreachable
)]

/// One of the core's data mutexes; the discriminant is the adapter's index.
#[repr(u32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DataMutex {
    Sources = 0,
    AudioSources = 1,
    Displays = 2,
    Outputs = 3,
    Encoders = 4,
    Services = 5,
    DrawCallbacks = 6,
    Canvases = 7,
}

impl DataMutex {
    /// The order the original makes them recursive in.
    pub const ORDER: [DataMutex; 8] = [
        DataMutex::Sources,
        DataMutex::AudioSources,
        DataMutex::Displays,
        DataMutex::Outputs,
        DataMutex::Encoders,
        DataMutex::Services,
        DataMutex::DrawCallbacks,
        DataMutex::Canvases,
    ];

    /// The adapter's index for this mutex.
    #[must_use]
    pub const fn index(self) -> u32 {
        self as u32
    }
}

/// The core whose data is initialized: one method per step of the original.
pub trait Host {
    /// `pthread_mutex_init_value()` of `displays_mutex`, then of
    /// `draw_callbacks_mutex`.
    fn init_mutex_values(&mut self);
    /// `pthread_mutex_init_recursive(mutex) == 0`.
    fn init_mutex(&mut self, mutex: DataMutex) -> bool;
    /// `sources`, `public_sources`, `canvases` and `named_canvases` set to
    /// NULL, `private_data = obs_data_create()`, then `valid = true`.
    fn init_tables(&mut self);
    /// The core's `valid` flag.
    fn valid(&mut self) -> bool;
}

/// `obs_init_data()`: the core's `valid` flag once every data mutex exists
/// and the tables are set up, or as it was when a mutex failed.
pub fn init_data<H: Host>(host: &mut H) -> bool {
    // RED stub (#6539): no step taken yet.
    let _ = host;
    false
}
