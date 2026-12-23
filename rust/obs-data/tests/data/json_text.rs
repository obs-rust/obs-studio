//! The JSON text of a settings object (#7457): byte for byte what the C
//! obs-data gives, without an allocation for each item. A project save makes
//! this text for the whole scene collection on the UI thread.

use std::collections::BTreeMap;
use std::ffi::{CStr, CString, c_char, c_void};
use std::fmt::Write as _;

use obs_c_oracle as _;
use obs_data::{Data, ffi::obs_data as ffi};
use proptest::prelude::*;

use crate::obs_core::alloc_count::allocs_during;

unsafe extern "C" {
    fn oracle_obs_data_create() -> *mut c_void;
    fn oracle_obs_data_create_from_json(text: *const c_char) -> *mut c_void;
    fn oracle_obs_data_release(data: *mut c_void);
    fn oracle_obs_data_get_json(data: *mut c_void) -> *const c_char;
    fn oracle_obs_data_get_json_with_defaults(data: *mut c_void) -> *const c_char;
    fn oracle_obs_data_get_json_pretty(data: *mut c_void) -> *const c_char;
    fn oracle_obs_data_get_json_pretty_with_defaults(data: *mut c_void) -> *const c_char;
    fn oracle_obs_data_set_double(data: *mut c_void, name: *const c_char, value: f64);
    fn oracle_obs_data_set_default_double(data: *mut c_void, name: *const c_char, value: f64);
    fn oracle_obs_data_set_default_obj(data: *mut c_void, name: *const c_char, value: *mut c_void);
}

type Dump = unsafe extern "C" fn(*mut c_void) -> *const c_char;

/// Each way to make the text, in Rust and in C.
const DUMPS: [(&str, Dump, Dump); 4] = [
    ("compact", ffi::obs_data_get_json, oracle_obs_data_get_json),
    (
        "compact with defaults",
        ffi::obs_data_get_json_with_defaults,
        oracle_obs_data_get_json_with_defaults,
    ),
    (
        "pretty",
        ffi::obs_data_get_json_pretty,
        oracle_obs_data_get_json_pretty,
    ),
    (
        "pretty with defaults",
        ffi::obs_data_get_json_pretty_with_defaults,
        oracle_obs_data_get_json_pretty_with_defaults,
    ),
];

fn text(dump: Dump, data: *mut c_void) -> String {
    // SAFETY: a live object of the dump's implementation. The text lives until
    // its next dump, and it is copied here.
    unsafe {
        let ptr = dump(data);
        assert!(!ptr.is_null());
        CStr::from_ptr(ptr).to_str().unwrap().to_owned()
    }
}

/// The same object in Rust and in C.
struct Pair {
    rust: *mut c_void,
    c: *mut c_void,
}

impl Pair {
    fn new() -> Self {
        // SAFETY: new objects, released on drop.
        unsafe {
            Self {
                rust: ffi::obs_data_create(),
                c: oracle_obs_data_create(),
            }
        }
    }

    fn from_json(json: &str) -> Self {
        let json = CString::new(json).unwrap();
        // SAFETY: a live string; new objects, released on drop.
        let pair = unsafe {
            Self {
                rust: ffi::obs_data_create_from_json(json.as_ptr()),
                c: oracle_obs_data_create_from_json(json.as_ptr()),
            }
        };
        assert!(!pair.rust.is_null() && !pair.c.is_null(), "{json:?}");
        pair
    }

    fn set_double(&self, name: &CStr, value: f64) {
        // SAFETY: live objects and a live name.
        unsafe {
            ffi::obs_data_set_double(self.rust, name.as_ptr(), value);
            oracle_obs_data_set_double(self.c, name.as_ptr(), value);
        }
    }

    fn set_default_double(&self, name: &CStr, value: f64) {
        // SAFETY: live objects and a live name.
        unsafe {
            ffi::obs_data_set_default_double(self.rust, name.as_ptr(), value);
            oracle_obs_data_set_default_double(self.c, name.as_ptr(), value);
        }
    }

