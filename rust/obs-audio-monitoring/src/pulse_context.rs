//! Safe core of `libobs/audio-monitoring/pulse/pulseaudio-wrapper.c.h`: the
//! shared PulseAudio context, the mainloop and the stream wrappers every other
//! PulseAudio unit of the monitoring code goes through.
//!
//! The file keeps five statics - the reference count, the mainloop mutex, the
//! mainloop, the context and the failed-context callback - and every step of
//! every one of its functions is one method of [`Host`], in the order the C
//! takes it. The statics and every `pa_*` value are the host's
//! (`ffi::pulse_context`), which lends the pointers and takes them back.
//!
//! The decisions are Rust's: when a good context is kept and when a terminal
//! one is retired and replaced ([`init`]), when a context is good enough to
//! wait on and when to wait ([`context_ready`]), the properties every context
//! and stream carries, which subscription the sink events use, when the single
//! server-info query of [`get_default_id`] and [`devices_match`] runs, and
//! when the mainloop is signalled.
//!
//! Intentional differences: where the C would dereference a mainloop or a
//! context that is not there, these functions refuse - `-1`, no-op or `None` -
//! so `pulseaudio_init()` with no mainloop, `pulseaudio_lock()` before it,
//! `pulseaudio_context_ready()` with no context, and the stream and
//! introspection calls on such a context all return cleanly instead of
//! crashing. A null `name` is refused the same way (`stream_new` returns
//! `None`, `connect_playback` -1), a failed `pa_context_new_with_proplist`
//! skips the callback and the connect instead of passing NULL to them, and a
//! failed `bzalloc()` makes `get_default_id()` return `None`. The temporary
//! `bzalloc()` copy of the device name in `connect_playback()` is not made:
//! libpulse reads the name during the call and keeps no pointer to it.

use core::ffi::CStr;

/// `PA_SUBSCRIPTION_MASK_SINK`: the sink events the monitoring code follows.
pub const SUBSCRIPTION_MASK_SINK: u32 = 1;

/// `PA_OPERATION_RUNNING`: an introspection operation that has not finished.
pub const OPERATION_RUNNING: u32 = 0;

/// `PA_PROP_APPLICATION_NAME`.
pub const PROP_APPLICATION_NAME: &CStr = c"application.name";
/// `PA_PROP_APPLICATION_ICON_NAME`.
pub const PROP_APPLICATION_ICON_NAME: &CStr = c"application.icon_name";
/// `PA_PROP_MEDIA_ROLE`.
pub const PROP_MEDIA_ROLE: &CStr = c"media.role";

/// The application name every context and stream is created with.
pub const APPLICATION_NAME: &CStr = c"OBS";
/// The application icon name every context and stream is created with.
pub const APPLICATION_ICON_NAME: &CStr = c"obs";
/// The media role every context and stream is created with.
pub const MEDIA_ROLE: &CStr = c"production";

/// The name of the shared context.
pub const CONTEXT_NAME: &CStr = c"OBS-Monitor";

/// The device id that stands for the server's default sink.
pub const DEFAULT_ID: &[u8] = b"default";

/// The zero bytes `get_default_id()` keeps after the name it copies
/// (`bzalloc(strlen(name) + 9)`).
pub const DEFAULT_ID_TAIL: usize = 8;

/// The five `pa_context_get_*_info*()` calls of the wrapper.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Request {
    /// `pa_context_get_source_info_list()`.
    SourceInfoList,
    /// `pa_context_get_source_info_by_name()`.
    SourceInfo,
    /// `pa_context_get_sink_info_list()`.
    SinkInfoList,
    /// `pa_context_get_sink_info_by_name()`.
    SinkInfo,
    /// `pa_context_get_server_info()`.
    ServerInfo,
}

