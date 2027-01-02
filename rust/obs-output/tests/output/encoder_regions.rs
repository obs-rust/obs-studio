//! The owner of an encoder's regions of interest
//! (`obs_output::ffi::encoder_regions`, #7706) on a C encoder: each side reads what
//! the other stored, and the encoder's own mutex is held for exactly as long as the
//! value lives. What adding, clearing and listing do is compared with the original
//! C in `encoder_roi_list_parity` and `encoder_clear_roi_parity`.
#![allow(unsafe_code)]

use super::encoder_roi_list::{bits, rect};
use core::ffi::c_void;
use core::ptr::NonNull;
use obs_output::encoder_roi::Roi;
use obs_output::ffi::encoder_regions::{EncoderRegions, peek_changes, peek_len};

unsafe extern "C" {
    fn oracle_encoder_regions_new() -> *mut c_void;
    fn oracle_encoder_regions_delete(encoder: *mut c_void);
    fn oracle_encoder_regions_push(encoder: *mut c_void, region: *const Roi);
    fn oracle_encoder_regions_get(encoder: *mut c_void, regions: *mut Roi, max: usize) -> usize;
    fn oracle_encoder_regions_changes(encoder: *mut c_void) -> u32;
    fn oracle_encoder_regions_set_changes(encoder: *mut c_void, changes: u32);
    fn oracle_encoder_regions_is_locked(encoder: *mut c_void) -> bool;
}

struct Encoder(NonNull<c_void>);

// SAFETY: the tests change the regions under the mutex, or from one thread.
unsafe impl Sync for Encoder {}

impl Encoder {
    fn new() -> Self {
        // SAFETY: a plain allocation, freed in drop.
        Self(NonNull::new(unsafe { oracle_encoder_regions_new() }).unwrap())
    }
    fn lock(&self) -> EncoderRegions {
        // SAFETY: a live encoder; no test locks twice on one thread.
        unsafe { EncoderRegions::lock(self.0) }
    }
    fn c_push(&self, region: &Roi) {
        // SAFETY: a live encoder that nobody else uses, and a readable region.
        unsafe { oracle_encoder_regions_push(self.0.as_ptr(), region) };
    }
    /// The regions as C reads them.
    fn c_regions(&self) -> Vec<[u32; 5]> {
        let mut regions = [Roi::default(); 64];
        // SAFETY: a live encoder, and room for 64 regions.
        let len = unsafe { oracle_encoder_regions_get(self.0.as_ptr(), regions.as_mut_ptr(), 64) };
        regions[..len].iter().map(bits).collect()
    }
    fn c_changes(&self) -> u32 {
        // SAFETY: a live encoder.
        unsafe { oracle_encoder_regions_changes(self.0.as_ptr()) }
    }
    /// Whether any thread holds the mutex, asked on a thread of its own.
    fn is_locked(&self) -> bool {
        std::thread::scope(|scope| {
            scope
                // SAFETY: a live encoder.
                .spawn(|| unsafe { oracle_encoder_regions_is_locked(self.0.as_ptr()) })
                .join()
                .unwrap()
        })
    }
}

impl Drop for Encoder {
    fn drop(&mut self) {
        // SAFETY: a live test encoder whose mutex nobody holds, freed once.
        unsafe { oracle_encoder_regions_delete(self.0.as_ptr()) }
    }
}

fn region(n: u32) -> Roi {
    rect(n, n + 16, n + 1, n + 20, 0.5)
}

#[test]
fn the_owner_reads_what_c_stored() {
    let encoder = Encoder::new();
    for n in 0..3 {
        encoder.c_push(&region(n));
    }
    // SAFETY: a live encoder.
    unsafe { oracle_encoder_regions_set_changes(encoder.0.as_ptr(), u32::MAX) };
    let mut regions = encoder.lock();
    assert_eq!(regions.len(), 3);
    assert_eq!(regions.changes(), u32::MAX);
    for n in 0..3 {
        assert_eq!(bits(regions.get(n as usize).unwrap()), bits(&region(n)));
    }
    assert!(regions.get(3).is_none());
    assert!(regions.get(usize::MAX).is_none());
}

#[test]
fn c_reads_what_the_owner_stored() {
    let encoder = Encoder::new();
    let mut regions = encoder.lock();
    // Past several growths of the array.
    for n in 0..40 {
        regions.push(&region(n));
    }
    regions.set_changes(7);
    regions.get(1).unwrap().top = 99;
    drop(regions);
    let mut expected: Vec<_> = (0..40).map(|n| bits(&region(n))).collect();
    expected[1][0] = 99;
    assert_eq!(encoder.c_regions(), expected);
    assert_eq!(encoder.c_changes(), 7);
    // C can add to the array that Rust allocated.
    encoder.c_push(&region(40));
    expected.push(bits(&region(40)));
    assert_eq!(encoder.c_regions(), expected);
}

#[test]
fn truncate_only_shortens_the_list() {
    let encoder = Encoder::new();
    let mut regions = encoder.lock();
    for n in 0..4 {
        regions.push(&region(n));
    }
    regions.truncate(5);
    assert_eq!(regions.len(), 4);
    regions.truncate(2);
    assert_eq!(regions.len(), 2);
    assert!(regions.get(2).is_none());
    regions.truncate(0);
    assert!(regions.is_empty());
    assert_eq!(regions.changes(), 0);
    regions.push(&region(9));
    drop(regions);
    assert_eq!(encoder.c_regions(), [bits(&region(9))]);
}

#[test]
fn the_mutex_is_held_while_the_value_lives() {
    let encoder = Encoder::new();
    assert!(!encoder.is_locked());
    let regions = encoder.lock();
    assert!(encoder.is_locked());
    drop(regions);
    assert!(!encoder.is_locked());
}

/// The getters of a plugin, called from the callback that lists the regions.
#[test]
fn a_peek_does_not_wait_for_the_mutex() {
    let encoder = Encoder::new();
    let mut regions = encoder.lock();
    regions.push(&region(0));
    regions.set_changes(1);
    // SAFETY: a live encoder.
    unsafe {
        assert_eq!(peek_len(encoder.0), 1);
        assert_eq!(peek_changes(encoder.0), 1);
    }
    assert!(encoder.is_locked());
}

/// Four threads add regions: with the mutex, none gets lost.
#[test]
fn threads_take_turns() {
    const EACH: u32 = 500;
    let encoder = Encoder::new();
    std::thread::scope(|scope| {
        for _ in 0..4 {
            scope.spawn(|| {
                for n in 0..EACH {
                    let mut regions = encoder.lock();
                    regions.push(&region(n));
                    let changes = regions.changes();
                    regions.set_changes(changes + 1);
                }
            });
        }
    });
    let mut regions = encoder.lock();
    assert_eq!(regions.len(), 4 * EACH as usize);
    assert_eq!(regions.changes(), 4 * EACH);
    let mut tops: Vec<u32> = (0..regions.len())
        .map(|index| regions.get(index).unwrap().top)
        .collect();
    tops.sort_unstable();
    let expected: Vec<u32> = (0..EACH).flat_map(|n| [n; 4]).collect();
    assert_eq!(tops, expected);
}
