//! The owner of an encoder's callback list
//! (`obs_core::ffi::encoder_callbacks`, #7706) on a C encoder: what it adds C
//! reads back, it finds and removes what C added, and the mutex is held exactly
//! as long as the value lives. What an encoder's start, stop, full stop and
//! packets do with the list is compared with the original C in `obs-output`
//! and `obs-encoder` (`encoder_start_parity` and its neighbours).

use std::ffi::{c_int, c_void};
use std::ptr::{self, NonNull};

use obs_core::ffi::encoder_callbacks::{EncoderCallbacks, NewPacket};
use proptest::prelude::*;

/// `struct encoder_callback`.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
struct Entry {
    sent_first_packet: bool,
    new_packet: NewPacket,
    param: *mut c_void,
}

unsafe extern "C" {
    fn oracle_encoder_callbacks_new() -> *mut c_void;
    fn oracle_encoder_callbacks_free(encoder: *mut c_void);
    fn oracle_encoder_callbacks_push(
        encoder: *mut c_void,
        new_packet: NewPacket,
        param: *mut c_void,
        sent: bool,
    );
    fn oracle_encoder_callbacks_num(encoder: *const c_void) -> usize;
    fn oracle_encoder_callbacks_has_array(encoder: *const c_void) -> bool;
    fn oracle_encoder_callbacks_at(encoder: *const c_void, idx: usize) -> *const Entry;
    fn oracle_encoder_callbacks_held(held: *mut c_int, locks: *mut c_int);
}

// Two callbacks with different bodies, so no linker folds them into one.
static CALLS: [std::sync::atomic::AtomicU32; 2] =
    [const { std::sync::atomic::AtomicU32::new(0) }; 2];
unsafe extern "C" fn first() {
    CALLS[0].fetch_add(1, std::sync::atomic::Ordering::Relaxed);
}
unsafe extern "C" fn second() {
    CALLS[1].fetch_add(3, std::sync::atomic::Ordering::Relaxed);
}

/// A callback and a parameter that is only compared.
type Id = (bool, usize);

fn callback(id: Id) -> NewPacket {
    let callback: unsafe extern "C" fn() = if id.0 { first } else { second };
    callback as NewPacket
}
fn param(id: Id) -> *mut c_void {
    ptr::without_provenance_mut(id.1)
}

struct Encoder(NonNull<c_void>);

impl Encoder {
    /// An encoder whose list C filled.
    fn new(entries: &[(Id, bool)]) -> Self {
        // SAFETY: a new test encoder, which this thread alone reaches.
        unsafe {
            let encoder = NonNull::new(oracle_encoder_callbacks_new()).unwrap();
            for &(id, sent) in entries {
                oracle_encoder_callbacks_push(encoder.as_ptr(), callback(id), param(id), sent);
            }
            Self(encoder)
        }
    }
    fn lock(&self) -> EncoderCallbacks {
        // SAFETY: a live encoder that outlives the value in every test.
        unsafe { EncoderCallbacks::lock(self.0) }
    }
    /// The list as C reads it.
    fn entries(&self) -> Vec<(Id, bool)> {
        // SAFETY: a live encoder that no other thread reaches, and indexes
        // below its count.
        unsafe {
            (0..oracle_encoder_callbacks_num(self.0.as_ptr()))
                .map(|idx| {
                    let entry = *oracle_encoder_callbacks_at(self.0.as_ptr(), idx);
                    let is_first = entry.new_packet == callback((true, 0));
                    ((is_first, entry.param.addr()), entry.sent_first_packet)
                })
                .collect()
        }
    }
}

impl Drop for Encoder {
    fn drop(&mut self) {
        // SAFETY: a live test encoder, freed once.
        unsafe { oracle_encoder_callbacks_free(self.0.as_ptr()) }
    }
}

/// How often this thread holds the mutex, and how often it locked it.
fn held() -> (c_int, c_int) {
    let (mut held, mut locks) = (0, 0);
    // SAFETY: two integers for C to fill.
    unsafe { oracle_encoder_callbacks_held(&raw mut held, &raw mut locks) };
    (held, locks)
}

const A: Id = (true, 8);
const B: Id = (false, 8);
const C: Id = (true, 16);