/// The C side of the wrapper: its five statics, the mainloop, the context and
/// every `pa_*` call the original makes.
///
/// Every method is one step of the C, taken where the C takes it. Handles are
/// the C pointers and are only handed back; nothing here is created or
/// inspected in Rust.
pub trait Host {
    /// `pa_threaded_mainloop *`.
    type Mainloop: Copy;
    /// `pa_mainloop_api *`.
    type Api: Copy;
    /// `pa_proplist *`.
    type Proplist: Copy;
    /// `pa_context *`.
    type Context: Copy;
    /// `pa_operation *`.
    type Operation: Copy;
    /// `pa_stream *`.
    type Stream: Copy;
    /// `struct pulseaudio_default_output *`.
    type DefaultOutput: Copy;
    /// A `pa_*_cb_t`.
    type Callback: Copy;
    /// The `userdata` a callback was registered with.
    type UserData: Copy;
    /// `pulseaudio_context_failed_cb`.
    type FailedCallback: Copy;
    /// `const pa_sample_spec *`.
    type SampleSpec: Copy;
    /// `const pa_channel_map *`.
    type ChannelMap: Copy;
    /// `const pa_buffer_attr *`.
    type BufferAttr: Copy;
    /// The `char *` `get_default_id()` hands its caller.
    type Buffer: Copy;

    /// `pulseaudio_refs`.
    fn refs(&mut self) -> u64;
    /// Set `pulseaudio_refs`.
    fn set_refs(&mut self, refs: u64);
    /// `pulseaudio_mainloop`.
    fn mainloop(&mut self) -> Option<Self::Mainloop>;
    /// Set `pulseaudio_mainloop`.
    fn set_mainloop(&mut self, mainloop: Option<Self::Mainloop>);
    /// `pulseaudio_context`.
    fn context(&mut self) -> Option<Self::Context>;
    /// Set `pulseaudio_context`.
    fn set_context(&mut self, context: Option<Self::Context>);
    /// Store `pulseaudio_failed_cb` the way the C does: one atomic release.
    fn set_failed_callback(&mut self, callback: Option<Self::FailedCallback>);
    /// `pthread_mutex_lock(&pulseaudio_mutex)`.
    fn mutex_lock(&mut self);
    /// `pthread_mutex_unlock(&pulseaudio_mutex)`.
    fn mutex_unlock(&mut self);

    /// `pa_threaded_mainloop_new()`.
    fn mainloop_new(&mut self) -> Option<Self::Mainloop>;
    /// `pa_threaded_mainloop_start()`.
    fn mainloop_start(&mut self, mainloop: Self::Mainloop);
    /// `pa_threaded_mainloop_stop()`.
    fn mainloop_stop(&mut self, mainloop: Self::Mainloop);
    /// `pa_threaded_mainloop_free()`.
    fn mainloop_free(&mut self, mainloop: Self::Mainloop);
    /// `pa_threaded_mainloop_lock()`.
    fn mainloop_lock(&mut self, mainloop: Self::Mainloop);
    /// `pa_threaded_mainloop_unlock()`.
    fn mainloop_unlock(&mut self, mainloop: Self::Mainloop);
    /// `pa_threaded_mainloop_wait()`.
    fn mainloop_wait(&mut self, mainloop: Self::Mainloop);
    /// `pa_threaded_mainloop_signal()`.
    fn mainloop_signal(&mut self, mainloop: Self::Mainloop, wait_for_accept: bool);
    /// `pa_threaded_mainloop_accept()`.
    fn mainloop_accept(&mut self, mainloop: Self::Mainloop);
    /// `pa_threaded_mainloop_get_api()`.
    fn mainloop_api(&mut self, mainloop: Self::Mainloop) -> Self::Api;

    /// `pa_proplist_new()`.
    fn proplist_new(&mut self) -> Self::Proplist;
    /// `pa_proplist_sets()`.
    fn proplist_set(&mut self, proplist: Self::Proplist, key: &CStr, value: &CStr);
    /// `pa_proplist_free()`.
    fn proplist_free(&mut self, proplist: Self::Proplist);

