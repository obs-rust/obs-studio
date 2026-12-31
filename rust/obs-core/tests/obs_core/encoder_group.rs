//! The owner of an encoder group's members (`obs_core::ffi::encoder_group`,
//! #7706) on C groups and encoders: C reads back what it stored, it finds what C
//! stored, and the mutex is held exactly as long as the value lives. What the
//! group functions do with the list is compared with the original C in
//! `obs-output` and `obs-encoder`.

use std::ffi::{c_int, c_void};
use std::ptr::NonNull;

use obs_core::ffi::encoder_group::{EncoderGroup, group_of};
use proptest::prelude::*;

unsafe extern "C" {
    fn oracle_encoder_group_new() -> *mut c_void;
    fn oracle_encoder_group_delete(group: *mut c_void);
    fn oracle_encoder_group_encoder_new() -> *mut c_void;
    fn oracle_encoder_group_encoder_delete(encoder: *mut c_void);
    fn oracle_encoder_group_add(group: *mut c_void, encoder: *mut c_void);
    fn oracle_encoder_group_num(group: *const c_void) -> usize;
    fn oracle_encoder_group_has_array(group: *const c_void) -> bool;
    fn oracle_encoder_group_at(group: *const c_void, idx: usize) -> *mut c_void;
    fn oracle_encoder_group_of(encoder: *const c_void) -> *mut c_void;
    fn oracle_encoder_group_held(held: *mut c_int, locks: *mut c_int);
}

/// Groups and encoders that this thread alone reaches.
struct Fixture {
    groups: Vec<NonNull<c_void>>,
    encoders: Vec<NonNull<c_void>>,
}

impl Fixture {
    fn new(groups: usize, encoders: usize) -> Self {
        // SAFETY: plain allocations, freed in drop.
        unsafe {
            Self {
                groups: (0..groups)
                    .map(|_| NonNull::new(oracle_encoder_group_new()).unwrap())
                    .collect(),
                encoders: (0..encoders)
                    .map(|_| NonNull::new(oracle_encoder_group_encoder_new()).unwrap())
                    .collect(),
            }
        }
    }
    /// C puts an encoder into a group.
    fn add(&self, group: usize, encoder: usize) {
        // SAFETY: a live group and encoder.
        unsafe {
            oracle_encoder_group_add(self.groups[group].as_ptr(), self.encoders[encoder].as_ptr());
        }
    }
    fn lock(&self, group: usize) -> EncoderGroup {
        // SAFETY: a live group that outlives the value, locked once at a time.
        unsafe { EncoderGroup::lock(self.groups[group]) }
    }
    /// The members as C reads them, as indexes of `encoders`.
    fn members(&self, group: usize) -> Vec<usize> {
        let group = self.groups[group].as_ptr();
        // SAFETY: a live group, and indexes below its count.
        unsafe {
            (0..oracle_encoder_group_num(group))
                .map(|idx| self.index(oracle_encoder_group_at(group, idx)).unwrap())
                .collect()
        }
    }
    fn index(&self, encoder: *mut c_void) -> Option<usize> {
        self.encoders.iter().position(|e| e.as_ptr() == encoder)
    }
    /// The group an encoder points at, as C reads it.
    fn link(&self, encoder: usize) -> Option<usize> {
        // SAFETY: a live encoder.
        let group = unsafe { oracle_encoder_group_of(self.encoders[encoder].as_ptr()) };
        self.groups.iter().position(|g| g.as_ptr() == group)
    }
    fn has_array(&self, group: usize) -> bool {
        // SAFETY: a live group.
        unsafe { oracle_encoder_group_has_array(self.groups[group].as_ptr()) }
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        // SAFETY: live test objects, freed once.
        unsafe {
            for group in &self.groups {
                oracle_encoder_group_delete(group.as_ptr());
            }
            for encoder in &self.encoders {
                oracle_encoder_group_encoder_delete(encoder.as_ptr());
            }
        }
    }
}

/// How often this thread holds a group's mutex, and how often it locked one.
fn held() -> (c_int, c_int) {
    let (mut held, mut locks) = (0, 0);
    // SAFETY: two integers for C to fill.
    unsafe { oracle_encoder_group_held(&raw mut held, &raw mut locks) };
    (held, locks)
}

