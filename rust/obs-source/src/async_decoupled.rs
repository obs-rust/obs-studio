//! Async source decoupling, preserving the enable-only audio reset sequence.

/// Operations on a live source. Audio operations run between lock and unlock.
pub trait Source {
    /// `audio_buf_mutex`, held.
    type Buffers<'a>: Buffers
    where
        Self: 'a;
    fn set_decoupled(&mut self, value: bool);
    /// Takes `audio_buf_mutex` until the value is dropped.
    fn lock_audio(&mut self) -> Self::Buffers<'_>;
}

/// What `audio_buf_mutex` guards.
pub trait Buffers {
    fn invalidate_timing(&mut self);
    fn reset_audio(&mut self, timestamp: u64);
}

/// Set the flag unconditionally; every enable invalidates and resets audio.
pub fn set<S: Source>(source: Option<&mut S>, decouple: bool, null_log: impl FnOnce()) {
    let Some(source) = source else {
        null_log();
        return;
    };
    source.set_decoupled(decouple);
    if decouple {
        let mut buffers = source.lock_audio();
        buffers.invalidate_timing();
        buffers.reset_audio(0);
    }
}
