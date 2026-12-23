//! Jansson 2.14 calls, and the JSON text of a [`Data`], which matches what
//! `json_dumps` gives. Jansson still writes its reals: how depends on the
//! version and the build of the library. The crate does not link libjansson; libobs
//! already does, and `cargo test` gets the symbols from the vendored copy
//! in `obs-c-oracle`.

use core::ffi::{c_char, c_int, c_void};
use std::ffi::{CStr, CString};
use std::io::Write as _;
use std::ptr;

use crate::data::{Array, Data, DumpItem, DumpValue};

const JSON_OBJECT: i32 = 0;
const JSON_ARRAY: i32 = 1;
const JSON_STRING: i32 = 2;
const JSON_INTEGER: i32 = 3;
const JSON_REAL: i32 = 4;
const JSON_TRUE: i32 = 5;
const JSON_FALSE: i32 = 6;
const JSON_NULL: i32 = 7;

const JSON_REJECT_DUPLICATES: usize = 0x1;
const JSON_COMPACT: usize = 0x20;
const JSON_PRESERVE_ORDER: usize = 0x100;
const JSON_ENCODE_ANY: usize = 0x200;
const JSON_INDENT_4: usize = 4;

const LOG_ERROR: c_int = 100;

const TEXT_LEN: usize = 160;
const SOURCE_LEN: usize = 80;

#[repr(C)]
struct JsonError {
    line: c_int,
    column: c_int,
    position: c_int,
    source: [c_char; SOURCE_LEN],
    text: [c_char; TEXT_LEN],
}

unsafe extern "C" {
    fn blog(level: c_int, fmt: *const c_char, ...);
    fn json_loads(input: *const c_char, flags: usize, error: *mut JsonError) -> *mut c_void;
    fn json_dumps(json: *mut c_void, flags: usize) -> *mut c_char;
    fn json_dumpb(json: *const c_void, buffer: *mut c_char, size: usize, flags: usize) -> usize;
    fn json_object() -> *mut c_void;
    fn json_array() -> *mut c_void;
    fn json_string(value: *const c_char) -> *mut c_void;
    fn json_integer(value: i64) -> *mut c_void;
    fn json_real(value: f64) -> *mut c_void;
    fn json_real_set(real: *mut c_void, value: f64) -> c_int;
    fn json_true() -> *mut c_void;
    fn json_false() -> *mut c_void;
    fn json_null() -> *mut c_void;
    fn json_object_set_new(object: *mut c_void, key: *const c_char, value: *mut c_void) -> c_int;
    fn json_array_append_new(array: *mut c_void, value: *mut c_void) -> c_int;
    fn json_object_iter(object: *mut c_void) -> *mut c_void;
    fn json_object_iter_next(object: *mut c_void, iter: *mut c_void) -> *mut c_void;
    fn json_object_iter_key(iter: *mut c_void) -> *const c_char;
    fn json_object_iter_value(iter: *mut c_void) -> *mut c_void;
    fn json_array_size(array: *mut c_void) -> usize;
    fn json_array_get(array: *mut c_void, index: usize) -> *mut c_void;
    fn json_string_value(string: *mut c_void) -> *const c_char;
    fn json_integer_value(integer: *mut c_void) -> i64;
    fn json_real_value(real: *mut c_void) -> f64;
    fn obs_data_json_decref(json: *mut c_void);
}

/// Owned JSON tree. Object keys stay in insertion order.
#[derive(Clone, Debug, PartialEq)]
pub enum J {
    Null,
    Bool(bool),
    Int(i64),
    Real(f64),
    String(String),
    Object(Vec<(String, J)>),
    Array(Vec<J>),
}

fn json_type(value: *mut c_void) -> i32 {
    unsafe { *(value as *const i32) }
}

fn c_string(text: &str) -> Option<CString> {
    CString::new(text).ok()
}

