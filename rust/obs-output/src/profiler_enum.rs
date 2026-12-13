//! `obs_encoder_profiler_enum()` and `obs_output_profiler_enum()`
//! (`libobs/obs-encoder-profiler-enum.c.h` and
//! `libobs/obs-output-profiler-enum.c.h`, #6655): the source profiler's walk
//! of the encoder list (#6046) and of the output list (#6057).
//!
//! Under the list's mutex (`encoders_mutex` / `outputs_mutex`) the list is
//! walked from its head (`first_encoder` / `first_output`) along each
//! entry's `context.next`, without a reference. For each entry its owner is
//! read, then one info is filled: the profiler serial, the context name, the
//! owner's `mod_name` (none without an owner, and the owner is then not
//! read), the kind bit (an encoder whose type is `OBS_ENCODER_VIDEO`, an
//! output with `OBS_OUTPUT_ENCODED` in its flags), the time and call totals
//! as loaded, and the slowest call exchanged with 0, so each read puts it
//! back to 0. The callback gets the info still under the mutex; then the
//! next entry is read. The mutex is released after the last entry.
//!
//! Every read goes through [`ProfilerList`], so the lists, the mutexes, the
//! owners and the atomic counters stay in C.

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

/// `OBS_ENCODER_VIDEO` (`enum obs_encoder_type`), as the encoder's type word.
pub const OBS_ENCODER_VIDEO: u32 = 1;
/// `OBS_OUTPUT_ENCODED` (`obs-output.h`).
pub const OBS_OUTPUT_ENCODED: u32 = 1 << 2;

/// Which list is walked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum List {
    /// The encoder list: the kind bit is a video encoder.
    Encoders,
    /// The output list: the kind bit is an encoded output.
    Outputs,
}

impl List {
    /// The info's kind bit from the entry's kind word: an encoder's
    /// `info.type`, an output's `info.flags`.
    #[must_use]
    pub const fn kind(self, word: u32) -> bool {
        match self {
            Self::Encoders => word == OBS_ENCODER_VIDEO,
            Self::Outputs => word & OBS_OUTPUT_ENCODED != 0,
        }
    }
}

/// One `struct obs_encoder_profiler_info` or `struct obs_output_profiler_info`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Info<T> {
    /// `profiler_serial`.
    pub serial: u64,
    /// `context.name`.
    pub name: T,
    /// The owner's `mod_name`; `None` without an owner.
    pub plugin: Option<T>,
    /// `video` for an encoder, `encoded` for an output.
    pub kind: bool,
    /// The time total, as loaded.
    pub ns: u32,
    /// The call total, as loaded.
    pub calls: u32,
    /// The slowest call, exchanged with 0.
    pub max_ns: u32,
}

/// One list as the walk sees it.
pub trait ProfilerList {
    /// A listed encoder or output, by identity.
    type Entry: Copy;
    /// An owning module, by identity.
    type Owner: Copy;
    /// A borrowed string (the name or a `mod_name`), passed on as read.
    type Text: Copy;
    /// Locks the list's mutex.
    fn lock(&mut self);
    /// Unlocks it.
    fn unlock(&mut self);
    /// The list head, under the lock.
    fn first(&mut self) -> Option<Self::Entry>;
    /// `entry->context.next`, under the lock.
    fn next(&mut self, entry: Self::Entry) -> Option<Self::Entry>;
    /// `obs_context_owner(&entry->context)`.
    fn owner(&mut self, entry: Self::Entry) -> Option<Self::Owner>;
    /// `entry->profiler_serial`.
    fn serial(&mut self, entry: Self::Entry) -> u64;
    /// `entry->context.name`.
    fn name(&mut self, entry: Self::Entry) -> Self::Text;
    /// `owner->mod_name`.
    fn mod_name(&mut self, owner: Self::Owner) -> Self::Text;
    /// An encoder's `info.type` or an output's `info.flags`.
    fn kind_word(&mut self, entry: Self::Entry) -> u32;
    /// The time total, loaded.
    fn ns(&mut self, entry: Self::Entry) -> u32;
    /// The call total, loaded.
    fn calls(&mut self, entry: Self::Entry) -> u32;
    /// The slowest call, exchanged with 0.
    fn take_max_ns(&mut self, entry: Self::Entry) -> u32;
    /// The caller's callback with its param and the info, under the lock.
    fn report(&mut self, info: &Info<Self::Text>);
}

/// Walks the list, as `obs_encoder_profiler_enum()` (`List::Encoders`) or
/// `obs_output_profiler_enum()` (`List::Outputs`) did.
pub fn profiler_enum<L: ProfilerList>(entries: &mut L, list: List) {
    entries.lock();
    let mut entry = entries.first();
    while let Some(current) = entry {
        let owner = entries.owner(current);
        let serial = entries.serial(current);
        let name = entries.name(current);
        let plugin = owner.map(|owner| entries.mod_name(owner));
        let kind = list.kind(entries.kind_word(current));
        let ns = entries.ns(current);
        let calls = entries.calls(current);
        let max_ns = entries.take_max_ns(current);
        entries.report(&Info {
            serial,
            name,
            plugin,
            kind,
            ns,
            calls,
            max_ns,
        });
        entry = entries.next(current);
    }
    entries.unlock();
}
