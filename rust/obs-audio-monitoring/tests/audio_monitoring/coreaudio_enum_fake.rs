//! The fake host the `coreaudio_enum_devices` Tier 1 and Tier 3 tests drive:
//! every method of [`Host`] is a knob or a recording double, so a test can see
//! the order the core asks for the enumeration's steps in ([`Fake::trace`]),
//! the names and ids the callback was given ([`Fake::callbacks`]) and what
//! `devices_match()` or `get_desktop_default_id()` answered.
//!
//! The trace names are the vocabulary the C oracle
//! (`rust/obs-c-oracle/oracle/coreaudio_enum_devices.c`) records too, so the
//! parity test compares the two traces as they are. Only calls go into it:
//! `malloc()`, `free()` and reading a device out of the id buffer are not
//! calls the C oracle can record, so neither side records them, and the
//! strings the callback receives are compared as values.

use obs_audio_monitoring::coreaudio_enum_devices::{
    Host, devices_match, enumerate_devices, get_desktop_default_id,
};

/// `AudioDeviceID`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Device(pub u32);

/// Which CFString of a device a handle names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Uid,
    Name,
}

impl Kind {
    fn as_str(self) -> &'static str {
        match self {
            Kind::Uid => "uid",
            Kind::Name => "name",
        }
    }
}

/// `CFStringRef`: a device's UID or name CFString.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CfString {
    device: usize,
    kind: Kind,
}

/// An allocated C string (`char *`), held in [`Fake::strings`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CString(usize);

/// The buffer `malloc(size)` returned, held in [`Fake::buffers`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ids(usize);

/// One device in the fake CoreAudio world.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeviceSpec {
    /// The `AudioDeviceID`.
    pub id: u32,
    /// The UID string.
    pub uid: &'static str,
    /// The name string.
    pub name: &'static str,
    /// The output stream list's byte size (`kAudioDevicePropertyStreams`).
    pub stream_bytes: u32,
    /// The UID property call fails.
    pub uid_fails: bool,
    /// The name property call fails.
    pub name_fails: bool,
    /// Converting the UID CFString to UTF-8 fails.
    pub uid_convert_fails: bool,
    /// Converting the name CFString to UTF-8 fails.
    pub name_convert_fails: bool,
}

impl DeviceSpec {
    pub fn new(id: u32, uid: &'static str, name: &'static str, stream_bytes: u32) -> Self {
        Self {
            id,
            uid,
            name,
            stream_bytes,
            uid_fails: false,
            name_fails: false,
            uid_convert_fails: false,
            name_convert_fails: false,
        }
    }
}

/// The fake host. Its public fields are the knobs a test turns; everything
/// the core did lands in [`Fake::trace`] and [`Fake::callbacks`].
#[derive(Debug)]
pub struct Fake {
    /// Every step the core asked for, in order. The C oracle records the
    /// same names; a callback is `"callback:<name>:<id>"`.
    pub trace: Vec<String>,
    /// The `(name, id)` pairs the callback was given.
    pub callbacks: Vec<(String, String)>,
    /// Every device known to the fake HAL, whether listed or not.
    pub world: Vec<DeviceSpec>,
    /// The ids `device_list_size()` reports and `get_device_list()` writes.
    pub listed: Vec<u32>,
    /// `AudioObjectGetPropertyDataSize` for the device list fails.
    pub list_size_fails: bool,
    /// `AudioObjectGetPropertyData` for the device list fails.
    pub list_data_fails: bool,
    /// The default output device's id.
    pub default_output_id: u32,
    /// `AudioObjectGetPropertyData` for the default output device fails.
    pub default_output_fails: bool,
    /// The default system output device's id.
    pub system_output_id: u32,
    /// `AudioObjectGetPropertyData` for the default system output device
    /// fails.
    pub system_output_fails: bool,
    /// What the caller's callback returns: `true` keeps walking, `false`
    /// stops.
    pub callback_continue: bool,
    strings: Vec<Vec<u8>>,
    freed: Vec<bool>,
    buffers: Vec<Vec<u32>>,
    buffers_freed: Vec<bool>,
}