fn blog_parse(line: c_int, text: *const c_char) {
    let fmt = c"obs-data.c: [obs_data_create_from_json] Failed reading json string (%d): %s";
    unsafe { blog(LOG_ERROR, fmt.as_ptr(), line, text) }
}

/// `json_loads` with `JSON_REJECT_DUPLICATES` and without `JSON_DECODE_ANY`.
/// A failure is logged the way `obs_data_create_from_json` logs it.
pub fn loads(text: &str) -> Option<J> {
    let Ok(input) = CString::new(text) else {
        let msg = c"invalid string";
        blog_parse(1, msg.as_ptr());
        return None;
    };
    let mut error = JsonError {
        line: 0,
        column: 0,
        position: 0,
        source: [0; SOURCE_LEN],
        text: [0; TEXT_LEN],
    };
    let root = unsafe { json_loads(input.as_ptr(), JSON_REJECT_DUPLICATES, &mut error) };
    if root.is_null() {
        blog_parse(error.line, error.text.as_ptr());
        return None;
    }
    let value = convert(root);
    unsafe { obs_data_json_decref(root) };
    Some(value)
}

fn convert(value: *mut c_void) -> J {
    if value.is_null() {
        return J::Null;
    }
    match json_type(value) {
        JSON_OBJECT => {
            let mut pairs = Vec::new();
            let mut iter = unsafe { json_object_iter(value) };
            while !iter.is_null() {
                let key_ptr = unsafe { json_object_iter_key(iter) };
                let key = unsafe { CStr::from_ptr(key_ptr) }
                    .to_string_lossy()
                    .into_owned();
                let child = unsafe { json_object_iter_value(iter) };
                pairs.push((key, convert(child)));
                iter = unsafe { json_object_iter_next(value, iter) };
            }
            J::Object(pairs)
        }
        JSON_ARRAY => {
            let n = unsafe { json_array_size(value) };
            let mut items = Vec::with_capacity(n);
            for i in 0..n {
                items.push(convert(unsafe { json_array_get(value, i) }));
            }
            J::Array(items)
        }
        JSON_STRING => {
            let ptr = unsafe { json_string_value(value) };
            let text = if ptr.is_null() {
                String::new()
            } else {
                unsafe { CStr::from_ptr(ptr) }
                    .to_string_lossy()
                    .into_owned()
            };
            J::String(text)
        }
        JSON_INTEGER => J::Int(unsafe { json_integer_value(value) }),
        JSON_REAL => J::Real(unsafe { json_real_value(value) }),
        JSON_TRUE => J::Bool(true),
        JSON_FALSE => J::Bool(false),
        JSON_NULL => J::Null,
        _ => J::Null,
    }
}

/// Parses `text` into a [`Data`] without an intermediate tree.
///
/// The tree the parser builds is walked once, in the order jansson reports it,
/// so the object keeps the JSON order. The rules follow
/// `obs_data_add_json_item` in `libobs/obs-data.c.h`: an array keeps only its
/// object elements, a null stores an object item with no value
/// (`set_obj(key, None)`, like `obs_data_add_json_null`), and any other JSON
/// type is ignored.
pub fn load_data(text: &str) -> Option<Data> {
    load_data_bytes(text.as_bytes())
}

/// Lets Jansson validate the original JSON bytes, including their UTF-8.
pub(crate) fn load_data_bytes(text: &[u8]) -> Option<Data> {
    let Ok(input) = CString::new(text) else {
        let msg = c"invalid string";
        blog_parse(1, msg.as_ptr());
        return None;
    };
    let mut error = JsonError {
        line: 0,
        column: 0,
        position: 0,
        source: [0; SOURCE_LEN],
        text: [0; TEXT_LEN],
    };
    let root = unsafe { json_loads(input.as_ptr(), JSON_REJECT_DUPLICATES, &mut error) };
    if root.is_null() {
        blog_parse(error.line, error.text.as_ptr());
        return None;
    }
    let data = Data::new();
    match json_type(root) {
        JSON_OBJECT => fill_object(&data, root),
        // An array root has nothing for object iteration to walk.
        JSON_ARRAY => {}
        _ => {
            unsafe { obs_data_json_decref(root) };
            return None;
        }
    }
    unsafe { obs_data_json_decref(root) };
    Some(data)
}