    /// `pa_context_new_with_proplist()`.
    fn context_new(
        &mut self,
        api: Self::Api,
        name: &CStr,
        proplist: Self::Proplist,
    ) -> Option<Self::Context>;
    /// `pa_context_set_state_callback()`.
    fn context_set_state_callback(&mut self, context: Self::Context);
    /// `pa_context_connect()`, with the C's `PA_CONTEXT_NOAUTOSPAWN`.
    fn context_connect(&mut self, context: Self::Context);
    /// `pa_context_get_state()`, as the `pa_context_state_t` the C compares.
    fn context_state(&mut self, context: Self::Context) -> u32;
    /// `pa_context_disconnect()`.
    fn context_disconnect(&mut self, context: Self::Context);
    /// `pa_context_unref()`.
    fn context_unref(&mut self, context: Self::Context);
    /// `pa_context_set_subscribe_callback()`.
    fn context_set_subscribe_callback(
        &mut self,
        context: Self::Context,
        callback: Self::Callback,
        userdata: Self::UserData,
    );
    /// `pa_context_subscribe()` with `mask` as the `pa_subscription_mask_t`.
    fn context_subscribe_sinks(
        &mut self,
        context: Self::Context,
        mask: u32,
    ) -> Option<Self::Operation>;

    /// The `pa_context_get_*_info*()` call `request` names.
    fn operation_start(
        &mut self,
        context: Self::Context,
        request: Request,
        name: Option<&CStr>,
        callback: Self::Callback,
        userdata: Self::UserData,
    ) -> Option<Self::Operation>;
    /// `pa_operation_get_state()`, as the `pa_operation_state_t` the C checks.
    fn operation_state(&mut self, operation: Self::Operation) -> u32;
    /// `pa_operation_unref()`.
    fn operation_unref(&mut self, operation: Self::Operation);
    /// `pa_operation_cancel()`.
    fn operation_cancel(&mut self, operation: Self::Operation);
    /// `pulseaudio_abandoned`'s answer, false while none is set: whether the
    /// waiting request gives up (obs-rust/obs-studio#7981).
    fn abandoned(&mut self) -> bool;

    /// `pa_stream_new_with_proplist()`.
    fn stream_new(
        &mut self,
        context: Self::Context,
        name: Option<&CStr>,
        spec: Self::SampleSpec,
        map: Self::ChannelMap,
        proplist: Self::Proplist,
    ) -> Option<Self::Stream>;
    /// `pa_stream_connect_playback()`.
    fn stream_connect_playback(
        &mut self,
        stream: Self::Stream,
        device: Option<&CStr>,
        attr: Self::BufferAttr,
        flags: u32,
    ) -> i64;
    /// `pa_stream_set_write_callback()`.
    fn stream_set_write_callback(
        &mut self,
        stream: Self::Stream,
        callback: Self::Callback,
        userdata: Self::UserData,
    );
    /// `pa_stream_set_underflow_callback()`.
    fn stream_set_underflow_callback(
        &mut self,
        stream: Self::Stream,
        callback: Self::Callback,
        userdata: Self::UserData,
    );

    /// `bzalloc(sizeof(struct pulseaudio_default_output))`.
    fn default_output_new(&mut self) -> Option<Self::DefaultOutput>;
    /// `pdo->default_sink_name`, as `pulseaudio_default_devices()` left it.
    fn default_output_name(&mut self, output: Self::DefaultOutput) -> Option<&[u8]>;
    /// `bfree(pdo->default_sink_name)`, then `bfree(pdo)`.
    fn default_output_free(&mut self, output: Self::DefaultOutput);
    /// The `userdata` that finds `pdo` again in `pulseaudio_default_devices()`.
    fn default_output_userdata(&mut self, output: Self::DefaultOutput) -> Self::UserData;
    /// `pulseaudio_default_devices()`, to give to `pa_context_get_server_info()`.
    fn default_devices_callback(&mut self) -> Self::Callback;

    /// `bzalloc(size)`, the buffer `get_default_id()` hands out.
    fn buffer_new(&mut self, size: usize) -> Option<Self::Buffer>;
    /// Fill the buffer `buffer_new()` returned.
    fn buffer_write(&mut self, buffer: Self::Buffer, bytes: &[u8]);
    /// The bytes of such a buffer, up to its `NUL`.
    fn buffer_read(&mut self, buffer: Self::Buffer) -> &[u8];
    /// `bfree(buffer)`.
    fn buffer_free(&mut self, buffer: Self::Buffer);
}