impl Default for Fake {
    /// The world the C oracle's default host runs in: three known devices
    /// (two ordinary and one virtual), the first two listed, the first
    /// device the default output and system output, every call succeeds and
    /// the callback keeps walking.
    fn default() -> Self {
        Self {
            trace: Vec::new(),
            callbacks: Vec::new(),
            world: vec![
                DeviceSpec::new(10, "uid-0", "Speakers", 16),
                DeviceSpec::new(11, "uid-1", "Headphones", 16),
                DeviceSpec::new(12, "BlackHole-2ch", "BlackHole 2ch", 16),
            ],
            listed: vec![10, 11],
            list_size_fails: false,
            list_data_fails: false,
            default_output_id: 10,
            default_output_fails: false,
            system_output_id: 10,
            system_output_fails: false,
            callback_continue: true,
            strings: Vec::new(),
            freed: Vec::new(),
            buffers: Vec::new(),
            buffers_freed: Vec::new(),
        }
    }
}

impl Fake {
    pub fn new() -> Self {
        Self::default()
    }

    fn record(&mut self, event: &str) {
        self.trace.push(event.to_owned());
    }

    fn device_index(&self, id: u32) -> Option<usize> {
        self.world.iter().position(|device| device.id == id)
    }

    fn alloc_string(&mut self, bytes: &[u8]) -> CString {
        let index = self.strings.len();
        self.strings.push(bytes.to_vec());
        self.freed.push(false);
        CString(index)
    }

    /// Allocate a C string without recording a call: for a test that starts
    /// with an id already set, as the C driver does.
    pub fn alloc_untraced(&mut self, bytes: &[u8]) -> CString {
        self.alloc_string(bytes)
    }
}

impl Host for Fake {
    type Device = Device;
    type CfString = CfString;
    type CString = CString;
    type Ids = Ids;

    fn device_streams_size(&mut self, device: Device) -> u32 {
        self.record(&format!("streams_size:{}", device.0));
        self.device_index(device.0)
            .map_or(0, |index| self.world[index].stream_bytes)
    }

    fn device_uid(&mut self, device: Device) -> (i32, Option<CfString>) {
        self.record(&format!("get_uid:{}", device.0));
        match self.device_index(device.0) {
            Some(index) if !self.world[index].uid_fails => (
                0,
                Some(CfString {
                    device: index,
                    kind: Kind::Uid,
                }),
            ),
            _ => (-1, None),
        }
    }

    fn device_name(&mut self, device: Device) -> (i32, Option<CfString>) {
        self.record(&format!("get_name:{}", device.0));
        match self.device_index(device.0) {
            Some(index) if !self.world[index].name_fails => (
                0,
                Some(CfString {
                    device: index,
                    kind: Kind::Name,
                }),
            ),
            _ => (-1, None),
        }
    }

    fn device_list_size(&mut self) -> (i32, u32) {
        self.record("device_list_size");
        if self.list_size_fails {
            (-1, 0)
        } else {
            (0, (self.listed.len() * 4) as u32)
        }
    }

    fn malloc(&mut self, size: u32) -> Option<Ids> {
        let index = self.buffers.len();
        self.buffers.push(vec![0; (size / 4) as usize]);
        self.buffers_freed.push(false);
        Some(Ids(index))
    }

    fn get_device_list(&mut self, ids: Ids, size: &mut u32) -> i32 {
        self.record("device_list");
        if self.list_data_fails {
            return -1;
        }
        let listed = self.listed.clone();
        let buffer = &mut self.buffers[ids.0];
        buffer.clear();
        buffer.extend_from_slice(&listed);
        *size = (listed.len() * 4) as u32;
        0
    }

    fn device_at(&mut self, ids: Ids, index: u32) -> Device {
        Device(
            self.buffers[ids.0]
                .get(index as usize)
                .copied()
                .unwrap_or(0),
        )
    }

    fn free_ids(&mut self, ids: Ids) {
        self.buffers_freed[ids.0] = true;
    }

    fn default_output_device(&mut self) -> (i32, Device) {
        self.record("default_output");
        if self.default_output_fails {
            (-1, Device(0))
        } else {
            (0, Device(self.default_output_id))
        }
    }

    fn system_output_device(&mut self) -> (i32, Device) {
        self.record("system_output");
        if self.system_output_fails {
            (-1, Device(0))
        } else {
            (0, Device(self.system_output_id))
        }
    }