/// Fills `data` with the members of the C json object `object`.
fn fill_object(data: &Data, object: *mut c_void) {
    let mut iter = unsafe { json_object_iter(object) };
    while !iter.is_null() {
        // SAFETY: jansson owns the key and the value, and keeps them alive
        // until the tree is freed.
        let key = unsafe { CStr::from_ptr(json_object_iter_key(iter)) }.to_string_lossy();
        let value = unsafe { json_object_iter_value(iter) };
        fill_value(data, &key, value);
        iter = unsafe { json_object_iter_next(object, iter) };
    }
}

/// Fills `data` with the C json value `value` under `key`.
fn fill_value(data: &Data, key: &str, value: *mut c_void) {
    match json_type(value) {
        JSON_OBJECT => {
            let child = Data::new();
            fill_object(&child, value);
            data.set_obj(key, Some(&child));
        }
        JSON_ARRAY => {
            let array = Array::new();
            let count = unsafe { json_array_size(value) };
            for i in 0..count {
                // SAFETY: the array owns its elements.
                let item = unsafe { json_array_get(value, i) };
                if json_type(item) != JSON_OBJECT {
                    continue;
                }
                let child = Data::new();
                fill_object(&child, item);
                array.push(Some(&child));
            }
            data.set_array(key, Some(&array));
        }
        JSON_STRING => {
            // SAFETY: the string belongs to the tree.
            let ptr = unsafe { json_string_value(value) };
            let text = if ptr.is_null() {
                String::new()
            } else {
                unsafe { CStr::from_ptr(ptr) }
                    .to_string_lossy()
                    .into_owned()
            };
            data.set_string(key, Some(&text));
        }
        JSON_INTEGER => {
            // SAFETY: the value is an integer.
            data.set_int(key, unsafe { json_integer_value(value) });
        }
        JSON_REAL => {
            // SAFETY: the value is a real.
            data.set_double(key, unsafe { json_real_value(value) });
        }
        JSON_TRUE => data.set_bool(key, true),
        JSON_FALSE => data.set_bool(key, false),
        JSON_NULL => data.set_obj(key, None),
        _ => {}
    }
}

/// Serializes `data` into the text jansson writes. `None` when a string has a
/// NUL inside. `len_hint` is the expected length.
///
/// The text is written straight from the object. A second tree for
/// `json_dumps`, with a copy of each name and text, took most of the time of a
/// project save (#7457).
pub(crate) fn dump_data(
    data: &Data,
    pretty: bool,
    with_defaults: bool,
    len_hint: usize,
) -> Option<CString> {
    dump_data_with(data, pretty, with_defaults, len_hint, || {})
}

/// [`dump_data`], which calls `after_snapshot` each time it has read the
/// members of an object and holds no lock: another thread can change the
/// object from there on.
pub(super) fn dump_data_with(
    data: &Data,
    pretty: bool,
    with_defaults: bool,
    len_hint: usize,
    after_snapshot: impl FnMut(),
) -> Option<CString> {
    let mut writer = Writer {
        out: Vec::with_capacity(len_hint),
        items: Vec::new(),
        names: Vec::new(),
        elements: Vec::new(),
        real: Real(ptr::null_mut()),
        pretty,
        with_defaults,
        after_snapshot,
    };
    writer.object(data, 0)?;
    CString::new(writer.out).ok()
}

struct Writer<F> {
    out: Vec<u8>,
    /// The members of the open objects, outermost first.
    items: Vec<DumpItem>,
    /// The names of `items`, one after the other.
    names: Vec<u8>,
    /// The elements of the open arrays, outermost first.
    elements: Vec<Data>,
    real: Real,
    pretty: bool,
    with_defaults: bool,
    after_snapshot: F,
}

