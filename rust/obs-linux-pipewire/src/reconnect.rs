//! Decisions for a lost PipeWire connection (`reconnect-policy.c.h`).

/// `PW_ID_CORE`.
pub const ID_CORE: u32 = 0;
/// `PW_ID_ANY`.
pub const ID_ANY: u32 = u32::MAX;
/// `PW_STREAM_STATE_ERROR`.
pub const STREAM_STATE_ERROR: i32 = -1;
/// `PW_STREAM_STATE_STREAMING`.
pub const STREAM_STATE_STREAMING: i32 = 3;
/// `EPIPE`, on Linux and the BSDs.
pub const EPIPE: i32 = 32;

/// `OBS_PIPEWIRE_RECONNECT_FAST_ATTEMPTS`.
pub const FAST_ATTEMPTS: u32 = 10;
/// `OBS_PIPEWIRE_RECONNECT_MAX_DELAY_MS`.
pub const MAX_DELAY_MS: u32 = 10_000;
/// `OBS_PIPEWIRE_RECONNECT_SLOW_DELAY_MS`.
pub const SLOW_DELAY_MS: u32 = 30_000;

/// `enum obs_pipewire_reconnect_step`.
#[repr(u32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Ignore = 0,
    Retry = 1,
    Stop = 2,
}

/// `enum obs_pipewire_reconnect_stream_state`.
#[repr(u32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StreamState {
    Started = 0,
    Wait = 1,
    Failed = 2,
}

/// Whether a core error means the daemon is gone. True at most once per
/// connection: `disconnected` latches.
pub fn core_error_is_lost(disconnected: &mut bool, id: u32, res: i32) -> bool {
    let _ = (disconnected, id, res);
    todo!("port obs_pipewire_core_error_is_lost (#7694)")
}

/// Whether a stream state means the connection is lost. `streamed` records
/// that the stream ever streamed.
pub fn stream_state_is_lost(
    disconnected: &mut bool,
    streamed: &mut bool,
    replacing: bool,
    state: i32,
) -> bool {
    let _ = (disconnected, streamed, replacing, state);
    todo!("port obs_pipewire_stream_state_is_lost (#7694)")
}

/// Whether the removal of a global means the connection is lost: the node the
/// stream was connected to went away.
pub fn node_removed_is_lost(disconnected: &mut bool, node: u32, removed_id: u32) -> bool {
    let _ = (disconnected, node, removed_id);
    todo!("port obs_pipewire_node_removed_is_lost (#7694)")
}

/// Count a failed attempt and give the wait before the next one, in ms.
pub fn next_delay(attempts: &mut u32) -> u32 {
    let _ = attempts;
    todo!("port obs_pipewire_reconnect_next_delay (#7694)")
}

/// What to do when an attempt fails.
pub fn attempt_failed(active: bool, cancelled_by_user: bool) -> Step {
    let _ = (active, cancelled_by_user);
    todo!("port obs_pipewire_reconnect_attempt_failed (#7694)")
}

/// Whether a stream that replaces a lost one started, failed, or waits because
/// its source is hidden.
pub fn check_stream(streamed: bool, showing: bool) -> StreamState {
    let _ = (streamed, showing);
    todo!("port obs_pipewire_reconnect_check_stream (#7694)")
}
