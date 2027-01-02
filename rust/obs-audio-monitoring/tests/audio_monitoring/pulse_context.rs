//! Tier 1 for `obs-audio-monitoring::pulse_context`: the ported
//! `libobs/audio-monitoring/pulse/pulseaudio-wrapper.c.h` against a recording
//! host that lends the handles the C adapter would.
//!
//! Every case pins the *order* of the steps, not just the result: the retry
//! classification of `pulseaudio_init()` (a good context is kept, a terminal
//! one is retired and replaced), the ready loop of `pulseaudio_context_ready()`
//! and its refusal without a context, the sink mask
//! `pulseaudio_subscribe_sinks()` passes, the lock around each call, the
//! reference count, and the `+ 9` bytes `get_default_id()` hands out.

use std::ffi::{CStr, c_void};
use std::ptr::NonNull;

use obs_audio_monitoring::pulse_context::{self as core, Host, Request};

/// Every handle is this one address: the fake lends pointers and never
/// dereferences them.
type Handle = NonNull<c_void>;

fn handle() -> Handle {
    NonNull::dangling()
}

/// `PA_CONTEXT_CONNECTING`, `PA_CONTEXT_READY`, `PA_CONTEXT_FAILED` and
/// `PA_CONTEXT_TERMINATED` as the C compares them.
const CONNECTING: u32 = 1;
const READY: u32 = 4;
const FAILED: u32 = 5;
/// `PA_CONTEXT_TERMINATED`.
const TERMINATED: u32 = 6;
/// `PA_OPERATION_DONE`.
const OPERATION_DONE: u32 = 1;

/// The C calls the wrapper makes, in order, as the C fake writes them.
#[derive(Default)]
struct Mock {
    trace: Vec<String>,
    refs: u64,
    mainloop: Option<Handle>,
    context: Option<Handle>,
    /// The states `pa_context_get_state()` answers, one per read; the last one
    /// repeats.
    states: Vec<u32>,
    /// The states `pa_operation_get_state()` answers, one per read; the last
    /// one repeats.
    operations: Vec<u32>,
    /// Whether `pa_context_new_with_proplist()` returns a context.
    context_new_ok: bool,
    /// Whether `pa_threaded_mainloop_new()` returns a mainloop.
    mainloop_new_ok: bool,
    /// Whether `pa_context_subscribe()` returns an operation.
    subscribe_ok: bool,
    /// What `pa_stream_connect_playback()` returns.
    connect_result: i64,
    /// What the server reports as its default sink.
    server_default: Option<&'static str>,
    /// What `pulseaudio_default_devices()` left in the `pdo`.
    stored: Option<String>,
    /// The last buffer `bzalloc()` returned and what was written into it.
    buffer_len: usize,
    buffer: Vec<u8>,
    failed: Option<Handle>,
    /// What the abandoned callback answers, one per ask; the last one
    /// repeats, and none means no callback is set.
    abandons: Vec<bool>,
}

impl Mock {
    fn new() -> Self {
        Mock {
            mainloop_new_ok: true,
            context_new_ok: true,
            subscribe_ok: true,
            connect_result: 0,
            operations: vec![OPERATION_DONE],
            ..Mock::default()
        }
    }

    /// A host that already went through `pulseaudio_init()` once.
    fn initialised(state: u32) -> Self {
        let mut mock = Mock::new();
        mock.mainloop = Some(handle());
        mock.context = Some(handle());
        mock.refs = 1;
        mock.states = vec![state];
        mock
    }

    fn step(&mut self, step: &str) {
        self.trace.push(step.to_owned());
    }

    fn steps(&self) -> Vec<&str> {
        self.trace.iter().map(String::as_str).collect()
    }

    fn state(&mut self) -> u32 {
        if self.states.len() > 1 {
            self.states.remove(0)
        } else {
            self.states.first().copied().unwrap_or(0)
        }
    }

    fn operation(&mut self) -> u32 {
        if self.operations.len() > 1 {
            self.operations.remove(0)
        } else {
            self.operations.first().copied().unwrap_or(OPERATION_DONE)
        }
    }
}