impl<F: FnMut()> Writer<F> {
    fn object(&mut self, data: &Data, depth: usize) -> Option<()> {
        let start = self.items.len();
        let names_start = self.names.len();
        data.push_dump_items(self.with_defaults, &mut self.items, &mut self.names);
        let end = self.items.len();
        (self.after_snapshot)();
        self.out.push(b'{');
        for i in start..end {
            self.before_child(i == start, depth);
            let item = self.items.get_mut(i)?;
            write_string(&mut self.out, self.names.get(item.name.clone())?)?;
            // Taken, so the item list is free for the members of a child.
            let value = std::mem::replace(&mut item.value, DumpValue::Bool(false));
            self.out
                .extend_from_slice(if self.pretty { b": " } else { b":" });
            self.value(&value, depth + 1)?;
        }
        self.items.truncate(start);
        self.names.truncate(names_start);
        self.close(b'}', start == end, depth);
        Some(())
    }

    fn value(&mut self, value: &DumpValue, depth: usize) -> Option<()> {
        match value {
            DumpValue::String(text) => {
                let text = text.as_ref().map_or("", |text| text.as_str());
                write_string(&mut self.out, text.as_bytes())
            }
            DumpValue::Int(value) => write!(self.out, "{value}").ok(),
            DumpValue::Real(value) => self.real.write(*value, &mut self.out),
            DumpValue::Bool(value) => {
                self.out
                    .extend_from_slice(if *value { b"true" } else { b"false" });
                Some(())
            }
            DumpValue::Object(Some(data)) => self.object(data, depth),
            DumpValue::Object(None) => {
                self.out.extend_from_slice(b"null");
                Some(())
            }
            DumpValue::Array(array) => self.array(array.as_ref(), depth),
        }
    }

    /// An absent array is `[]`.
    fn array(&mut self, array: Option<&Array>, depth: usize) -> Option<()> {
        let start = self.elements.len();
        if let Some(array) = array {
            array.push_elements(&mut self.elements);
        }
        let end = self.elements.len();
        self.out.push(b'[');
        for i in start..end {
            self.before_child(i == start, depth);
            let element = self.elements.get(i)?.clone();
            self.object(&element, depth + 1)?;
        }
        self.elements.truncate(start);
        self.close(b']', start == end, depth);
        Some(())
    }

    fn before_child(&mut self, first: bool, depth: usize) {
        if !first {
            self.out.push(b',');
        }
        self.new_line(depth + 1);
    }

    fn close(&mut self, bracket: u8, empty: bool, depth: usize) {
        if !empty {
            self.new_line(depth);
        }
        self.out.push(bracket);
    }

    fn new_line(&mut self, depth: usize) {
        if self.pretty {
            self.out.push(b'\n');
            let len = self.out.len() + depth * JSON_INDENT_4;
            self.out.resize(len, b' ');
        }
    }
}

/// Writes the UTF-8 `text` in quotes, with the escapes of Jansson's
/// `dump_string`. `None` when it has a NUL inside.
fn write_string(out: &mut Vec<u8>, text: &[u8]) -> Option<()> {
    out.push(b'"');
    let mut rest = text;
    while let Some(len) = rest
        .iter()
        .position(|&byte| byte < 0x20 || byte == b'"' || byte == b'\\')
    {
        let (plain, special) = rest.split_at(len);
        let (&byte, after) = special.split_first()?;
        out.extend_from_slice(plain);
        rest = after;
        match byte {
            0 => return None,
            b'"' => out.extend_from_slice(b"\\\""),
            b'\\' => out.extend_from_slice(b"\\\\"),
            0x08 => out.extend_from_slice(b"\\b"),
            0x0c => out.extend_from_slice(b"\\f"),
            b'\n' => out.extend_from_slice(b"\\n"),
            b'\r' => out.extend_from_slice(b"\\r"),
            b'\t' => out.extend_from_slice(b"\\t"),
            _ => write!(out, "\\u{byte:04X}").ok()?,
        }
    }
    out.extend_from_slice(rest);
    out.push(b'"');
    Some(())
}

