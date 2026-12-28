//! `oracle_*` build of the extracted `libobs/obs-add-ready-encoder-group.c.h`
//! (oracle/add_ready_encoder_group.c) and the real-named field adapters of
//! `libobs/obs-add-ready-encoder-group-fields.c.h` over one recording
//! fixture core (#7390).
//!
//! A case arms a fresh fixture: a ready list of pool handles (`0..4`) and
//! NULL entries ([`NONE`]) with an allocation of `capacity` slots, and an
//! encoder with or without a weak control holding `weak_refs`. The C
//! original and a candidate run on it through the real
//! `obs_encoder_get_weak_encoder()` export. The trace records each core
//! read (`o`), the lock (`L`) and unlock (`U`), each followed by the weak
//! state it sees (`w` taken once, `n` not yet, `?` otherwise; nothing
//! without a control) and the list length as a letter (`a` for empty). The
//! list left names each entry (`W` the encoder's control, `-` NULL).
//!
//! One fixture is armed at a time per thread; the probe runs both sides in
//! turn on it.

use core::ffi::c_char;

/// Most entries a case lists (`AR_LIST`).
pub const LIST: usize = 16;
/// List code for a NULL entry.
pub const NONE: u8 = 0xff;

/// One run's starting state, mirroring `struct ar_case`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ArCase {
    /// Each entry's pool code (`NONE` = NULL).
    pub list: [u8; LIST],
    /// Entries listed, clamped to [`LIST`].
    pub count: u8,
    /// Slots allocated, at least `count`; equal means the append grows it.
    pub capacity: u8,
    /// The encoder has a weak control.
    pub control: bool,
    /// The control's weak count before the call.
    pub weak_refs: i32,
}

/// One run's outcome, mirroring `struct ar_result`.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ArResult {
    /// NUL-terminated trace.
    pub trace: [c_char; 48],
    /// NUL-terminated names of the entries left.
    pub list: [c_char; LIST + 2],
    /// The control's weak count after the call minus before.
    pub weak_delta: i32,
    /// The list's allocation grew.
    pub grown: bool,
    /// Nothing but the list and the weak count changed, and no lock is held.
    pub untouched: bool,
}

impl Default for ArResult {
    fn default() -> Self {
        Self {
            trace: [0; 48],
            list: [0; LIST + 2],
            weak_delta: 0,
            grown: false,
            untouched: false,
        }
    }
}

/// A candidate `add_ready_encoder_group(encoder)`.
pub type AddFn = unsafe extern "C" fn(encoder: *mut core::ffi::c_void);

unsafe extern "C" {
    /// Runs the original and `candidate` on `case`; 0 when they match, else
    /// 1 trace, 2 list, 4 weak count, 8 stray write or held lock, 16 growth.
    pub fn oracle_add_ready_encoder_group_probe(candidate: AddFn, case: *const ArCase) -> u32;
    /// Runs the original `add_ready_encoder_group()` on `case`.
    pub fn oracle_add_ready_encoder_group_original(case: *const ArCase, out: *mut ArResult);
    /// The adapters reach the fixture's real fields.
    pub fn oracle_add_ready_encoder_group_adapters() -> bool;
}
