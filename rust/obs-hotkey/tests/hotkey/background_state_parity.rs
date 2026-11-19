//! Exact original-C result, flags, lock and global-read parity. No exclusions.
use core::ffi::c_int;
use core::mem::{MaybeUninit, align_of, size_of};
use obs_hotkey::ffi::background_state::obs_hotkeys_get_background_state;
use proptest::prelude::*;

unsafe extern "C" {
    pub(super) fn oracle_hotkey_background_state_prepare(
        success: bool,
        state: c_int,
        flags: u32,
        output: *mut u32,
    );
    pub(super) fn oracle_hotkey_background_state_counts(out: *mut usize);
    fn oracle_hotkey_background_state_layout(out: *mut usize);
    fn oracle_obs_hotkeys_get_background_state(flags: *mut u32) -> c_int;
}

#[test]
fn real_header_scalar_layout_and_enum_values() {
    let mut layout = [0; 13];
    // SAFETY: the C oracle writes thirteen size_t measurements.
    unsafe { oracle_hotkey_background_state_layout(layout.as_mut_ptr()) };
    assert_eq!(
        layout,
        [
            size_of::<c_int>(),
            align_of::<c_int>(),
            size_of::<u32>(),
            align_of::<u32>(),
            0,
            1,
            2,
            3,
            4,
            5,
            6,
            7,
            8
        ]
    );
}

fn compare(success: bool, state: i32, flags: u32, with_flags: bool) {
    let run = |rust| {
        let mut output = u32::MAX;
        let ptr = if with_flags {
            &raw mut output
        } else {
            core::ptr::null_mut()
        };
        let mut counts = [0; 3];
        // SAFETY: the fixture is thread-local, ptr is NULL or live writable
        // storage. Both query paths use the real-header recording C adapters.
        let result = unsafe {
            oracle_hotkey_background_state_prepare(success, state, flags, ptr);
            let result = if rust {
                obs_hotkeys_get_background_state(ptr)
            } else {
                oracle_obs_hotkeys_get_background_state(ptr)
            };
            oracle_hotkey_background_state_counts(counts.as_mut_ptr());
            result
        };
        assert_eq!(
            counts,
            [
                1,
                usize::from(success),
                if success {
                    if with_flags { 2 } else { 1 }
                } else {
                    0
                }
            ]
        );
        assert_eq!(result, if success { state } else { 0 });
        assert_eq!(
            output,
            if with_flags {
                if success { flags } else { 0 }
            } else {
                u32::MAX
            }
        );
        (result, output, counts)
    };
    assert_eq!(run(true), run(false));
}

#[test]
fn writable_uninitialized_output() {
    for success in [false, true] {
        let mut output = MaybeUninit::<u32>::uninit();
        let mut counts = [0; 3];
        // SAFETY: this is writable C output storage; both query paths must
        // initialize it before the recorder's lock callback can observe it.
        unsafe {
            oracle_hotkey_background_state_prepare(success, 12345, u32::MAX, output.as_mut_ptr());
            let result = obs_hotkeys_get_background_state(output.as_mut_ptr());
            assert_eq!(result, if success { 12345 } else { 0 });
            assert_eq!(output.assume_init(), if success { u32::MAX } else { 0 });
            oracle_hotkey_background_state_counts(counts.as_mut_ptr());
        }
        assert_eq!(counts, [1, usize::from(success), if success { 2 } else { 0 }]);
    }
}

#[test]
fn characterized_states_flags_and_failed_lock() {
    for success in [false, true] {
        for with_flags in [false, true] {
            for state in [i32::MIN, -1, 0, 1, 2, 3, 4, 5, 6, 7, 8, 12345, i32::MAX] {
                for flags in [0, 1, 0x8000_0000, 0xa5a5_1234, u32::MAX] {
                    compare(success, state, flags, with_flags);
                }
            }
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig { cases: obs_c_oracle::parity::cases(256), failure_persistence: None, ..ProptestConfig::default() })]
    #[test]
    fn differential(success in any::<bool>(), state in any::<i32>(), flags in any::<u32>(), with_flags in any::<bool>()) {
        compare(success, state, flags, with_flags);
    }
}