    fn copy_cstr(&mut self, cfstr: CfString) -> Option<CString> {
        self.record(&format!("copy_cstr:{}", cfstr.kind.as_str()));
        let device = &self.world[cfstr.device];
        let (bytes, fails) = match cfstr.kind {
            Kind::Uid => (device.uid.as_bytes().to_vec(), device.uid_convert_fails),
            Kind::Name => (device.name.as_bytes().to_vec(), device.name_convert_fails),
        };
        if fails {
            None
        } else {
            Some(self.alloc_string(&bytes))
        }
    }

    fn cf_release(&mut self, cfstr: CfString) {
        self.record(&format!("cf_release:{}", cfstr.kind.as_str()));
    }

    fn success(&mut self, stat: i32, _func: &str, _call: &str) -> bool {
        if stat == 0 {
            true
        } else {
            self.record("blog");
            false
        }
    }

    fn log_conversion(&mut self, _func: &str, _what: &str) {
        self.record("blog");
    }

    fn bstrdup(&mut self, text: CString) -> Option<CString> {
        let bytes = self.cstr_bytes(text).to_vec();
        let shown = String::from_utf8_lossy(&bytes).into_owned();
        self.record(&format!("bstrdup:{shown}"));
        Some(self.alloc_string(&bytes))
    }

    fn bzalloc(&mut self, size: u32) -> Option<CString> {
        self.record(&format!("bzalloc:{size}"));
        Some(self.alloc_string(&[]))
    }

    fn bfree(&mut self, ptr: Option<CString>) {
        match ptr {
            None => self.record("bfree:null"),
            Some(s) => {
                assert!(!self.freed[s.0], "double free");
                self.freed[s.0] = true;
                let shown = String::from_utf8_lossy(&self.strings[s.0]).into_owned();
                self.record(&format!("bfree:{shown}"));
            }
        }
    }

    fn cstr_bytes(&self, s: CString) -> &[u8] {
        &self.strings[s.0]
    }

    fn call_callback(&mut self, name: CString, id: CString) -> bool {
        let name = String::from_utf8_lossy(self.cstr_bytes(name)).into_owned();
        let id = String::from_utf8_lossy(self.cstr_bytes(id)).into_owned();
        self.record(&format!("callback:{name}:{id}"));
        self.callbacks.push((name, id));
        self.callback_continue
    }
}

fn trace(fake: &Fake) -> Vec<&str> {
    fake.trace.iter().map(String::as_str).collect()
}

#[test]
fn enumerates_output_devices_in_order() {
    let mut fake = Fake::new();
    enumerate_devices(&mut fake);

    assert_eq!(
        fake.callbacks,
        vec![
            ("Speakers".to_owned(), "uid-0".to_owned()),
            ("Headphones".to_owned(), "uid-1".to_owned()),
        ]
    );
    assert_eq!(
        trace(&fake),
        vec![
            "device_list_size",
            "device_list",
            "streams_size:10",
            "get_uid:10",
            "get_name:10",
            "copy_cstr:name",
            "copy_cstr:uid",
            "callback:Speakers:uid-0",
            "bfree:Speakers",
            "bfree:uid-0",
            "cf_release:name",
            "cf_release:uid",
            "streams_size:11",
            "get_uid:11",
            "get_name:11",
            "copy_cstr:name",
            "copy_cstr:uid",
            "callback:Headphones:uid-1",
            "bfree:Headphones",
            "bfree:uid-1",
            "cf_release:name",
            "cf_release:uid",
        ]
    );
}

#[test]
fn callback_false_stops_walk() {
    let mut fake = Fake::new();
    fake.callback_continue = false;
    enumerate_devices(&mut fake);

    assert_eq!(fake.callbacks.len(), 1);
    assert_eq!(fake.callbacks[0].0, "Speakers");
    assert!(!fake.trace.iter().any(|event| event == "streams_size:11"));
}

#[test]
fn device_without_output_streams_is_skipped() {
    let mut fake = Fake::new();
    fake.world[0].stream_bytes = 0;
    enumerate_devices(&mut fake);

    assert_eq!(fake.callbacks.len(), 1);
    assert_eq!(fake.callbacks[0].0, "Headphones");
    assert!(fake.trace.iter().any(|event| event == "streams_size:10"));
    assert!(!fake.trace.iter().any(|event| event == "get_uid:10"));
}

