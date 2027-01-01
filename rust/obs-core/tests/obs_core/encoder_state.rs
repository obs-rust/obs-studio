//! The owner of an encoder's state flags (`obs_core::ffi::encoder_state`, #7706) on
//! a C encoder: each side reads what the other stored. What its users do with them
//! is compared with the original C in `obs-output` and `obs-encoder`.

use std::ffi::c_void;
use std::ptr::NonNull;

use obs_core::ffi::encoder_state::EncoderState;

unsafe extern "C" {
    fn oracle_encoder_state_new(flags: *const bool) -> *mut c_void;
    fn oracle_encoder_state_read(encoder: *const c_void, flags: *mut bool);
    fn oracle_encoder_state_delete(encoder: *mut c_void);
}

struct Encoder(NonNull<c_void>);

impl Encoder {
    /// Its `active`, `paused` and `initialized`.
    fn new(flags: [bool; 3]) -> Self {
        // SAFETY: C reads the three flags; the allocation is freed in drop.
        Self(NonNull::new(unsafe { oracle_encoder_state_new(flags.as_ptr()) }).unwrap())
    }
    fn own(&self) -> EncoderState {
        // SAFETY: a live encoder.
        unsafe { EncoderState::of(self.0) }
    }
    /// The three flags as C reads them.
    fn flags(&self) -> [bool; 3] {
        let mut flags = [false; 3];
        // SAFETY: a live encoder, and room for three flags.
        unsafe { oracle_encoder_state_read(self.0.as_ptr(), flags.as_mut_ptr()) };
        flags
    }
}

impl Drop for Encoder {
    fn drop(&mut self) {
        // SAFETY: a live test encoder, freed once.
        unsafe { oracle_encoder_state_delete(self.0.as_ptr()) }
    }
}

/// Every combination of the three flags.
fn all() -> impl Iterator<Item = [bool; 3]> {
    (0..8_u8).map(|bits| [bits & 1 != 0, bits & 2 != 0, bits & 4 != 0])
}

#[test]
fn the_flags_that_c_stored_are_read() {
    for flags in all() {
        let encoder = Encoder::new(flags);
        let own = encoder.own();
        assert_eq!([own.active(), own.paused(), own.initialized()], flags);
    }
}

#[test]
fn each_setter_changes_its_own_flag_only() {
    let setters = [
        EncoderState::set_active,
        EncoderState::set_paused,
        EncoderState::set_initialized,
    ];
    for flags in all() {
        for (index, set) in setters.iter().enumerate() {
            for value in [false, true] {
                let encoder = Encoder::new(flags);
                set(&encoder.own(), value);
                let mut expected = flags;
                expected[index] = value;
                assert_eq!(encoder.flags(), expected);
            }
        }
    }
}