impl Host for Mock {
    type Mainloop = Handle;
    type Api = Handle;
    type Proplist = Handle;
    type Context = Handle;
    type Operation = Handle;
    type Stream = Handle;
    type DefaultOutput = Handle;
    type Callback = Handle;
    type UserData = Handle;
    type FailedCallback = Handle;
    type SampleSpec = Handle;
    type ChannelMap = Handle;
    type BufferAttr = Handle;
    type Buffer = Handle;

    fn refs(&mut self) -> u64 {
        self.refs
    }

    fn set_refs(&mut self, refs: u64) {
        self.step("refs");
        self.refs = refs;
    }

    fn mainloop(&mut self) -> Option<Handle> {
        self.mainloop
    }

    fn set_mainloop(&mut self, mainloop: Option<Handle>) {
        self.step(if mainloop.is_some() {
            "mainloop.set"
        } else {
            "mainloop.clear"
        });
        self.mainloop = mainloop;
    }

    fn context(&mut self) -> Option<Handle> {
        self.context
    }

    fn set_context(&mut self, context: Option<Handle>) {
        self.step(if context.is_some() {
            "context.set"
        } else {
            "context.clear"
        });
        self.context = context;
    }

    fn set_failed_callback(&mut self, callback: Option<Handle>) {
        self.step(if callback.is_some() {
            "failed.set"
        } else {
            "failed.clear"
        });
        self.failed = callback;
    }

    fn mutex_lock(&mut self) {
        self.step("mutex.lock");
    }

    fn mutex_unlock(&mut self) {
        self.step("mutex.unlock");
    }

    fn mainloop_new(&mut self) -> Option<Handle> {
        self.step("mainloop.new");
        self.mainloop_new_ok.then(handle)
    }

    fn mainloop_start(&mut self, _mainloop: Handle) {
        self.step("mainloop.start");
    }

    fn mainloop_stop(&mut self, _mainloop: Handle) {
        self.step("mainloop.stop");
    }

    fn mainloop_free(&mut self, _mainloop: Handle) {
        self.step("mainloop.free");
    }

    fn mainloop_lock(&mut self, _mainloop: Handle) {
        self.step("mainloop.lock");
    }

    fn mainloop_unlock(&mut self, _mainloop: Handle) {
        self.step("mainloop.unlock");
    }

    fn mainloop_wait(&mut self, _mainloop: Handle) {
        self.step("mainloop.wait");
    }

    fn mainloop_signal(&mut self, _mainloop: Handle, wait_for_accept: bool) {
        self.step(if wait_for_accept {
            "mainloop.signal:1"
        } else {
            "mainloop.signal:0"
        });
    }

    fn mainloop_accept(&mut self, _mainloop: Handle) {
        self.step("mainloop.accept");
    }

    fn mainloop_api(&mut self, _mainloop: Handle) -> Handle {
        self.step("mainloop.api");
        handle()
    }

    fn proplist_new(&mut self) -> Handle {
        self.step("proplist.new");
        handle()
    }

    fn proplist_set(&mut self, _proplist: Handle, key: &CStr, value: &CStr) {
        self.step(&format!(
            "proplist.set:{}={}",
            key.to_string_lossy(),
            value.to_string_lossy()
        ));
    }

    fn proplist_free(&mut self, _proplist: Handle) {
        self.step("proplist.free");
    }

    fn context_new(&mut self, _api: Handle, name: &CStr, _proplist: Handle) -> Option<Handle> {
        self.step(&format!("context.new:{}", name.to_string_lossy()));
        self.context_new_ok.then(handle)
    }

    fn context_set_state_callback(&mut self, _context: Handle) {
        self.step("context.state_callback");
    }

    fn context_connect(&mut self, _context: Handle) {
        self.step("context.connect");
    }

    fn context_state(&mut self, _context: Handle) -> u32 {
        self.state()
    }

    fn context_disconnect(&mut self, _context: Handle) {
        self.step("context.disconnect");
    }

    fn context_unref(&mut self, _context: Handle) {
        self.step("context.unref");
    }

    fn context_set_subscribe_callback(
        &mut self,
        _context: Handle,
        _callback: Handle,
        _userdata: Handle,
    ) {
        self.step("subscribe.callback");
    }

