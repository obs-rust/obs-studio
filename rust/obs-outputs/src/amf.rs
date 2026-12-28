//! The AMF0 encoders `flv-mux.c.h` takes from `librtmp/amf.c`
//! (`AMF_EncodeString()`, `AMF_EncodeNamed*()`) and writes itself for the
//! color metadata. librtmp keeps its C copy for the RTMP commands.
//!
//! librtmp writes into a fixed buffer and returns NULL when it is full. These
//! append to a `Vec`, so they have no such limit.

pub const NUMBER: u8 = 0;
pub const BOOLEAN: u8 = 1;
pub const STRING: u8 = 2;
pub const OBJECT: u8 = 3;
pub const ECMA_ARRAY: u8 = 8;
pub const OBJECT_END: u8 = 9;
pub const LONG_STRING: u8 = 12;

/// A property name: a 16-bit length and the bytes, with no type. As in the C,
/// a longer name keeps the low 16 bits of its length.
pub fn name(out: &mut Vec<u8>, name: &[u8]) {
    out.extend_from_slice(&(name.len() as u16).to_be_bytes());
    out.extend_from_slice(name);
}

/// A string value: [`LONG_STRING`] with a 32-bit length from 65536 bytes on.
pub fn string(out: &mut Vec<u8>, value: &[u8]) {
    if value.len() < 65536 {
        out.push(STRING);
        name(out, value);
    } else {
        out.push(LONG_STRING);
        out.extend_from_slice(&(value.len() as u32).to_be_bytes());
        out.extend_from_slice(value);
    }
}

pub fn named_number(out: &mut Vec<u8>, key: &str, value: f64) {
    name(out, key.as_bytes());
    out.push(NUMBER);
    out.extend_from_slice(&value.to_bits().to_be_bytes());
}

pub fn named_boolean(out: &mut Vec<u8>, key: &str, value: bool) {
    name(out, key.as_bytes());
    out.push(BOOLEAN);
    out.push(u8::from(value));
}

pub fn named_string(out: &mut Vec<u8>, key: &str, value: &[u8]) {
    name(out, key.as_bytes());
    string(out, value);
}

/// The start of an object property.
pub fn named_object(out: &mut Vec<u8>, key: &str) {
    name(out, key.as_bytes());
    out.push(OBJECT);
}

/// The empty name and marker that end an object or an ECMA array.
pub fn object_end(out: &mut Vec<u8>) {
    out.extend_from_slice(&[0, 0, OBJECT_END]);
}
