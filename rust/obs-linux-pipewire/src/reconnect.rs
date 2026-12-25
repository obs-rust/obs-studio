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
    // The connection never comes back by itself.
    let lost = id == ID_CORE && res == -EPIPE && !*disconnected;
    *disconnected |= lost;
    lost
}

/// Whether a stream state means the connection is lost. `streamed` records
/// that the stream ever streamed.
pub fn stream_state_is_lost(
    disconnected: &mut bool,
    streamed: &mut bool,
    replacing: bool,
    state: i32,
) -> bool {
    if state == STREAM_STATE_STREAMING {
        *streamed = true;
    }
    // On a first connection an error before that would only repeat. A stream
    // that replaces one which worked may get over it (#257).
    let lost = state == STREAM_STATE_ERROR && (*streamed || replacing) && !*disconnected;
    *disconnected |= lost;
    lost
}

/// Whether the removal of a global means the connection is lost: the node the
/// stream was connected to went away.
pub fn node_removed_is_lost(disconnected: &mut bool, node: u32, removed_id: u32) -> bool {
    // The compositor ended the screencast, for example because its monitor was
    // switched off. The stream only pauses, and a new one is a new node.
    let lost = node != ID_ANY && removed_id == node && !*disconnected;
    *disconnected |= lost;
    lost
}

/// Count a failed attempt and give the wait before the next one, in ms.
pub fn next_delay(attempts: &mut u32) -> u32 {
    *attempts = attempts.saturating_add(1);
    // Never give up: a monitor can stay off for hours.
    if *attempts >= FAST_ATTEMPTS {
        return SLOW_DELAY_MS;
    }
    (250 << (*attempts).min(6)).min(MAX_DELAY_MS)
}

/// What to do when an attempt fails.
pub fn attempt_failed(active: bool, cancelled_by_user: bool) -> Step {
    match (active, cancelled_by_user) {
        (false, _) => Step::Ignore,
        (true, true) => Step::Stop,
        (true, false) => Step::Retry,
    }
}

/// Whether a stream that replaces a lost one started, failed, or waits because
/// its source is hidden.
pub fn check_stream(streamed: bool, showing: bool) -> StreamState {
    match (streamed, showing) {
        (true, _) => StreamState::Started,
        (false, true) => StreamState::Failed,
        // A hidden source pauses its stream on purpose.
        (false, false) => StreamState::Wait,
    }
}