    fn set_default_obj(&self, name: &CStr, value: &Pair) {
        // SAFETY: live objects and a live name.
        unsafe {
            ffi::obs_data_set_default_obj(self.rust, name.as_ptr(), value.rust);
            oracle_obs_data_set_default_obj(self.c, name.as_ptr(), value.c);
        }
    }

    fn check(&self) {
        for (what, rust, c) in DUMPS {
            assert_eq!(text(rust, self.rust), text(c, self.c), "{what}");
        }
    }
}

impl Drop for Pair {
    fn drop(&mut self) {
        // SAFETY: the one reference that this holds.
        unsafe {
            ffi::obs_data_release(self.rust);
            oracle_obs_data_release(self.c);
        }
    }
}

#[test]
fn the_text_matches_c_for_each_shape() {
    for json in [
        "{}",
        r#"{"a":{}}"#,
        r#"{"a":[]}"#,
        r#"{"a":[{}]}"#,
        r#"{"a":[{},{"b":[{"c":{"d":null}}]},{}],"e":null,"":""}"#,
        r#"{"a":true,"b":false,"c":0,"d":-9223372036854775808,"e":9223372036854775807}"#,
        r#"{"a/b":"/","\"\\\b\f\n\r\t":"\"\\\b\f\n\r\t"}"#,
        r#"{"\u0001\u001f\u007f\u0080":"\u0001\u000b\u001f\u007f\u0080\u2028\uffff\ud83d\ude00"}"#,
        r#"{"กล้อง":"ทดสอบ","z":1,"a":2,"m":3}"#,
    ] {
        Pair::from_json(json).check();
    }
}