/// The proplist every context and every stream is created with.
fn properties<H: Host>(host: &mut H) -> H::Proplist {
    let proplist = host.proplist_new();

    host.proplist_set(proplist, PROP_APPLICATION_NAME, APPLICATION_NAME);
    host.proplist_set(proplist, PROP_APPLICATION_ICON_NAME, APPLICATION_ICON_NAME);
    host.proplist_set(proplist, PROP_MEDIA_ROLE, MEDIA_ROLE);

    proplist
}

/// `pulseaudio_init_context()`: create the context, or replace a terminal one.
fn init_context<H: Host>(host: &mut H) {
    lock(host);

    if let Some(context) = host.context() {
        if crate::pulse_monitor::context_good(host.context_state(context)) {
            unlock(host);
            return;
        }
        // Retire the terminal context even while monitors own stream objects.
        host.context_disconnect(context);
        host.context_unref(context);
    }

    let Some(mainloop) = host.mainloop() else {
        unlock(host);
        return;
    };
    let proplist = properties(host);
    let api = host.mainloop_api(mainloop);
    let context = host.context_new(api, CONTEXT_NAME, proplist);
    host.set_context(context);
    if let Some(context) = context {
        host.context_set_state_callback(context);
        host.context_connect(context);
    }
    host.proplist_free(proplist);

    unlock(host);
}

/// `pulseaudio_context_ready()`: the context, once it is ready to be used.
fn ready_context<H: Host>(host: &mut H) -> Option<H::Context> {
    lock(host);

    let Some(context) = host.context() else {
        unlock(host);
        return None;
    };
    if !crate::pulse_monitor::context_good(host.context_state(context)) {
        unlock(host);
        return None;
    }

    // A context can fail while it connects (the server went away again).
    loop {
        let state = host.context_state(context);
        if state == crate::pulse_monitor::CONTEXT_READY {
            break;
        }
        if !crate::pulse_monitor::context_good(state) {
            unlock(host);
            return None;
        }
        wait(host);
    }

    unlock(host);
    Some(context)
}

/// `pulseaudio_init()`.
pub fn init<H: Host>(host: &mut H) -> i64 {
    host.mutex_lock();

    if host.refs() == 0 {
        let mainloop = host.mainloop_new();
        host.set_mainloop(mainloop);
        if let Some(mainloop) = mainloop {
            host.mainloop_start(mainloop);
        }
    }

    init_context(host);
    let refs = host.refs();
    host.set_refs(refs.wrapping_add(1));

    host.mutex_unlock();

    0
}

/// `pulseaudio_unref()`.
pub fn unref<H: Host>(host: &mut H) {
    host.mutex_lock();

    let refs = host.refs().wrapping_sub(1);
    host.set_refs(refs);
    if refs == 0 {
        lock(host);
        if let Some(context) = host.context() {
            host.context_disconnect(context);
            host.context_unref(context);
            host.set_context(None);
        }
        unlock(host);

        if let Some(mainloop) = host.mainloop() {
            host.mainloop_stop(mainloop);
            host.mainloop_free(mainloop);
            host.set_mainloop(None);
        }
    }

    host.mutex_unlock();
}

/// `pulseaudio_context_good()`.
#[must_use]
pub fn context_good<H: Host>(host: &mut H) -> bool {
    host.mutex_lock();

    let good = match (host.mainloop(), host.context()) {
        (Some(_), Some(context)) => {
            lock(host);
            let good = crate::pulse_monitor::context_good(host.context_state(context));
            unlock(host);
            good
        }
        _ => false,
    };

    host.mutex_unlock();
    good
}

/// `pulseaudio_set_context_failed_callback()`.
pub fn set_context_failed_callback<H: Host>(host: &mut H, callback: Option<H::FailedCallback>) {
    host.set_failed_callback(callback);
}

/// `pulseaudio_lock()`.
pub fn lock<H: Host>(host: &mut H) {
    if let Some(mainloop) = host.mainloop() {
        host.mainloop_lock(mainloop);
    }
}

