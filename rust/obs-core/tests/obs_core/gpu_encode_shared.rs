//! Tier 1: which outputs more than one of the GPU encode thread's parallel
//! jobs delivers to (`obs_core::gpu_encode_shared`, #7707).
use std::ffi::c_void;
use std::ptr;

use obs_core::ffi::gpu_encode_shared::obs_gpu_encode_mark_shared;
use obs_core::gpu_encode_shared::{OutputRef, mark_shared};

fn out(id: usize) -> *mut c_void {
    ptr::without_provenance_mut(id)
}

fn flags(refs: &[OutputRef]) -> Vec<(bool, bool)> {
    refs.iter()
        .map(|r| (r.shares, r.shares_non_interleaved))
        .collect()
}

#[test]
fn two_jobs_on_one_output_share_it() {
    let mut refs = [
        OutputRef::new(out(1), 0, false),
        OutputRef::new(out(1), 1, false),
    ];
    mark_shared(&mut refs);
    assert_eq!(flags(&refs), [(true, false), (true, false)]);
}

#[test]
fn an_output_without_audio_is_shared_non_interleaved() {
    let mut refs = [
        OutputRef::new(out(1), 0, true),
        OutputRef::new(out(1), 1, true),
    ];
    mark_shared(&mut refs);
    assert_eq!(flags(&refs), [(true, true), (true, true)]);
}

#[test]
fn one_job_listing_an_output_twice_does_not_share_it() {
    let mut refs = [
        OutputRef::new(out(1), 0, true),
        OutputRef::new(out(1), 0, true),
    ];
    mark_shared(&mut refs);
    assert_eq!(flags(&refs), [(false, false), (false, false)]);
}

#[test]
fn disjoint_outputs_share_nothing() {
    let mut refs = [
        OutputRef::new(out(1), 0, true),
        OutputRef::new(out(2), 1, true),
        OutputRef::new(out(3), 2, false),
    ];
    mark_shared(&mut refs);
    assert_eq!(flags(&refs), [(false, false); 3]);
}

#[test]
fn only_the_refs_of_the_shared_output_are_marked() {
    // Jobs 0 and 2 both deliver to output 1 (no audio); job 1's output 2
    // and job 2's output 3 are its own.
    let mut refs = [
        OutputRef::new(out(1), 0, true),
        OutputRef::new(out(2), 1, false),
        OutputRef::new(out(3), 2, false),
        OutputRef::new(out(1), 2, true),
    ];
    mark_shared(&mut refs);
    assert_eq!(
        flags(&refs),
        [(true, true), (false, false), (false, false), (true, true)]
    );
}

#[test]
fn the_earlier_refs_audio_flag_decides_as_in_the_c() {
    let mut refs = [
        OutputRef::new(out(1), 0, false),
        OutputRef::new(out(1), 1, true),
    ];
    mark_shared(&mut refs);
    assert_eq!(flags(&refs), [(true, false), (true, false)]);
}

#[test]
fn set_flags_stay_set() {
    let mut refs = [OutputRef::new(out(1), 0, false)];
    refs[0].shares = true;
    refs[0].shares_non_interleaved = true;
    mark_shared(&mut refs);
    assert_eq!(flags(&refs), [(true, true)]);
}

#[test]
fn the_c_entry_marks_and_takes_null() {
    let mut refs = [
        OutputRef::new(out(7), 0, true),
        OutputRef::new(out(7), 3, true),
    ];
    // SAFETY: two initialised refs, nothing else touches them.
    unsafe { obs_gpu_encode_mark_shared(refs.as_mut_ptr(), refs.len()) };
    assert_eq!(flags(&refs), [(true, true), (true, true)]);
    // SAFETY: NULL is allowed and read for no ref.
    unsafe { obs_gpu_encode_mark_shared(ptr::null_mut(), 4) };
    let mut none: [OutputRef; 0] = [];
    // SAFETY: no refs.
    unsafe { obs_gpu_encode_mark_shared(none.as_mut_ptr(), 0) };
}