#[test]
fn list_size_failure_logs_and_returns() {
    let mut fake = Fake::new();
    fake.list_size_fails = true;
    enumerate_devices(&mut fake);

    assert!(fake.callbacks.is_empty());
    assert_eq!(trace(&fake), vec!["device_list_size", "blog"]);
}

#[test]
fn list_data_failure_logs_and_returns() {
    let mut fake = Fake::new();
    fake.list_data_fails = true;
    enumerate_devices(&mut fake);

    assert!(fake.callbacks.is_empty());
    assert_eq!(
        trace(&fake),
        vec!["device_list_size", "device_list", "blog"]
    );
}

#[test]
fn uid_property_failure_skips_device() {
    let mut fake = Fake::new();
    fake.world[0].uid_fails = true;
    enumerate_devices(&mut fake);

    assert_eq!(fake.callbacks.len(), 1);
    assert_eq!(fake.callbacks[0].0, "Headphones");
    let events = trace(&fake);
    let start = events
        .iter()
        .position(|event| *event == "streams_size:10")
        .expect("device 10 starts");
    assert_eq!(
        &events[start..start + 5],
        &[
            "streams_size:10",
            "get_uid:10",
            "blog",
            "bfree:null",
            "bfree:null",
        ]
    );
    assert_eq!(events[start + 5], "streams_size:11");
}

#[test]
fn name_property_failure_releases_uid() {
    let mut fake = Fake::new();
    fake.world[0].name_fails = true;
    enumerate_devices(&mut fake);

    let events = trace(&fake);
    let start = events
        .iter()
        .position(|event| *event == "streams_size:10")
        .expect("device 10 starts");
    let end = events
        .iter()
        .position(|event| *event == "streams_size:11")
        .expect("device 11 follows");
    assert_eq!(
        &events[start..end],
        &[
            "streams_size:10",
            "get_uid:10",
            "get_name:10",
            "blog",
            "bfree:null",
            "bfree:null",
            "cf_release:uid",
        ]
    );
}

#[test]
fn name_conversion_failure_releases_both_cfstrings() {
    let mut fake = Fake::new();
    fake.world[0].name_convert_fails = true;
    enumerate_devices(&mut fake);

    let events = trace(&fake);
    let start = events
        .iter()
        .position(|event| *event == "streams_size:10")
        .expect("device 10 starts");
    let end = events
        .iter()
        .position(|event| *event == "streams_size:11")
        .expect("device 11 follows");
    assert_eq!(
        &events[start..end],
        &[
            "streams_size:10",
            "get_uid:10",
            "get_name:10",
            "copy_cstr:name",
            "blog",
            "bfree:null",
            "bfree:null",
            "cf_release:name",
            "cf_release:uid",
        ]
    );
}

#[test]
fn uid_conversion_failure_frees_name() {
    let mut fake = Fake::new();
    fake.world[0].uid_convert_fails = true;
    enumerate_devices(&mut fake);

    let events = trace(&fake);
    let start = events
        .iter()
        .position(|event| *event == "streams_size:10")
        .expect("device 10 starts");
    let end = events
        .iter()
        .position(|event| *event == "streams_size:11")
        .expect("device 11 follows");
    assert_eq!(
        &events[start..end],
        &[
            "streams_size:10",
            "get_uid:10",
            "get_name:10",
            "copy_cstr:name",
            "copy_cstr:uid",
            "blog",
            "bfree:Speakers",
            "bfree:null",
            "cf_release:name",
            "cf_release:uid",
        ]
    );
}

#[test]
fn empty_device_list_does_nothing() {
    let mut fake = Fake::new();
    fake.listed.clear();
    enumerate_devices(&mut fake);

    assert!(fake.callbacks.is_empty());
    assert_eq!(trace(&fake), vec!["device_list_size", "device_list"]);
}