    fn context_subscribe_sinks(&mut self, _context: Handle, mask: u32) -> Option<Handle> {
        self.step(&format!("subscribe:{mask}"));
        self.subscribe_ok.then(handle)
    }

    fn operation_start(
        &mut self,
        _context: Handle,
        request: Request,
        name: Option<&CStr>,
        _callback: Handle,
        _userdata: Handle,
    ) -> Option<Handle> {
        self.step(&format!("request:{request:?}"));
        if let Some(name) = name {
            self.step(&format!("request.name:{}", name.to_string_lossy()));
        }
        if request == Request::ServerInfo {
            // What the C's `pulseaudio_default_devices()` does with the
            // server's answer.
            self.stored = self.server_default.map(str::to_owned);
        }
        Some(handle())
    }

    fn operation_state(&mut self, _operation: Handle) -> u32 {
        self.step("operation.state");
        self.operation()
    }

    fn operation_unref(&mut self, _operation: Handle) {
        self.step("operation.unref");
    }

    fn operation_cancel(&mut self, _operation: Handle) {
        self.step("operation.cancel");
    }

    fn abandoned(&mut self) -> bool {
        let Some(&last) = self.abandons.last() else {
            return false;
        };
        self.step("abandoned");
        if self.abandons.len() > 1 {
            self.abandons.remove(0)
        } else {
            last
        }
    }

    fn stream_new(
        &mut self,
        _context: Handle,
        name: Option<&CStr>,
        _spec: Handle,
        _map: Handle,
        _proplist: Handle,
    ) -> Option<Handle> {
        self.step(&format!(
            "stream.new:{}",
            name.map_or("(null)".to_owned(), |n| n.to_string_lossy().into_owned())
        ));
        Some(handle())
    }

    fn stream_connect_playback(
        &mut self,
        _stream: Handle,
        device: Option<&CStr>,
        _attr: Handle,
        flags: u32,
    ) -> i64 {
        self.step(&format!(
            "stream.connect:{}:{flags}",
            device.map_or("(null)".to_owned(), |d| d.to_string_lossy().into_owned())
        ));
        self.connect_result
    }

    fn stream_set_write_callback(&mut self, _stream: Handle, _callback: Handle, _userdata: Handle) {
        self.step("stream.write_callback");
    }

    fn stream_set_underflow_callback(
        &mut self,
        _stream: Handle,
        _callback: Handle,
        _userdata: Handle,
    ) {
        self.step("stream.underflow_callback");
    }

    fn default_output_new(&mut self) -> Option<Handle> {
        self.step("default_output.new");
        Some(handle())
    }

    fn default_output_name(&mut self, _output: Handle) -> Option<&[u8]> {
        self.stored.as_deref().map(str::as_bytes)
    }

    fn default_output_free(&mut self, _output: Handle) {
        self.step("default_output.free");
    }

    fn default_output_userdata(&mut self, output: Handle) -> Handle {
        output
    }

    fn default_devices_callback(&mut self) -> Handle {
        handle()
    }

    fn buffer_new(&mut self, size: usize) -> Option<Handle> {
        self.step("buffer.new");
        self.buffer_len = size;
        self.buffer = vec![0; size];
        Some(handle())
    }

    fn buffer_write(&mut self, _buffer: Handle, bytes: &[u8]) {
        self.step("buffer.write");
        self.buffer = bytes.to_vec();
    }

    fn buffer_read(&mut self, _buffer: Handle) -> &[u8] {
        // The buffer is NUL-terminated, like the `char *` the C hands out.
        let end = self
            .buffer
            .iter()
            .position(|&b| b == 0)
            .unwrap_or(self.buffer.len());
        &self.buffer[..end]
    }

    fn buffer_free(&mut self, _buffer: Handle) {
        self.step("buffer.free");
    }
}

