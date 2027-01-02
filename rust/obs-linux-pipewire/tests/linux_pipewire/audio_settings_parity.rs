//! Tier 3 for the devices an audio stream lists and the settings it takes:
//! the Rust against the original device list
//! (`obs-c-oracle/legacy/linux-pipewire-audio-nodes.h`) and update callbacks
//! (`obs-c-oracle/legacy/linux-pipewire-audio-settings.h`).

use std::ffi::{CStr, CString, c_char};
use std::ptr;
use std::sync::Mutex;

use obs_linux_pipewire::audio_settings::{Nodes, channels, matches_direction, mix, pick_label};
use proptest::prelude::*;

/// `struct pw_audio_node_list`, opaque here.
#[repr(C)]
struct List {
    _private: [u8; 0],
}

/// `struct oracle_pw_settings_in`.
#[repr(C)]
struct SettingsIn {
    device_id: *const c_char,
    channels: i64,
    quantum: i64,
    mix_idx: i64,
    use_monitoring: bool,
}

/// `struct oracle_pw_settings_out`.
#[repr(C)]
struct SettingsOut {
    channels: u32,
    quantum: i64,
    mix_idx: u64,
    use_monitoring: bool,
    stopped: bool,
    started: bool,
    device_id: [c_char; 64],
}

unsafe extern "C" {
    fn oracle_pipewire_audio_node_matches(media_class: *const c_char, for_output: bool) -> bool;
    fn oracle_pipewire_audio_node_label(
        description: *const c_char,
        nick: *const c_char,
        name: *const c_char,
    ) -> *const c_char;
    fn oracle_pipewire_audio_nodes_new() -> *mut List;
    fn oracle_pipewire_audio_nodes_add(
        list: *mut List,
        name: *const c_char,
        description: *const c_char,
        nick: *const c_char,
        media_class: *const c_char,
        for_output: bool,
    ) -> bool;
    fn oracle_pipewire_audio_nodes_count(list: *const List) -> usize;
    fn oracle_pipewire_audio_nodes_id(list: *const List, i: usize) -> *const c_char;
    fn oracle_pipewire_audio_nodes_label(list: *const List, i: usize) -> *const c_char;
    fn oracle_pipewire_audio_nodes_free(list: *mut List);
    fn oracle_pipewire_audio_capture_update(input: *const SettingsIn, out: *mut SettingsOut);
    fn oracle_pipewire_audio_output_update(input: *const SettingsIn, out: *mut SettingsOut);
}

/// The update oracle's stand-ins are global.
static ORACLE: Mutex<()> = Mutex::new(());

fn lock() -> std::sync::MutexGuard<'static, ()> {
    ORACLE
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn raw(s: Option<&CStr>) -> *const c_char {
    s.map_or(ptr::null(), CStr::as_ptr)
}

/// # Safety
///
/// `p` is a NUL-terminated string that outlives the returned one.
unsafe fn owned(p: *const c_char) -> CString {
    // SAFETY: the oracle hands out NUL-terminated strings.
    unsafe { CStr::from_ptr(p) }.to_owned()
}

fn c_matches(media_class: Option<&CStr>, for_output: bool) -> bool {
    // SAFETY: NULL or a NUL-terminated string.
    unsafe { oracle_pipewire_audio_node_matches(raw(media_class), for_output) }
}

fn c_label(desc: Option<&CStr>, nick: Option<&CStr>, name: Option<&CStr>) -> CString {
    // SAFETY: NULL or NUL-terminated strings; the label is one of them, or a
    // literal.
    unsafe {
        owned(oracle_pipewire_audio_node_label(
            raw(desc),
            raw(nick),
            raw(name),
        ))
    }
}

/// A node the server announces: name, description, nick, media class.
type Announce = (
    Option<CString>,
    Option<CString>,
    Option<CString>,
    Option<CString>,
);

/// The ids and labels the original list ends with, and what each add
/// returned.
fn c_list(for_output: bool, nodes: &[Announce]) -> (Vec<bool>, Vec<(CString, CString)>) {
    // SAFETY: the list is the oracle's, used only here and freed at the end;
    // the strings are NULL or NUL-terminated.
    unsafe {
        let list = oracle_pipewire_audio_nodes_new();
        assert!(!list.is_null());
        let added = nodes
            .iter()
            .map(|(name, desc, nick, class)| {
                oracle_pipewire_audio_nodes_add(
                    list,
                    raw(name.as_deref()),
                    raw(desc.as_deref()),
                    raw(nick.as_deref()),
                    raw(class.as_deref()),
                    for_output,
                )
            })
            .collect();
        let items = (0..oracle_pipewire_audio_nodes_count(list))
            .map(|i| {
                (
                    owned(oracle_pipewire_audio_nodes_id(list, i)),
                    owned(oracle_pipewire_audio_nodes_label(list, i)),
                )
            })
            .collect();
        oracle_pipewire_audio_nodes_free(list);
        (added, items)
    }
}

fn rust_list(for_output: bool, nodes: &[Announce]) -> (Vec<bool>, Vec<(CString, CString)>) {
    let mut list = Nodes::new(for_output);
    let added = nodes
        .iter()
        .map(|(name, desc, nick, class)| {
            list.add(
                name.as_deref(),
                desc.as_deref(),
                nick.as_deref(),
                class.as_deref(),
            )
        })
        .collect();
    let items = list
        .items()
        .iter()
        .map(|n| (n.id.clone(), n.label.clone()))
        .collect();
    (added, items)
}