#[test]
fn match_null_ids_is_false_without_calls() {
    let mut fake = Fake::new();
    assert!(!devices_match(&mut fake, None, Some(b"uid-0")));
    assert!(fake.trace.is_empty());

    let mut fake = Fake::new();
    assert!(!devices_match(&mut fake, Some(b"uid-0"), None));
    assert!(fake.trace.is_empty());
}

#[test]
fn match_equal_uids_uses_names() {
    let mut fake = Fake::new();
    assert!(devices_match(&mut fake, Some(b"uid-0"), Some(b"uid-0")));

    assert!(fake.callbacks.is_empty());
    assert_eq!(
        fake.trace
            .iter()
            .filter(|e| *e == "device_list_size")
            .count(),
        2
    );
    assert_eq!(
        fake.trace
            .iter()
            .filter(|e| *e == "streams_size:10")
            .count(),
        2
    );
    assert!(!fake.trace.iter().any(|e| e == "streams_size:11"));
    assert_eq!(
        &trace(&fake)[fake.trace.len() - 3..],
        &["bfree:null", "bfree:Speakers", "bfree:Speakers"]
    );
}

#[test]
fn match_different_uids_is_false() {
    let mut fake = Fake::new();
    assert!(!devices_match(&mut fake, Some(b"uid-0"), Some(b"uid-1")));

    assert_eq!(
        &trace(&fake)[fake.trace.len() - 3..],
        &["bfree:null", "bfree:Speakers", "bfree:Headphones"]
    );
}

#[test]
fn match_default_left_resolves_default_once() {
    let mut fake = Fake::new();
    assert!(devices_match(&mut fake, Some(b"default"), Some(b"uid-0")));

    assert_eq!(
        fake.trace.iter().filter(|e| *e == "default_output").count(),
        1
    );
    assert_eq!(
        fake.trace.iter().filter(|e| *e == "bstrdup:uid-0").count(),
        1
    );
    assert_eq!(
        &trace(&fake)[fake.trace.len() - 3..],
        &["bfree:uid-0", "bfree:Speakers", "bfree:Speakers"]
    );
}

#[test]
fn match_default_both_fetches_default_once() {
    let mut fake = Fake::new();
    assert!(devices_match(&mut fake, Some(b"default"), Some(b"default")));

    assert_eq!(
        fake.trace.iter().filter(|e| *e == "default_output").count(),
        1
    );
    assert_eq!(
        fake.trace.iter().filter(|e| *e == "bstrdup:uid-0").count(),
        1
    );
    assert_eq!(
        &trace(&fake)[fake.trace.len() - 3..],
        &["bfree:uid-0", "bfree:Speakers", "bfree:Speakers"]
    );
}

#[test]
fn match_default_fetch_failure_uses_empty_id() {
    let mut fake = Fake::new();
    fake.default_output_fails = true;
    assert!(!devices_match(&mut fake, Some(b"default"), Some(b"uid-0")));

    assert!(fake.trace.iter().any(|e| e == "default_output"));
    assert!(fake.trace.iter().any(|e| e == "blog"));
    assert!(fake.trace.iter().any(|e| e == "bzalloc:1"));
    assert_eq!(
        &trace(&fake)[fake.trace.len() - 3..],
        &["bfree:", "bfree:null", "bfree:Speakers"]
    );
}

#[test]
fn match_default_without_output_streams_still_resolves() {
    let mut fake = Fake::new();
    fake.world[0].stream_bytes = 0;
    assert!(devices_match(&mut fake, Some(b"default"), Some(b"uid-0")));

    assert!(fake.trace.iter().any(|e| e == "bstrdup:uid-0"));
    assert_eq!(
        &trace(&fake)[fake.trace.len() - 3..],
        &["bfree:uid-0", "bfree:Speakers", "bfree:Speakers"]
    );
}

#[test]
fn match_same_name_different_uids_is_true() {
    let mut fake = Fake::new();
    fake.world[1].name = "Speakers";
    assert!(devices_match(&mut fake, Some(b"uid-0"), Some(b"uid-1")));

    assert_eq!(
        &trace(&fake)[fake.trace.len() - 3..],
        &["bfree:null", "bfree:Speakers", "bfree:Speakers"]
    );
}