#[test]
fn init_creates_the_mainloop_and_the_context() {
    let mut host = Mock::new();
    host.states = vec![CONNECTING];

    assert_eq!(core::init(&mut host), 0);

    assert_eq!(
        host.steps(),
        [
            "mutex.lock",
            "mainloop.new",
            "mainloop.set",
            "mainloop.start",
            "mainloop.lock",
            "proplist.new",
            "proplist.set:application.name=OBS",
            "proplist.set:application.icon_name=obs",
            "proplist.set:media.role=production",
            "mainloop.api",
            "context.new:OBS-Monitor",
            "context.set",
            "context.state_callback",
            "context.connect",
            "proplist.free",
            "mainloop.unlock",
            "refs",
            "mutex.unlock",
        ]
    );
    assert_eq!(host.refs, 1);
    assert!(host.mainloop.is_some());
    assert!(host.context.is_some());
}

#[test]
fn init_keeps_a_context_the_server_is_still_using() {
    // CONNECTING is good: the monitor must not throw away a context that is
    // still coming up, whatever its own units do.
    for state in [CONNECTING, READY] {
        let mut host = Mock::initialised(state);
        let context = host.context;

        assert_eq!(core::init(&mut host), 0);

        assert_eq!(
            host.steps(),
            [
                "mutex.lock",
                "mainloop.lock",
                "mainloop.unlock",
                "refs",
                "mutex.unlock"
            ]
        );
        assert_eq!(host.refs, 2);
        assert_eq!(host.context, context);
    }
}

#[test]
fn init_retires_a_terminal_context_and_replaces_it() {
    for state in [FAILED, TERMINATED] {
        let mut host = Mock::initialised(state);
        // The terminal state first: `pulseaudio_init_context()` reads it once
        // and retires the context; the replacement then connects afresh.
        host.states = vec![state, READY];

        assert_eq!(core::init(&mut host), 0);

        assert_eq!(
            host.steps(),
            [
                "mutex.lock",
                "mainloop.lock",
                "context.disconnect",
                "context.unref",
                "proplist.new",
                "proplist.set:application.name=OBS",
                "proplist.set:application.icon_name=obs",
                "proplist.set:media.role=production",
                "mainloop.api",
                "context.new:OBS-Monitor",
                "context.set",
                "context.state_callback",
                "context.connect",
                "proplist.free",
                "mainloop.unlock",
                "refs",
                "mutex.unlock",
            ]
        );
        assert_eq!(host.refs, 2);
        // The trace is what proves the replacement: the old context is
        // disconnected and unref'd before a new one is created, set and
        // connected. A pointer comparison proves nothing, here (every handle
        // is one address) or in the C (the allocator may reuse the old one).
        assert!(host.context.is_some());
    }
}

#[test]
fn init_refuses_without_a_mainloop() {
    // The C would start and lock a NULL mainloop; the port creates nothing and
    // the reference count still moves.
    let mut host = Mock::new();
    host.mainloop_new_ok = false;

    assert_eq!(core::init(&mut host), 0);

    assert_eq!(
        host.steps(),
        [
            "mutex.lock",
            "mainloop.new",
            "mainloop.clear",
            "refs",
            "mutex.unlock"
        ]
    );
    assert_eq!(host.refs, 1);
    assert!(host.mainloop.is_none());
    assert!(host.context.is_none());
}

#[test]
fn context_ready_waits_until_the_context_is_ready() {
    let mut host = Mock::initialised(CONNECTING);
    // One read for the guard at the top of `pulseaudio_context_ready()`, then
    // one per turn of its wait loop.
    host.states = vec![CONNECTING, CONNECTING, CONNECTING, READY];

    assert_eq!(core::context_ready(&mut host), 0);
    assert_eq!(
        host.steps(),
        [
            "mainloop.lock",
            "mainloop.wait",
            "mainloop.wait",
            "mainloop.unlock"
        ]
    );
}

#[test]
fn context_ready_refuses_a_context_that_failed_while_connecting() {
    let mut host = Mock::initialised(CONNECTING);
    // The guard reads CONNECTING, the first turn of the loop waits, and the
    // second turn finds the server gone.
    host.states = vec![CONNECTING, CONNECTING, FAILED];

    assert_eq!(core::context_ready(&mut host), -1);
    assert_eq!(
        host.steps(),
        ["mainloop.lock", "mainloop.wait", "mainloop.unlock"]
    );
}