/// `pulseaudio_unlock()`.
pub fn unlock<H: Host>(host: &mut H) {
    if let Some(mainloop) = host.mainloop() {
        host.mainloop_unlock(mainloop);
    }
}

/// `pulseaudio_wait()`.
pub fn wait<H: Host>(host: &mut H) {
    if let Some(mainloop) = host.mainloop() {
        host.mainloop_wait(mainloop);
    }
}

/// `pulseaudio_signal()`.
pub fn signal<H: Host>(host: &mut H, wait_for_accept: bool) {
    if let Some(mainloop) = host.mainloop() {
        host.mainloop_signal(mainloop, wait_for_accept);
    }
}

/// `pulseaudio_accept()`.
pub fn accept<H: Host>(host: &mut H) {
    if let Some(mainloop) = host.mainloop() {
        host.mainloop_accept(mainloop);
    }
}

/// `pulseaudio_context_ready()`: 0 when the context is ready, -1 otherwise.
pub fn context_ready<H: Host>(host: &mut H) -> i64 {
    ready_context(host).map_or(-1, |_| 0)
}

/// One `pa_context_get_*_info*()` call: wait for the context, start the
/// operation and wait for it to finish.
fn request<H: Host>(
    host: &mut H,
    request: Request,
    name: Option<&CStr>,
    callback: H::Callback,
    userdata: H::UserData,
) -> i64 {
    let Some(context) = ready_context(host) else {
        return -1;
    };

    lock(host);

    let Some(operation) = host.operation_start(context, request, name, callback, userdata) else {
        unlock(host);
        return -1;
    };
    let answered = wait_for(host, operation);

    unlock(host);

    if answered { 0 } else { -1 }
}

/// `pulseaudio_wait_for()`: waits, with the mainloop locked, until the server
/// answers, or until the caller gives the request up: then it is cancelled,
/// so that no late answer reaches the caller's data (obs-rust/obs-studio#7981).
fn wait_for<H: Host>(host: &mut H, operation: H::Operation) -> bool {
    while host.operation_state(operation) == OPERATION_RUNNING {
        if host.abandoned() {
            host.operation_cancel(operation);
            host.operation_unref(operation);
            return false;
        }
        wait(host);
    }
    host.operation_unref(operation);
    true
}

/// `pulseaudio_wake_waiters()`: wakes every waiting request, so that it asks
/// the abandoned callback again. Nothing while there is no mainloop.
pub fn wake_waiters<H: Host>(host: &mut H) {
    host.mutex_lock();
    if let Some(mainloop) = host.mainloop() {
        host.mainloop_lock(mainloop);
        host.mainloop_signal(mainloop, false);
        host.mainloop_unlock(mainloop);
    }
    host.mutex_unlock();
}

/// `pulseaudio_get_source_info_list()`.
pub fn get_source_info_list<H: Host>(
    host: &mut H,
    callback: H::Callback,
    userdata: H::UserData,
) -> i64 {
    request(host, Request::SourceInfoList, None, callback, userdata)
}

/// `pulseaudio_get_source_info()`.
pub fn get_source_info<H: Host>(
    host: &mut H,
    callback: H::Callback,
    name: Option<&CStr>,
    userdata: H::UserData,
) -> i64 {
    request(host, Request::SourceInfo, name, callback, userdata)
}

/// `pulseaudio_get_sink_info_list()`.
pub fn get_sink_info_list<H: Host>(
    host: &mut H,
    callback: H::Callback,
    userdata: H::UserData,
) -> i64 {
    request(host, Request::SinkInfoList, None, callback, userdata)
}

/// `pulseaudio_get_sink_info()`.
pub fn get_sink_info<H: Host>(
    host: &mut H,
    callback: H::Callback,
    name: Option<&CStr>,
    userdata: H::UserData,
) -> i64 {
    request(host, Request::SinkInfo, name, callback, userdata)
}