#[test]
fn c_reads_what_the_owner_added() {
    let encoder = Encoder::new(&[(A, true)]);
    let list = encoder.lock();
    list.push(callback(B), param(B));
    list.push(callback(C), param(C));
    assert_eq!(list.len(), 3);
    drop(list);
    assert_eq!(encoder.entries(), [(A, true), (B, false), (C, false)]);
}

#[test]
fn an_entry_is_found_by_its_callback_and_its_parameter() {
    let encoder = Encoder::new(&[(A, true), (B, false), (C, false), (A, false)]);
    let list = encoder.lock();
    assert_eq!(list.position(callback(A), param(A)), Some(0), "the first");
    assert_eq!(list.position(callback(B), param(B)), Some(1));
    assert_eq!(list.position(callback(C), param(C)), Some(2));
    assert_eq!(list.position(callback(C), param((true, 24))), None);
    assert_eq!(list.position(ptr::null(), param(A)), None);
}

#[test]
fn a_removed_entry_leaves_the_others_in_order() {
    let encoder = Encoder::new(&[(A, true), (B, false), (C, true)]);
    let list = encoder.lock();
    list.remove(1);
    assert_eq!(encoder.entries(), [(A, true), (C, true)]);
    list.remove(2);
    assert_eq!(encoder.entries(), [(A, true), (C, true)], "past the end");
    list.remove(1);
    list.remove(0);
    assert!(list.is_empty());
    list.remove(0);
    assert_eq!(encoder.entries(), []);
}

#[test]
fn the_free_leaves_an_empty_list_without_an_array() {
    let encoder = Encoder::new(&[(A, true), (B, false)]);
    let list = encoder.lock();
    list.free();
    assert!(list.is_empty());
    // SAFETY: a live test encoder.
    assert!(!unsafe { oracle_encoder_callbacks_has_array(encoder.0.as_ptr()) });
    list.free();
    list.push(callback(C), param(C));
    assert_eq!(encoder.entries(), [(C, false)]);
}

#[test]
fn an_entry_is_the_one_c_stored_and_none_past_the_end() {
    let encoder = Encoder::new(&[(A, true), (B, false)]);
    let list = encoder.lock();
    for idx in 0..2 {
        // SAFETY: a live test encoder and an index below its count.
        let want = unsafe { oracle_encoder_callbacks_at(encoder.0.as_ptr(), idx) };
        assert_eq!(list.entry(idx).unwrap().as_ptr().cast_const().cast(), want);
    }
    assert_eq!(list.entry(2), None);
    list.free();
    assert_eq!(list.entry(0), None);
}

#[test]
fn the_mutex_is_held_as_long_as_the_value_lives_and_nests() {
    let encoder = Encoder::new(&[]);
    assert_eq!(held(), (0, 0));
    let outer = encoder.lock();
    assert_eq!(held(), (1, 1));
    // As a callback that stops its own output, on the encode thread.
    let inner = encoder.lock();
    inner.push(callback(A), param(A));
    assert_eq!(held(), (2, 2));
    drop(inner);
    assert_eq!(held(), (1, 2));
    assert_eq!(outer.len(), 1);
    drop(outer);
    assert_eq!(held(), (0, 2));
}

proptest! {
    /// Any starts, stops and frees leave the list a `Vec` model has.
    #[test]
    fn any_changes_match_a_model(ops in prop::collection::vec((0..8_u8, any::<bool>(), 1..4_usize), 0..40)) {
        let encoder = Encoder::new(&[]);
        let mut model: Vec<Id> = Vec::new();
        for (op, which, param_id) in ops {
            let id = (which, param_id * 8);
            let list = encoder.lock();
            let found = list.position(callback(id), param(id));
            prop_assert_eq!(found, model.iter().position(|have| *have == id));
            match (op, found) {
                (0, _) => {
                    list.free();
                    model.clear();
                }
                (1..=4, None) => {
                    list.push(callback(id), param(id));
                    model.push(id);
                }
                (5..=7, Some(index)) => {
                    list.remove(index);
                    model.remove(index);
                }
                _ => {}
            }
            prop_assert_eq!(list.len(), model.len());
        }
        let have: Vec<Id> = encoder.entries().into_iter().map(|(id, _)| id).collect();
        prop_assert_eq!(have, model);
    }
}
