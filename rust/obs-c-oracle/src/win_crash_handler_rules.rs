//! `oracle_*` build of `libobs/obs-win-crash-handler-rules.c.h`
//! (oracle/win_crash_handler_rules.c): the crash handler's decisions, moved
//! out of `obs-win-crash-handler.c.h`, renamed. The `bool` results are
//! declared as `u8`, the byte the C returns, so a parity test compares it
//! without assuming it is 0 or 1. The structs mirror the C's field for
//! field, since both sides pass them by value.

/// `struct obs_win_crash_handler_frame`.
#[repr(C)]
#[allow(non_camel_case_types)]
#[derive(Clone, Copy, Debug)]
pub struct frame {
    pub stack: u64,
    pub pc: u64,
    pub params: [u64; 4],
}

/// `struct obs_win_crash_handler_thread`. Its two `bool`s as the bytes the C
/// returns, so a parity test compares them without assuming 0 or 1.
#[repr(C)]
#[allow(non_camel_case_types)]
#[derive(Clone, Copy, Debug)]
pub struct thread {
    pub traced: u8,
    pub crashed: u8,
}

unsafe extern "C" {
    /// `bool obs_win_crash_handler_pass_on(bool debugger, bool inside)`.
    pub fn oracle_obs_win_crash_handler_pass_on(debugger: bool, inside: bool) -> u8;
    /// `struct obs_win_crash_handler_thread
    /// obs_win_crash_handler_thread_trace(bool first_pass, uint32_t
    /// thread_id, uint32_t owner_process_id, uint32_t current_thread_id,
    /// uint32_t current_process_id)`.
    pub fn oracle_obs_win_crash_handler_thread_trace(
        first_pass: bool,
        thread_id: u32,
        owner_process_id: u32,
        current_thread_id: u32,
        current_process_id: u32,
    ) -> thread;
    /// `struct obs_win_crash_handler_frame
    /// obs_win_crash_handler_mask_frame(struct obs_win_crash_handler_frame
    /// frame)`.
    pub fn oracle_obs_win_crash_handler_mask_frame(frame: frame) -> frame;
}
