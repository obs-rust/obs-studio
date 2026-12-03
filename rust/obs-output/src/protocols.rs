//! Safe core of `libobs/obs-output-protocols.c.h`: the output protocol-list
//! match, and the walk of `libobs/obs-output-enum-types-with-protocol.c.h`
//! that uses it.
//!
//! [`count_matches`] counts the segments of an output's `;`-separated
//! `protocols` string that equal the protocol.
//! [`enumerate_with_protocol`] is that walk: it asks the registered-protocol
//! gate once, then visits the registered service outputs in order and calls
//! its callback once per matching segment, stopping when it returns false.
//! The frontend picks the stream output for a protocol from it.
//!
//! Both inputs are untrusted bytes: the lists come from output plugins and
//! the protocol from the stream service (`services.json`, or derived from a
//! custom server URL). They are compared as bytes, never as text, and
//! nothing here can panic.
//!
//! The count is byte for byte the C's, including what
//! `test_output_protocol_list_steps` marks "characterized, not endorsed": a
//! protocol listed twice counts twice, and the empty protocol matches each
//! empty segment that a `;` ends, but not the segment after a trailing `;`
//! (the C stops scanning at the NUL), and nothing in an empty list.

#![deny(
    clippy::arithmetic_side_effects,
    clippy::indexing_slicing,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::todo,
    clippy::unimplemented,
    clippy::unreachable
)]

/// The segment separator.
pub const SEPARATOR: u8 = b';';

/// How many `;`-separated segments of `list` equal `protocol`, byte for
/// byte: whole segments, case-sensitive, nothing trimmed. A protocol listed
/// twice counts twice.
///
/// `list` and `protocol` are the bytes of the C strings before their NULs,
/// so neither holds a NUL as libobs calls it; any byte here, a NUL
/// included, is compared as it is. The segment after a trailing `;` is not
/// one (the C reaches the NUL there and stops), and an empty list has no
/// segment, so the empty protocol matches only the empty segments that a
/// `;` ends.
pub fn count_matches(list: &[u8], protocol: &[u8]) -> usize {
    if list.is_empty() {
        return 0;
    }
    // The C scans a segment only while it has not reached the NUL, so a
    // trailing ';' ends the last segment it compares.
    let scanned = list.strip_suffix(&[SEPARATOR]).unwrap_or(list);
    scanned
        .split(|&b| b == SEPARATOR)
        .filter(|segment| *segment == protocol)
        .count()
}

/// Walk the registered outputs and deliver the id of each service output
/// whose protocol list holds `protocol`, once per matching segment.
///
/// The live registry is read through the closures, as the C body reads
/// `obs->output_types` on each step: `count` is asked again before every
/// entry, so an output a callback registers during the walk can be visited;
/// `flags` is read first for an entry and only a service entry has its
/// `protocols` read; `id` is read once per delivered call. `registered` is
/// the gate and runs once, before any output is read.
///
/// `protocol` is the bytes before the NUL: `None` is the C's NULL, which is
/// not a registered protocol, so nothing is read and no callback runs.
/// `call` is the C's `enum_cb`: `None` is the C's NULL callback, which the C
/// would dereference; here it returns before any read (the one intentional
/// difference). A `false` return stops the walk at once, also between two
/// matches of one entry.
pub fn enumerate_with_protocol<'p, 'l, Id>(
    protocol: Option<&'p [u8]>,
    registered: impl FnOnce(&'p [u8]) -> bool,
    count: impl Fn() -> usize,
    flags: impl Fn(usize) -> u32,
    protocols: impl Fn(usize) -> Option<&'l [u8]>,
    id: impl Fn(usize) -> Id,
    call: Option<impl FnMut(Id) -> bool>,
) {
    let Some(mut call) = call else {
        return;
    };
    let Some(protocol) = protocol else {
        return;
    };
    if !registered(protocol) {
        return;
    }
    let mut index = 0usize;
    while index < count() {
        if flags(index) & crate::video_checks::OBS_OUTPUT_SERVICE != 0 {
            let matches = protocols(index).map_or(0, |list| count_matches(list, protocol));
            let mut delivered = 0usize;
            while delivered < matches {
                if !call(id(index)) {
                    return;
                }
                delivered = delivered.wrapping_add(1);
            }
        }
        index = index.wrapping_add(1);
    }
}