#[test]
fn context_ready_refuses_a_terminal_context_at_once() {
    for state in [0, FAILED, TERMINATED] {
        let mut host = Mock::initialised(state);

        assert_eq!(core::context_ready(&mut host), -1);

        assert_eq!(host.steps(), ["mainloop.lock", "mainloop.unlock"]);
    }
}

#[test]
fn context_ready_refuses_without_a_context() {
    // The C would pass NULL to `pa_context_get_state()` after taking the lock;
    // the port takes the lock and refuses instead of dereferencing it.
    let mut host = Mock::new();
    host.mainloop = Some(handle());

    assert_eq!(core::context_ready(&mut host), -1);
    assert_eq!(host.steps(), ["mainloop.lock", "mainloop.unlock"]);
}

#[test]
fn context_good_needs_both_the_mainloop_and_a_good_state() {
    let mut host = Mock::initialised(READY);
    assert!(core::context_good(&mut host));
    assert_eq!(
        host.steps(),
        [
            "mutex.lock",
            "mainloop.lock",
            "mainloop.unlock",
            "mutex.unlock"
        ]
    );

    let mut host = Mock::initialised(FAILED);
    assert!(!core::context_good(&mut host));

    let mut host = Mock::initialised(READY);
    host.mainloop = None;
    assert!(!core::context_good(&mut host));
    assert_eq!(host.steps(), ["mutex.lock", "mutex.unlock"]);
}

#[test]
fn subscribe_sinks_asks_for_the_sink_events() {
    let mut host = Mock::initialised(READY);

    assert_eq!(core::subscribe_sinks(&mut host, handle(), handle()), 0);

    assert_eq!(
        host.steps(),
        [
            "mainloop.lock",
            "mainloop.unlock",
            "mainloop.lock",
            "subscribe.callback",
            "subscribe:1",
            "operation.unref",
            "mainloop.unlock",
        ]
    );
    assert_eq!(core::SUBSCRIPTION_MASK_SINK, 1);
}

#[test]
fn subscribe_sinks_fails_when_the_server_refuses_the_subscription() {
    let mut host = Mock::initialised(READY);
    host.subscribe_ok = false;

    assert_eq!(core::subscribe_sinks(&mut host, handle(), handle()), -1);
    assert_eq!(
        host.steps(),
        [
            "mainloop.lock",
            "mainloop.unlock",
            "mainloop.lock",
            "subscribe.callback",
            "subscribe:1",
            "mainloop.unlock",
        ]
    );
}

#[test]
fn the_mainloop_helpers_do_nothing_without_a_mainloop() {
    let mut host = Mock::new();

    core::lock(&mut host);
    core::unlock(&mut host);
    core::wait(&mut host);
    core::signal(&mut host, false);
    core::accept(&mut host);

    assert!(host.trace.is_empty());
}

#[test]
fn the_mainloop_helpers_pass_the_wait_through() {
    let mut host = Mock::new();
    host.mainloop = Some(handle());

    core::lock(&mut host);
    core::unlock(&mut host);
    core::wait(&mut host);
    core::signal(&mut host, false);
    core::signal(&mut host, true);
    core::accept(&mut host);

    assert_eq!(
        host.steps(),
        [
            "mainloop.lock",
            "mainloop.unlock",
            "mainloop.wait",
            "mainloop.signal:0",
            "mainloop.signal:1",
            "mainloop.accept",
        ]
    );
}

#[test]
fn connect_playback_refuses_a_stream_without_a_name() {
    let mut host = Mock::initialised(READY);

    assert_eq!(
        core::connect_playback(&mut host, handle(), None, handle(), 0),
        -1
    );
    assert_eq!(host.steps(), ["mainloop.lock", "mainloop.unlock"]);
}

#[test]
fn connect_playback_locks_around_the_server_call() {
    let mut host = Mock::initialised(READY);
    host.connect_result = 7;
    let name = c"alsa_output.pci";

    assert_eq!(
        core::connect_playback(&mut host, handle(), Some(name), handle(), 4),
        7
    );
    assert_eq!(
        host.steps(),
        [
            "mainloop.lock",
            "mainloop.unlock",
            "mainloop.lock",
            "stream.connect:alsa_output.pci:4",
            "mainloop.unlock",
        ]
    );
}