/// The one Jansson real of a dump, made for its first real. Jansson writes the
/// digits, because their number depends on its version and build.
struct Real(*mut c_void);

impl Real {
    fn write(&mut self, value: f64, out: &mut Vec<u8>) -> Option<()> {
        // Jansson's own limit, `MAX_REAL_STR_LENGTH`.
        let mut buffer = [0u8; 100];
        // SAFETY: a new real, or the live one of an earlier call, that only
        // this object uses, and a buffer with its size. The value is finite,
        // which `json_real` and `json_real_set` ask for.
        let len = unsafe {
            if self.0.is_null() {
                self.0 = json_real(value);
                if self.0.is_null() {
                    return None;
                }
            } else if json_real_set(self.0, value) != 0 {
                return None;
            }
            json_dumpb(
                self.0,
                buffer.as_mut_ptr().cast(),
                buffer.len(),
                JSON_ENCODE_ANY,
            )
        };
        // 0 is a failure.
        out.extend_from_slice(buffer.get(..len).filter(|text| !text.is_empty())?);
        Some(())
    }
}

impl Drop for Real {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: the one reference, from `json_real`.
            unsafe { obs_data_json_decref(self.0) };
        }
    }
}

/// `json_dumps` with `JSON_PRESERVE_ORDER` and either compact or indent 4.
pub fn dumps(value: &J, pretty: bool) -> Option<String> {
    let root = build(value)?;
    let flags = JSON_PRESERVE_ORDER | if pretty { JSON_INDENT_4 } else { JSON_COMPACT };
    let ptr = unsafe { json_dumps(root, flags) };
    unsafe { obs_data_json_decref(root) };
    if ptr.is_null() {
        return None;
    }
    let text = unsafe { CStr::from_ptr(ptr) }
        .to_string_lossy()
        .into_owned();
    unsafe { libc::free(ptr as *mut c_void) };
    Some(text)
}

fn build(value: &J) -> Option<*mut c_void> {
    let ptr = match value {
        J::Null => unsafe { json_null() },
        J::Bool(true) => unsafe { json_true() },
        J::Bool(false) => unsafe { json_false() },
        J::Int(v) => unsafe { json_integer(*v) },
        J::Real(v) => unsafe { json_real(*v) },
        J::String(s) => {
            let c = c_string(s)?;
            unsafe { json_string(c.as_ptr()) }
        }
        J::Array(items) => {
            let array = unsafe { json_array() };
            if array.is_null() {
                return None;
            }
            for item in items {
                let Some(child) = build(item) else {
                    unsafe { obs_data_json_decref(array) };
                    return None;
                };
                if unsafe { json_array_append_new(array, child) } != 0 {
                    unsafe { obs_data_json_decref(child) };
                    unsafe { obs_data_json_decref(array) };
                    return None;
                }
            }
            array
        }
        J::Object(pairs) => {
            let object = unsafe { json_object() };
            if object.is_null() {
                return None;
            }
            for (key, child) in pairs {
                let key_c = match c_string(key) {
                    Some(k) => k,
                    None => {
                        unsafe { obs_data_json_decref(object) };
                        return None;
                    }
                };
                let child = match build(child) {
                    Some(c) => c,
                    None => {
                        unsafe { obs_data_json_decref(object) };
                        return None;
                    }
                };
                if unsafe { json_object_set_new(object, key_c.as_ptr(), child) } != 0 {
                    unsafe { obs_data_json_decref(child) };
                    unsafe { obs_data_json_decref(object) };
                    return None;
                }
            }
            object
        }
    };
    if ptr.is_null() { None } else { Some(ptr) }
}