#[test]
fn the_text_matches_c_for_each_escape() {
    let mut json = String::from("{");
    for code in 1..=0x100u32 {
        let sep = if code == 1 { "" } else { "," };
        write!(json, r#"{sep}"k\u{code:04x}":"\u{code:04x}x\u{code:04x}""#).unwrap();
    }
    json.push('}');
    Pair::from_json(&json).check();
}

#[test]
fn the_text_matches_c_for_reals_and_defaults() {
    let pair = Pair::new();
    let reals = [
        0.0,
        -0.0,
        1.0,
        0.1,
        -2.5,
        1.0 / 3.0,
        1e15,
        1e16,
        1e17,
        123_456_789_012_345_680.0,
        1e-4,
        1e-5,
        1.5e300,
        5e-324,
        f64::MAX,
        f64::MIN_POSITIVE,
        f64::NAN,
        f64::INFINITY,
        f64::NEG_INFINITY,
    ];
    for (i, value) in reals.into_iter().enumerate() {
        let name = CString::new(format!("r{i}")).unwrap();
        pair.set_double(&name, value);
        let name = CString::new(format!("d{i}")).unwrap();
        pair.set_default_double(&name, value);
    }
    let nested = Pair::from_json(r#"{"x":1.5,"y":[{"z":2}]}"#);
    nested.set_default_double(c"only default", 3.0);
    pair.set_default_obj(c"nested", &nested);
    pair.check();

    // Every member is left out.
    let only_nan = Pair::new();
    only_nan.set_double(c"nan", f64::NAN);
    only_nan.check();
}

/// A JSON object as text, with members in no special order.
fn object() -> impl Strategy<Value = String> {
    let string = prop_oneof![
        "[a-z ]{0,8}",
        prop::collection::vec(any::<char>().prop_filter("NUL", |c| *c != '\0'), 0..6)
            .prop_map(|chars| chars.into_iter().collect::<String>()),
    ];
    let members = |value: BoxedStrategy<String>, key: BoxedStrategy<String>| {
        prop::collection::btree_map(key, value, 0..5).prop_map(|map: BTreeMap<String, String>| {
            let members: Vec<String> = map
                .into_iter()
                .rev()
                .map(|(k, v)| format!("{}:{v}", serde_json::to_string(&k).unwrap()))
                .collect();
            format!("{{{}}}", members.join(","))
        })
    };
    let scalar = prop_oneof![
        Just("null".to_owned()),
        any::<bool>().prop_map(|b| b.to_string()),
        any::<i64>().prop_map(|n| n.to_string()),
        any::<f64>()
            .prop_filter("finite", |n| n.is_finite())
            .prop_map(|n| format!("{n:e}")),
        string
            .clone()
            .prop_map(|s| serde_json::to_string(&s).unwrap()),
    ]
    .boxed();
    let key = string.boxed();
    members(scalar.clone(), key.clone())
        .boxed()
        .prop_recursive(4, 40, 5, move |inner| {
            let value = prop_oneof![
                scalar.clone(),
                inner.clone(),
                prop::collection::vec(inner, 0..4).prop_map(|v| format!("[{}]", v.join(","))),
            ];
            members(value.boxed(), key.clone())
        })
}

proptest! {
    #[test]
    fn the_text_matches_c_for_random_objects(json in object()) {
        Pair::from_json(&json).check();
    }
}

fn collection(sources: usize) -> *mut c_void {
    let sources: Vec<String> = (0..sources)
        .map(|i| {
            format!(
                r#"{{"name":"A source with number {i}","settings":{{"text":"line\n","size":{i},"gamma":0.25,"on":true}},"filters":[{{"name":"f"}},{{"name":"g","settings":{{}}}}]}}"#
            )
        })
        .collect();
    let json = CString::new(format!(r#"{{"sources":[{}]}}"#, sources.join(","))).unwrap();
    // SAFETY: a live string. The caller releases the object.
    unsafe { ffi::obs_data_create_from_json(json.as_ptr()) }
}

#[test]
fn the_items_cost_no_allocations() {
    let data = collection(400);
    for (what, dump, _) in DUMPS {
        text(dump, data);
        // SAFETY: a live object, released below.
        let allocs = allocs_during(|| unsafe {
            dump(data);
        });
        assert!(allocs <= 30, "{what}: {allocs} allocations for 400 sources");
    }
    // SAFETY: the one reference.
    unsafe { ffi::obs_data_release(data) };
}

/// Only Rust callers can store one. Jansson could not take it either.
#[test]
fn a_text_with_a_nul_inside_gives_no_json() {
    let data = Data::new();
    data.set_string("name", Some("a\0b"));
    assert_eq!(data.json(), "");
    data.set_string("name", Some("ab"));
    assert_eq!(data.json(), r#"{"name":"ab"}"#);
}

/// Another thread can remove an item and release its last handle while a dump
/// writes the text: the pointer is cleared, as without a dump, and the text
/// has the name.
#[test]
fn a_dump_does_not_keep_a_removed_item_alive() {
    for name in [
        c"short",
        c"a name that is too long to be stored in the item",
    ] {
        // SAFETY: live objects and names; each reference is released once.
        unsafe {
            let data = ffi::obs_data_create();
            ffi::obs_data_set_int(data, name.as_ptr(), 7);
            let mut item = ffi::obs_data_item_byname(data, name.as_ptr());
            assert!(!item.is_null());
            let json = ffi::json_with_snapshot_hook_for_tests(data, || {
                ffi::obs_data_item_remove(&mut item);
                assert!(!item.is_null(), "the handle is still held");
                ffi::obs_data_item_release(&mut item);
            });
            assert!(
                item.is_null(),
                "{name:?}: the last release left the pointer"
            );
            let name = name.to_str().unwrap();
            assert_eq!(
                json.unwrap().to_str().unwrap(),
                format!(r#"{{"{name}":7}}"#)
            );
            assert_eq!(text(ffi::obs_data_get_json, data), "{}");
            ffi::obs_data_release(data);
        }
    }
}