#[test]
fn write_and_underflow_callbacks_lock_the_mainloop() {
    let mut host = Mock::initialised(READY);

    core::write_callback(&mut host, handle(), handle(), handle());
    core::set_underflow_callback(&mut host, handle(), handle(), handle());

    assert_eq!(
        host.steps(),
        [
            "mainloop.lock",
            "mainloop.unlock",
            "mainloop.lock",
            "stream.write_callback",
            "mainloop.unlock",
            "mainloop.lock",
            "mainloop.unlock",
            "mainloop.lock",
            "stream.underflow_callback",
            "mainloop.unlock",
        ]
    );
}

#[test]
fn stream_new_keeps_the_context_properties_off_the_stream() {
    let mut host = Mock::initialised(READY);

    assert!(core::stream_new(&mut host, Some(c"obs-monitor"), handle(), handle()).is_some());

    assert_eq!(
        host.steps(),
        [
            "mainloop.lock",
            "mainloop.unlock",
            "mainloop.lock",
            "proplist.new",
            "proplist.set:application.name=OBS",
            "proplist.set:application.icon_name=obs",
            "proplist.set:media.role=production",
            "stream.new:obs-monitor",
            "proplist.free",
            "mainloop.unlock",
        ]
    );
}

#[test]
fn stream_new_refuses_without_a_ready_context() {
    let mut host = Mock::new();

    assert!(core::stream_new(&mut host, None, handle(), handle()).is_none());
    assert!(host.trace.is_empty());
}

#[test]
fn get_default_id_copies_the_name_and_keeps_nine_zero_bytes() {
    let mut host = Mock::new();
    host.states = vec![READY];
    host.server_default = Some("alsa_output.pci");

    assert!(core::get_default_id(&mut host).is_some());

    let mut expected = b"alsa_output.pci".to_vec();
    expected.resize(expected.len() + 9, 0);
    assert_eq!(host.buffer_len, 24);
    assert_eq!(host.buffer, expected);
    assert_eq!(host.refs, 0);
    assert!(host.context.is_none());
    assert!(host.mainloop.is_none());
}

#[test]
fn get_default_id_keeps_one_zero_byte_without_a_default_sink() {
    for name in [None, Some("")] {
        let mut host = Mock::new();
        host.states = vec![READY];
        host.server_default = name;

        assert!(core::get_default_id(&mut host).is_some());

        assert_eq!(host.buffer_len, 1);
        assert_eq!(host.buffer, [0]);
        assert_eq!(host.refs, 0);
    }
}

#[test]
fn devices_match_refuses_a_null_id() {
    let mut host = Mock::new();

    assert!(!core::devices_match(&mut host, None, Some(b"default")));
    assert!(!core::devices_match(&mut host, Some(b"default"), None));
    assert!(host.trace.is_empty());
}

#[test]
fn devices_match_asks_the_server_only_for_the_default_id() {
    let mut host = Mock::new();
    host.states = vec![READY];
    host.server_default = Some("alsa_output.pci");

    assert!(!core::devices_match(
        &mut host,
        Some(b"default"),
        Some(b"other")
    ));
    assert!(
        host.steps().contains(&"request:ServerInfo"),
        "the default id asks the server what its default sink is: {:?}",
        host.steps()
    );

    let mut host = Mock::new();
    assert!(!core::devices_match(&mut host, Some(b"one"), Some(b"two")));
    assert!(
        host.trace.is_empty(),
        "two named ids need no server query: {:?}",
        host.steps()
    );
}

#[test]
fn unref_tears_the_context_and_the_mainloop_down_at_zero() {
    let mut host = Mock::initialised(READY);

    core::unref(&mut host);

    assert_eq!(
        host.steps(),
        [
            "mutex.lock",
            "refs",
            "mainloop.lock",
            "context.disconnect",
            "context.unref",
            "context.clear",
            "mainloop.unlock",
            "mainloop.stop",
            "mainloop.free",
            "mainloop.clear",
            "mutex.unlock",
        ]
    );
    assert_eq!(host.refs, 0);
    assert!(host.context.is_none());
    assert!(host.mainloop.is_none());
}