fn settings(channels: i64, quantum: i64, mix_idx: i64) -> SettingsIn {
    SettingsIn {
        device_id: c"alsa_input.usb".as_ptr(),
        channels,
        quantum,
        mix_idx,
        use_monitoring: true,
    }
}

fn c_update(output: bool, input: &SettingsIn) -> SettingsOut {
    let _guard = lock();
    let mut out = SettingsOut {
        channels: 0,
        quantum: 0,
        mix_idx: 0,
        use_monitoring: false,
        stopped: false,
        started: false,
        device_id: [0; 64],
    };
    // SAFETY: both point at live values; the oracle's globals are locked.
    unsafe {
        if output {
            oracle_pipewire_audio_output_update(input, &mut out);
        } else {
            oracle_pipewire_audio_capture_update(input, &mut out);
        }
    }
    out
}

fn check_settings(channels_raw: i64, quantum: i64, mix_raw: i64) {
    let input = settings(channels_raw, quantum, mix_raw);
    let cap = c_update(false, &input);
    assert_eq!(
        cap.channels,
        channels(channels_raw),
        "capture {channels_raw}"
    );
    assert_eq!(cap.quantum, quantum);
    assert!(cap.stopped && cap.started);
    let out = c_update(true, &input);
    assert_eq!(
        out.channels,
        channels(channels_raw),
        "output {channels_raw}"
    );
    assert_eq!(
        usize::try_from(out.mix_idx).ok(),
        Some(mix(mix_raw)),
        "{mix_raw}"
    );
    assert!(out.use_monitoring);
}

const CLASSES: [&CStr; 12] = [
    c"Audio/Source",
    c"Audio/Source/Virtual",
    c"Audio/Sink",
    c"Audio/Sink/Virtual",
    c"Audio/Duplex",
    c"Audio/Duplex/Extra",
    c"Audio/Sourc",
    c"Audio/Sin",
    c"Audio/Duple",
    c"Video/Source",
    c"Stream/Output/Audio",
    c"",
];

#[test]
fn the_media_classes_match_the_original() {
    for class in CLASSES.iter().copied().map(Some).chain([None]) {
        for for_output in [false, true] {
            assert_eq!(
                matches_direction(class, for_output),
                c_matches(class, for_output),
                "{class:?} {for_output}"
            );
        }
    }
}

#[test]
fn the_labels_match_the_original() {
    let choices = [None, Some(c""), Some(c"a")];
    for desc in choices {
        for nick in [None, Some(c""), Some(c"b")] {
            for name in [None, Some(c""), Some(c"c")] {
                assert_eq!(
                    pick_label(desc, nick, name),
                    c_label(desc, nick, name).as_c_str(),
                    "{desc:?} {nick:?} {name:?}"
                );
            }
        }
    }
}

#[test]
fn a_device_list_matches_the_original() {
    let some = |s: &CStr| Some(s.to_owned());
    let nodes: Vec<Announce> = vec![
        (
            some(c"alsa_input.usb"),
            some(c"Scarlett 2i2"),
            some(c"2i2"),
            some(c"Audio/Source"),
        ),
        (
            some(c"alsa_input.usb"),
            some(c"Other"),
            None,
            some(c"Audio/Source"),
        ),
        (
            some(c"alsa_output.usb"),
            some(c"Speakers"),
            None,
            some(c"Audio/Sink"),
        ),
        (
            some(c"pw_duplex.1"),
            None,
            some(c"Duplex"),
            some(c"Audio/Duplex"),
        ),
        (some(c"default"), some(c"Shadow"), None, some(c"Audio/Sink")),
        (None, some(c"No name"), None, some(c"Audio/Source")),
        (some(c""), some(c"Empty"), None, some(c"Audio/Sink")),
        (some(c"bare"), None, None, None),
        (some(c"mic"), some(c""), some(c""), some(c"Audio/Source")),
    ];
    for for_output in [false, true] {
        assert_eq!(rust_list(for_output, &nodes), c_list(for_output, &nodes));
    }
}

#[test]
fn the_settings_match_the_original() {
    for raw in [i64::MIN, -1, 0, 1, 2, 5, 6, 7, 8, 9, 64, i64::MAX] {
        check_settings(raw, 256, raw);
    }
}

/// A short string of a few letters, so that names repeat.
fn name() -> impl Strategy<Value = Option<CString>> {
    prop::option::of("[ad-f]{0,2}".prop_map(|s| CString::new(s).unwrap_or_default()))
}

fn class() -> impl Strategy<Value = Option<CString>> {
    prop::option::of((0..CLASSES.len()).prop_map(|i| CLASSES[i].to_owned()))
}

proptest! {
    #[test]
    fn any_device_list_matches_the_original(
        for_output in any::<bool>(),
        nodes in prop::collection::vec((name(), name(), name(), class()), 0..40),
    ) {
        prop_assert_eq!(rust_list(for_output, &nodes), c_list(for_output, &nodes));
    }

    #[test]
    fn any_settings_match_the_original(
        channels_raw in prop_oneof![any::<i64>(), -2i64..12],
        mix_raw in prop_oneof![any::<i64>(), -2i64..9],
    ) {
        check_settings(channels_raw, 128, mix_raw);
    }
}
