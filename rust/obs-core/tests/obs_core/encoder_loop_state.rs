//! The owner of what an encoder's encode thread keeps from frame to frame
//! (`obs_core::ffi::encoder_loop_state`, #7706) on a C encoder: each side reads what the
//! other stored. What its users do with it is compared with the original C in
//! `obs-output` and `obs-encoder`.

use std::ffi::c_void;
use std::ptr::NonNull;

use obs_core::ffi::encoder_loop_state::{EncoderLoopState, ReconfigureTimes};

/// `struct oracle_loop_state` of `oracle/encoder_loop_state.c`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct State {
    request: u64,
    handled: u64,
    counter: u32,
    failed: bool,
    requested: bool,
}

unsafe extern "C" {
    fn oracle_encoder_loop_state_new(state: *const State) -> *mut c_void;
    fn oracle_encoder_loop_state_read(encoder: *const c_void, state: *mut State);
    fn oracle_encoder_loop_state_delete(encoder: *mut c_void);
}

struct Encoder(NonNull<c_void>);

impl Encoder {
    fn new(state: State) -> Self {
        // SAFETY: C reads the state; the allocation is freed in drop.
        Self(NonNull::new(unsafe { oracle_encoder_loop_state_new(&raw const state) }).unwrap())
    }
    fn own(&self) -> EncoderLoopState {
        // SAFETY: a live encoder that only this thread uses.
        unsafe { EncoderLoopState::of(self.0) }
    }
    /// The state as C reads it.
    fn state(&self) -> State {
        let mut state = State::default();
        // SAFETY: a live encoder and a writable state.
        unsafe { oracle_encoder_loop_state_read(self.0.as_ptr(), &raw mut state) };
        state
    }
}

impl Drop for Encoder {
    fn drop(&mut self) {
        // SAFETY: a live test encoder, freed once.
        unsafe { oracle_encoder_loop_state_delete(self.0.as_ptr()) }
    }
}

/// Every field different from the default.
const SET: State = State {
    request: u64::MAX - 1,
    handled: 0x1234_5678_9abc,
    counter: u32::MAX - 2,
    failed: true,
    requested: true,
};

/// The state as the owner reads it.
fn read(own: &EncoderLoopState) -> State {
    let times = own.reconfigure_times();
    State {
        request: times.request,
        handled: times.handled,
        counter: own.divisor_counter(),
        failed: own.gpu_encode_failed(),
        requested: own.reconfigure_requested(),
    }
}

#[test]
fn what_c_stored_is_read() {
    // The flags apart, so that one cannot stand in for the other.
    let failed_only = State {
        requested: false,
        ..SET
    };
    for state in [State::default(), SET, failed_only] {
        assert_eq!(read(&Encoder::new(state).own()), state);
    }
}

#[test]
fn each_setter_changes_its_own_field_only() {
    for (before, value) in [(State::default(), SET), (SET, State::default())] {
        let check = |set: &dyn Fn(&EncoderLoopState), expected: State| {
            let encoder = Encoder::new(before);
            set(&encoder.own());
            assert_eq!(encoder.state(), expected);
        };
        check(
            &|own| own.set_gpu_encode_failed(value.failed),
            State {
                failed: value.failed,
                ..before
            },
        );
        check(
            &|own| own.set_divisor_counter(value.counter),
            State {
                counter: value.counter,
                ..before
            },
        );
        check(
            &|own| own.set_reconfigure_requested(value.requested),
            State {
                requested: value.requested,
                ..before
            },
        );
        check(
            &|own| {
                own.set_reconfigure_times(ReconfigureTimes {
                    request: value.request,
                    handled: value.handled,
                });
            },
            State {
                request: value.request,
                handled: value.handled,
                ..before
            },
        );
    }
}
