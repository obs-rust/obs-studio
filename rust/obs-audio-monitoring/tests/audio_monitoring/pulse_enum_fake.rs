//! The fake host the `pulse_enum_devices` Tier 1 and Tier 3 tests drive:
//! every method of [`Host`] is a field or a recording double, so a test can
//! see the order the core asks for the C's steps in ([`Fake::trace`]), the
//! strings the caller's callback was handed ([`Fake::callbacks`]) and the
//! sinks the server reports ([`Fake::sinks`]).
//!
//! The trace names are the vocabulary the C oracle
//! (`rust/obs-c-oracle/oracle/pulse_enum_devices.c`) records too, so the
//! parity test compares the two traces as they are. Only calls go into it:
//! the C cannot record a field write, so neither side records `ecb->cont`
//! assignment — the callback log carries the same information.
//!
//! The fake plays the part of both the wrapper and libpulse: `init()`,
//! `get_sink_info_list()`, `unref()` and `signal()` record the step, and
//! `get_sink_info_list()` delivers one [`pulse_enum_devices::output_info()`]
//! event per sink and then the end of the list, as libpulse does inside the
//! wrapper's request before it returns.

use std::ffi::{CStr, CString};

use obs_audio_monitoring::pulse_enum_devices::{self, Host};

/// One sink the fake server reports: the description and name
/// `pa_context_get_sink_info_list()` hands the callback. `None` is the C's
/// NULL.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sink {
    /// `i->description`.
    pub description: Option<String>,
    /// `i->name`.
    pub name: Option<String>,
}

/// The fake host: the wrapper's scripted server and the enumeration's
/// callback state (`struct enum_cb`).
#[derive(Clone, Debug)]
pub struct Fake {
    /// Every step and callback the core asked for, in order.
    pub trace: Vec<String>,
    /// Every call to the caller's callback, with the two strings it was
    /// handed (`None` for the C's NULL).
    pub callbacks: Vec<(Option<String>, Option<String>)>,
    /// The sinks `get_sink_info_list()` reports, in order, before the end of
    /// the list.
    pub sinks: Vec<Sink>,
    /// Whether the sink list request delivers events: `false` is a wrapper
    /// whose context never became ready, where the request returns -1 with no
    /// libpulse call and no callback.
    pub delivers_events: bool,
    /// What the caller's callback answers (`ecb->cb(...)`).
    pub callback_continue: bool,
    /// `ecb->cont`: whether the callback may run for the next event. The C
    /// starts it at 1.
    pub cont: bool,
}

impl Default for Fake {
    fn default() -> Self {
        Self {
            trace: Vec::new(),
            callbacks: Vec::new(),
            sinks: vec![
                Sink {
                    description: Some("Speakers".to_owned()),
                    name: Some("alsa_output.speakers".to_owned()),
                },
                Sink {
                    description: Some("Headphones".to_owned()),
                    name: Some("alsa_output.headphones".to_owned()),
                },
            ],
            delivers_events: true,
            callback_continue: true,
            cont: true,
        }
    }
}

impl Fake {
    /// The default fake: two sinks, every event delivered, the callback
    /// asking to continue.
    pub fn new() -> Self {
        Self::default()
    }
}

/// The C string as the trace spells it: `(null)` for NULL.
fn trace_text(text: Option<&CStr>) -> String {
    text.map_or_else(|| "(null)".to_owned(), |s| s.to_string_lossy().into_owned())
}

/// The C string as the callback log stores it: `None` for NULL.
fn callback_text(text: Option<&CStr>) -> Option<String> {
    text.map(|s| s.to_string_lossy().into_owned())
}

/// A string for `CString`, or `None` when it contains an interior NUL.
fn c_string(text: &str) -> Option<CString> {
    CString::new(text).ok()
}

impl Host for Fake {
    fn init(&mut self) {
        self.trace.push("init".to_owned());
    }

    fn get_sink_info_list(&mut self) {
        self.trace.push("get_sink_info_list".to_owned());
        if !self.delivers_events {
            return;
        }
        let sinks = self.sinks.clone();
        for sink in &sinks {
            let description = sink.description.as_deref().and_then(c_string);
            let name = sink.name.as_deref().and_then(c_string);
            pulse_enum_devices::output_info(self, false, description.as_deref(), name.as_deref());
        }
        pulse_enum_devices::output_info(self, true, None, None);
    }

    fn unref(&mut self) {
        self.trace.push("unref".to_owned());
    }

    fn signal(&mut self) {
        self.trace.push("signal".to_owned());
    }

    fn cont(&self) -> bool {
        self.cont
    }

    fn set_cont(&mut self, cont: bool) {
        self.cont = cont;
    }

    fn call_callback(&mut self, description: Option<&CStr>, name: Option<&CStr>) -> bool {
        self.trace.push(format!(
            "callback:{}:{}",
            trace_text(description),
            trace_text(name)
        ));
        self.callbacks
            .push((callback_text(description), callback_text(name)));
        self.callback_continue
    }
}