#[test]
fn c_reads_who_joined_and_their_group() {
    let f = Fixture::new(2, 3);
    f.add(0, 0);
    let group = f.lock(0);
    // SAFETY: live encoders in no group.
    unsafe {
        group.join(f.encoders[2]);
        group.join(f.encoders[1]);
    }
    assert_eq!(group.len(), 3);
    assert!(!group.is_empty());
    drop(group);
    assert_eq!(f.members(0), [0, 2, 1]);
    assert!(f.members(1).is_empty());
    assert_eq!([f.link(0), f.link(1), f.link(2)], [Some(0); 3]);
}

#[test]
fn an_encoder_that_leaves_has_no_group_and_the_others_keep_their_order() {
    let f = Fixture::new(1, 3);
    (0..3).for_each(|encoder| f.add(0, encoder));
    let group = f.lock(0);
    // SAFETY: a live member.
    unsafe { group.leave(f.encoders[1]) };
    assert_eq!(f.members(0), [0, 2]);
    assert_eq!([f.link(0), f.link(1), f.link(2)], [Some(0), None, Some(0)]);
}

#[test]
fn the_group_of_an_encoder_is_the_one_c_stored() {
    let f = Fixture::new(2, 2);
    f.add(1, 0);
    // SAFETY: live encoders that no other thread moves.
    unsafe {
        assert_eq!(group_of(f.encoders[0]), Some(f.groups[1]));
        assert_eq!(group_of(f.encoders[1]), None);
    }
}

#[test]
fn a_member_is_the_one_c_stored_and_none_past_the_end() {
    let f = Fixture::new(1, 2);
    f.add(0, 1);
    f.add(0, 0);
    let group = f.lock(0);
    assert_eq!(group.member(0), Some(f.encoders[1]));
    assert_eq!(group.member(1), Some(f.encoders[0]));
    assert_eq!(group.member(2), None);
}

#[test]
fn a_group_that_goes_unlinks_each_member_and_frees_the_list() {
    let f = Fixture::new(1, 2);
    f.add(0, 0);
    f.add(0, 1);
    let group = f.lock(0);
    assert_eq!(group.unlink(0), Some(f.encoders[0]));
    assert_eq!([f.link(0), f.link(1)], [None, Some(0)]);
    assert_eq!(group.len(), 2, "the list stays until it is freed");
    assert_eq!(group.unlink(1), Some(f.encoders[1]));
    assert_eq!(f.link(1), None);
    assert_eq!(group.unlink(2), None);
    group.free();
    assert!(group.is_empty());
    assert!(!f.has_array(0));
    assert_eq!(group.unlink(0), None);
}

#[test]
fn the_mutex_is_held_as_long_as_the_value_lives() {
    let f = Fixture::new(1, 0);
    assert_eq!(held(), (0, 0));
    let group = f.lock(0);
    assert_eq!(held(), (1, 1));
    drop(group);
    assert_eq!(held(), (0, 1));
}

#[test]
fn a_held_mutex_can_be_handed_on() {
    let f = Fixture::new(1, 0);
    // As the last stop, which hands its locked group to the destruction.
    let locked = f.lock(0).into_locked();
    assert_eq!(locked, f.groups[0]);
    assert_eq!(held(), (1, 1), "still held");
    // SAFETY: this thread holds the mutex of the live group.
    let group = unsafe { EncoderGroup::from_locked(locked) };
    assert_eq!(held(), (1, 1), "not taken again");
    drop(group);
    assert_eq!(held(), (0, 1));
}

proptest! {
    /// Any moves between groups leave the lists and pointers a model has.
    #[test]
    fn any_moves_match_a_model(moves in prop::collection::vec((0..4_usize, 0..4_usize), 0..40)) {
        let f = Fixture::new(3, 4);
        let mut model: [Vec<usize>; 3] = Default::default();
        for (encoder, to) in moves {
            let from = model.iter().position(|members| members.contains(&encoder));
            // SAFETY: a live encoder that this thread alone moves.
            let have = unsafe { group_of(f.encoders[encoder]) };
            prop_assert_eq!(have, from.map(|group| f.groups[group]));
            if let Some(from) = from {
                // SAFETY: a live member of this group.
                unsafe { f.lock(from).leave(f.encoders[encoder]) };
                model[from].retain(|&member| member != encoder);
            }
            if to < 3 {
                // SAFETY: a live encoder that just left its group.
                unsafe { f.lock(to).join(f.encoders[encoder]) };
                model[to].push(encoder);
            }
        }
        for (group, members) in model.iter().enumerate() {
            prop_assert_eq!(&f.members(group), members);
            for &encoder in members {
                prop_assert_eq!(f.link(encoder), Some(group));
            }
        }
        prop_assert_eq!(held().0, 0);
    }
}
