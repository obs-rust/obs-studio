//! Tier 1 for `start_raw_video()` / `stop_raw_video()` (#6420): the mix is
//! looked up before the connection; the mix's `raw_active` moves once, and
//! only when the connection (or disconnection) succeeded and a mix was found.
use obs_core::raw_video_start_stop::{RawVideo, start, stop};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Call {
    Mix,
    Connect,
    Disconnect,
    Raise(u32),
    Lower(u32),
}

/// A recording host: the mix the lookup finds and what the connection
/// answers.
struct Host {
    mix: Option<u32>,
    ok: bool,
    calls: Vec<Call>,
}

impl Host {
    fn new(mix: Option<u32>, ok: bool) -> Self {
        Self {
            mix,
            ok,
            calls: Vec::new(),
        }
    }
}

impl RawVideo for Host {
    type Mix = u32;
    fn mix(&mut self) -> Option<u32> {
        self.calls.push(Call::Mix);
        self.mix
    }
    fn connect(&mut self) -> bool {
        self.calls.push(Call::Connect);
        self.ok
    }
    fn disconnect(&mut self) -> bool {
        self.calls.push(Call::Disconnect);
        self.ok
    }
    fn raise(&mut self, mix: &u32) {
        self.calls.push(Call::Raise(*mix));
    }
    fn lower(&mut self, mix: &u32) {
        self.calls.push(Call::Lower(*mix));
    }
}

#[test]
fn a_connected_callback_with_a_mix_raises_raw_active_once() {
    let mut host = Host::new(Some(7), true);
    start(&mut host);
    assert_eq!(host.calls, [Call::Mix, Call::Connect, Call::Raise(7)]);
}

#[test]
fn a_failed_connect_leaves_raw_active_alone() {
    let mut host = Host::new(Some(7), false);
    start(&mut host);
    assert_eq!(host.calls, [Call::Mix, Call::Connect]);
}

#[test]
fn a_video_with_no_mix_still_connects_but_counts_nothing() {
    let mut host = Host::new(None, true);
    start(&mut host);
    assert_eq!(host.calls, [Call::Mix, Call::Connect]);
    let mut host = Host::new(None, false);
    start(&mut host);
    assert_eq!(host.calls, [Call::Mix, Call::Connect]);
}

#[test]
fn a_disconnected_callback_with_a_mix_lowers_raw_active_once() {
    let mut host = Host::new(Some(3), true);
    stop(&mut host);
    assert_eq!(host.calls, [Call::Mix, Call::Disconnect, Call::Lower(3)]);
}

#[test]
fn a_failed_disconnect_leaves_raw_active_alone() {
    let mut host = Host::new(Some(3), false);
    stop(&mut host);
    assert_eq!(host.calls, [Call::Mix, Call::Disconnect]);
}

#[test]
fn a_video_with_no_mix_still_disconnects_but_counts_nothing() {
    for ok in [true, false] {
        let mut host = Host::new(None, ok);
        stop(&mut host);
        assert_eq!(host.calls, [Call::Mix, Call::Disconnect]);
    }
}
