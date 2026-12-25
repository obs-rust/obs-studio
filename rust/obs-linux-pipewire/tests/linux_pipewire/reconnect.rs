//! Tier 1 for the reconnect decisions.

use obs_linux_pipewire::reconnect::{
    EPIPE, FAST_ATTEMPTS, ID_ANY, ID_CORE, SLOW_DELAY_MS, STREAM_STATE_ERROR,
    STREAM_STATE_STREAMING, Step, StreamState, attempt_failed, check_stream, core_error_is_lost,
    next_delay, node_removed_is_lost, stream_state_is_lost,
};

#[test]
fn a_broken_pipe_on_the_core_counts_once() {
    let mut disconnected = false;
    assert!(!core_error_is_lost(&mut disconnected, ID_CORE, -2));
    assert!(!core_error_is_lost(&mut disconnected, 5, -EPIPE));
    assert!(!disconnected);
    assert!(core_error_is_lost(&mut disconnected, ID_CORE, -EPIPE));
    assert!(disconnected);
    assert!(!core_error_is_lost(&mut disconnected, ID_CORE, -EPIPE));
}

/// A stream that never streamed fails the same way again, unless it replaces
/// one that worked.
#[test]
fn a_failed_stream_counts_after_it_streamed_or_when_it_replaces_one() {
    let (mut disconnected, mut streamed) = (false, false);
    assert!(!stream_state_is_lost(
        &mut disconnected,
        &mut streamed,
        false,
        STREAM_STATE_ERROR
    ));
    assert!(!stream_state_is_lost(
        &mut disconnected,
        &mut streamed,
        false,
        STREAM_STATE_STREAMING
    ));
    assert!(streamed);
    assert!(stream_state_is_lost(
        &mut disconnected,
        &mut streamed,
        false,
        STREAM_STATE_ERROR
    ));
    assert!(!stream_state_is_lost(
        &mut disconnected,
        &mut streamed,
        false,
        STREAM_STATE_ERROR
    ));

    let (mut disconnected, mut streamed) = (false, false);
    assert!(stream_state_is_lost(
        &mut disconnected,
        &mut streamed,
        true,
        STREAM_STATE_ERROR
    ));
    assert!(disconnected && !streamed);
}

#[test]
fn only_the_removal_of_the_own_node_counts() {
    let mut disconnected = false;
    assert!(!node_removed_is_lost(&mut disconnected, 42, 41));
    assert!(!node_removed_is_lost(&mut disconnected, ID_ANY, ID_ANY));
    assert!(node_removed_is_lost(&mut disconnected, 42, 42));
    assert!(!node_removed_is_lost(&mut disconnected, 42, 42));
}

#[test]
fn the_delay_grows_and_then_stays() {
    let mut attempts = 0;
    let delays: Vec<u32> = (0..11).map(|_| next_delay(&mut attempts)).collect();
    assert_eq!(
        delays,
        [
            500,
            1000,
            2000,
            4000,
            8000,
            10_000,
            10_000,
            10_000,
            10_000,
            SLOW_DELAY_MS,
            SLOW_DELAY_MS
        ]
    );
    assert_eq!(attempts, FAST_ATTEMPTS + 1);
    let mut last = u32::MAX;
    assert_eq!((next_delay(&mut last), last), (SLOW_DELAY_MS, u32::MAX));
}

#[test]
fn a_cancelled_dialog_ends_the_retries() {
    assert_eq!(attempt_failed(false, true), Step::Ignore);
    assert_eq!(attempt_failed(false, false), Step::Ignore);
    assert_eq!(attempt_failed(true, false), Step::Retry);
    assert_eq!(attempt_failed(true, true), Step::Stop);
}

#[test]
fn a_hidden_source_waits() {
    assert_eq!(check_stream(true, false), StreamState::Started);
    assert_eq!(check_stream(true, true), StreamState::Started);
    assert_eq!(check_stream(false, true), StreamState::Failed);
    assert_eq!(check_stream(false, false), StreamState::Wait);
}