/// `pulseaudio_get_server_info()`.
pub fn get_server_info<H: Host>(host: &mut H, callback: H::Callback, userdata: H::UserData) -> i64 {
    request(host, Request::ServerInfo, None, callback, userdata)
}

/// `pulseaudio_stream_new()`.
pub fn stream_new<H: Host>(
    host: &mut H,
    name: Option<&CStr>,
    spec: H::SampleSpec,
    map: H::ChannelMap,
) -> Option<H::Stream> {
    let context = ready_context(host)?;

    lock(host);

    let proplist = properties(host);
    let stream = host.stream_new(context, name, spec, map, proplist);
    host.proplist_free(proplist);

    unlock(host);
    stream
}

/// `pulseaudio_connect_playback()`.
pub fn connect_playback<H: Host>(
    host: &mut H,
    stream: H::Stream,
    name: Option<&CStr>,
    attr: H::BufferAttr,
    flags: u32,
) -> i64 {
    if ready_context(host).is_none() {
        return -1;
    }

    let Some(name) = name else {
        return -1;
    };

    lock(host);
    let ret = host.stream_connect_playback(stream, Some(name), attr, flags);
    unlock(host);

    ret
}

/// `pulseaudio_write_callback()`.
pub fn write_callback<H: Host>(
    host: &mut H,
    stream: H::Stream,
    callback: H::Callback,
    userdata: H::UserData,
) {
    if ready_context(host).is_none() {
        return;
    }

    lock(host);
    host.stream_set_write_callback(stream, callback, userdata);
    unlock(host);
}

/// `pulseaudio_set_underflow_callback()`.
pub fn set_underflow_callback<H: Host>(
    host: &mut H,
    stream: H::Stream,
    callback: H::Callback,
    userdata: H::UserData,
) {
    if ready_context(host).is_none() {
        return;
    }

    lock(host);
    host.stream_set_underflow_callback(stream, callback, userdata);
    unlock(host);
}

/// `pulseaudio_subscribe_sinks()`.
pub fn subscribe_sinks<H: Host>(host: &mut H, callback: H::Callback, userdata: H::UserData) -> i64 {
    let Some(context) = ready_context(host) else {
        return -1;
    };

    lock(host);
    host.context_set_subscribe_callback(context, callback, userdata);
    let operation = host.context_subscribe_sinks(context, SUBSCRIPTION_MASK_SINK);
    if let Some(operation) = operation {
        host.operation_unref(operation);
    }
    unlock(host);

    if operation.is_some() { 0 } else { -1 }
}

/// `get_default_id()`: the caller's `char *`, freed with `bfree()`.
pub fn get_default_id<H: Host>(host: &mut H) -> Option<H::Buffer> {
    init(host);
    let output = host.default_output_new();
    let Some(output) = output else {
        unref(host);
        return None;
    };
    let callback = host.default_devices_callback();
    let userdata = host.default_output_userdata(output);
    get_server_info(host, callback, userdata);

    let name = host.default_output_name(output).map(<[u8]>::to_vec);
    let buffer = match name.as_deref() {
        None | Some(b"") => host.buffer_new(1),
        Some(name) => {
            let mut bytes = name.to_vec();
            bytes.resize(name.len() + DEFAULT_ID_TAIL + 1, 0);
            let buffer = host.buffer_new(bytes.len());
            buffer.inspect(|buffer| host.buffer_write(*buffer, &bytes))
        }
    };

    host.default_output_free(output);
    unref(host);

    buffer
}

/// `devices_match()`.
#[must_use]
pub fn devices_match<H: Host>(host: &mut H, id1: Option<&[u8]>, id2: Option<&[u8]>) -> bool {
    let (Some(id1), Some(id2)) = (id1, id2) else {
        return false;
    };

    let buffer = if id1 == DEFAULT_ID || id2 == DEFAULT_ID {
        get_default_id(host)
    } else {
        None
    };
    let name_default = buffer.map(|buffer| host.buffer_read(buffer).to_vec());

    let matched = crate::pulse_format::devices_match(Some(id1), Some(id2), name_default.as_deref());
    if let Some(buffer) = buffer {
        host.buffer_free(buffer);
    }
    matched
}