#[test]
fn desktop_default_keeps_existing_id() {
    let mut fake = Fake::new();
    let initial = fake.alloc_untraced(b"existing");
    let mut id = Some(initial);
    get_desktop_default_id(&mut fake, &mut id);

    assert_eq!(fake.cstr_bytes(id.expect("kept id")), b"existing");
    assert!(fake.trace.is_empty());
}

#[test]
fn desktop_default_keeps_virtual_system_output() {
    let mut fake = Fake::new();
    fake.system_output_id = 12;
    let mut id = None;
    get_desktop_default_id(&mut fake, &mut id);

    assert_eq!(fake.cstr_bytes(id.expect("id")), b"BlackHole-2ch");
    assert!(fake.trace.iter().any(|e| e == "system_output"));
    assert!(fake.trace.iter().any(|e| e == "streams_size:12"));
    assert!(fake.trace.iter().any(|e| e == "bstrdup:BlackHole-2ch"));
    assert!(!fake.trace.iter().any(|e| e == "device_list_size"));
    assert!(!fake.trace.iter().any(|e| e.starts_with("bzalloc:")));
}

#[test]
fn desktop_default_falls_back_to_virtual_in_list() {
    let mut fake = Fake::new();
    fake.listed.push(12);
    fake.system_output_id = 10;
    let mut id = None;
    get_desktop_default_id(&mut fake, &mut id);

    assert_eq!(fake.cstr_bytes(id.expect("id")), b"BlackHole-2ch");
    let events = trace(&fake);
    let first_bstrdup = events
        .iter()
        .position(|e| *e == "bstrdup:uid-0")
        .expect("system output id");
    let freed = events
        .iter()
        .position(|e| *e == "bfree:uid-0")
        .expect("non-virtual id freed");
    let fallback = events
        .iter()
        .position(|e| *e == "bstrdup:BlackHole-2ch")
        .expect("virtual fallback id");
    assert!(first_bstrdup < freed);
    assert!(freed < fallback);
    assert!(!fake.trace.iter().any(|e| e.starts_with("bzalloc:")));
}

#[test]
fn desktop_default_no_virtual_gives_empty() {
    let mut fake = Fake::new();
    fake.system_output_id = 10;
    let mut id = None;
    get_desktop_default_id(&mut fake, &mut id);

    assert_eq!(fake.cstr_bytes(id.expect("fallback id")), b"");
    assert!(fake.trace.iter().any(|e| e == "bfree:uid-0"));
    assert!(fake.trace.iter().any(|e| e == "bzalloc:1"));
    assert!(
        !fake
            .trace
            .iter()
            .any(|e| e.starts_with("bstrdup:BlackHole"))
    );
    assert_eq!(trace(&fake).last(), Some(&"bzalloc:1"));
}

#[test]
fn desktop_default_system_output_failure_gives_empty() {
    let mut fake = Fake::new();
    fake.system_output_fails = true;
    let mut id = None;
    get_desktop_default_id(&mut fake, &mut id);

    assert_eq!(fake.cstr_bytes(id.expect("fallback id")), b"");
    assert_eq!(trace(&fake), vec!["system_output", "blog", "bzalloc:1"]);
}

#[test]
fn desktop_default_system_output_without_streams_gives_empty() {
    let mut fake = Fake::new();
    fake.world[0].stream_bytes = 0;
    fake.system_output_id = 10;
    let mut id = None;
    get_desktop_default_id(&mut fake, &mut id);

    assert_eq!(fake.cstr_bytes(id.expect("fallback id")), b"");
    assert_eq!(
        trace(&fake),
        vec!["system_output", "streams_size:10", "bzalloc:1"]
    );
}

#[test]
fn desktop_default_system_output_uid_failure_gives_empty() {
    let mut fake = Fake::new();
    fake.world[0].uid_fails = true;
    fake.system_output_id = 10;
    let mut id = None;
    get_desktop_default_id(&mut fake, &mut id);

    assert_eq!(fake.cstr_bytes(id.expect("fallback id")), b"");
    assert_eq!(
        trace(&fake),
        vec![
            "system_output",
            "streams_size:10",
            "get_uid:10",
            "blog",
            "bfree:null",
            "bfree:null",
            "bzalloc:1",
        ]
    );
}

#[test]
fn available_is_true() {
    assert!(obs_audio_monitoring::coreaudio_enum_devices::available());
}