#[test]
fn unref_only_drops_the_reference_count_above_zero() {
    let mut host = Mock::initialised(READY);
    host.refs = 2;

    core::unref(&mut host);

    assert_eq!(host.steps(), ["mutex.lock", "refs", "mutex.unlock"]);
    assert_eq!(host.refs, 1);
    assert!(host.context.is_some());
}

#[test]
fn unref_wraps_at_zero() {
    // `uint_fast32_t` is unsigned: `--pulseaudio_refs` from 0 wraps, and the
    // body runs because the result is not 0.
    let mut host = Mock::new();

    core::unref(&mut host);

    assert_eq!(host.refs, u64::MAX);
    assert_eq!(host.steps(), ["mutex.lock", "refs", "mutex.unlock"]);
}

#[test]
fn the_failed_callback_is_just_stored() {
    let mut host = Mock::new();

    core::set_context_failed_callback(&mut host, Some(handle()));
    core::set_context_failed_callback(&mut host, None);

    assert_eq!(host.steps(), ["failed.set", "failed.clear"]);
}

/// obs-rust/obs-studio#7981: a request the caller gives up while the server
/// does not answer is cancelled, so no late answer reaches the caller, and
/// fails; one that is answered first is not asked about again.
#[test]
fn an_abandoned_request_is_cancelled_and_fails() {
    let mut host = Mock::initialised(READY);
    host.operations = vec![core::OPERATION_RUNNING];
    host.abandons = vec![false, true];

    assert_eq!(
        core::get_sink_info(&mut host, handle(), Some(c"spk"), handle()),
        -1
    );

    let steps = host.steps();
    let wait = steps.iter().position(|s| *s == "request.name:spk").unwrap() + 1;
    assert_eq!(
        steps[wait..],
        [
            "operation.state",
            "abandoned",
            "mainloop.wait",
            "operation.state",
            "abandoned",
            "operation.cancel",
            "operation.unref",
            "mainloop.unlock",
        ]
    );

    let mut host = Mock::initialised(READY);
    host.operations = vec![core::OPERATION_RUNNING, OPERATION_DONE];
    host.abandons = vec![false];
    assert_eq!(core::get_server_info(&mut host, handle(), handle()), 0);
    assert!(!host.steps().contains(&"operation.cancel"));
}

/// The wake takes the wrapper's mutex, so a mainloop being freed is not
/// signalled, and does nothing without one.
#[test]
fn waking_the_waiters_signals_the_mainloop_it_finds() {
    let mut host = Mock::initialised(READY);
    core::wake_waiters(&mut host);
    assert_eq!(
        host.steps(),
        [
            "mutex.lock",
            "mainloop.lock",
            "mainloop.signal:0",
            "mainloop.unlock",
            "mutex.unlock",
        ]
    );

    let mut host = Mock::new();
    core::wake_waiters(&mut host);
    assert_eq!(host.steps(), ["mutex.lock", "mutex.unlock"]);
}

#[test]
fn the_info_list_requests_name_the_c_call() {
    let mut host = Mock::initialised(READY);
    // The first read finds the operation still running, so the wait loop is
    // exercised; every read after that is done.
    host.operations = vec![core::OPERATION_RUNNING, OPERATION_DONE];

    assert_eq!(core::get_source_info_list(&mut host, handle(), handle()), 0);
    assert_eq!(core::get_sink_info_list(&mut host, handle(), handle()), 0);
    assert_eq!(core::get_server_info(&mut host, handle(), handle()), 0);
    assert_eq!(
        core::get_source_info(&mut host, handle(), Some(c"mic"), handle()),
        0
    );
    assert_eq!(
        core::get_sink_info(&mut host, handle(), Some(c"spk"), handle()),
        0
    );

    let requests: Vec<&str> = host
        .steps()
        .into_iter()
        .filter(|step| step.starts_with("request:") || step.starts_with("request.name:"))
        .collect();
    assert_eq!(
        requests,
        [
            "request:SourceInfoList",
            "request:SinkInfoList",
            "request:ServerInfo",
            "request:SourceInfo",
            "request.name:mic",
            "request:SinkInfo",
            "request.name:spk",
        ]
    );
}
