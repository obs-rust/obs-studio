//! The owner of an encoder's audio buffers and pts
//! (`obs_core::ffi::encoder_frames`, #7706) on a C encoder: each side reads what
//! the other stored, on the right plane. What the media threads do with them is
//! compared with the original C in `obs-output`.

use std::ffi::c_void;
use std::ptr::{self, NonNull};

use obs_core::ffi::encoder_frames::{EncoderFrames, PLANES};
use obs_util::ffi::darray::bfree;

unsafe extern "C" {
    fn oracle_encoder_frames_new(frame_bytes: usize) -> *mut c_void;
    fn oracle_encoder_frames_delete(encoder: *mut c_void);
    fn oracle_encoder_frames_pts(encoder: *mut c_void, store: *const i64) -> i64;
    fn oracle_encoder_frames_push(encoder: *mut c_void, plane: usize, data: *const u8, size: usize);
    fn oracle_encoder_frames_peek(
        encoder: *mut c_void,
        plane: usize,
        data: *mut u8,
        size: usize,
    ) -> usize;
    fn oracle_encoder_frames_output(encoder: *const c_void, plane: usize) -> *const u8;
}

/// The bytes of a frame in every test.
const FRAME: usize = 6;

/// An encoder that this thread alone reaches.
struct Encoder(NonNull<c_void>);

impl Encoder {
    fn new() -> Self {
        // SAFETY: a plain allocation, freed in drop.
        Self(NonNull::new(unsafe { oracle_encoder_frames_new(FRAME) }).unwrap())
    }
    fn own(&self) -> EncoderFrames {
        // SAFETY: a live encoder without a connection, on its only thread.
        unsafe { EncoderFrames::of(self.0) }
    }
    /// `cur_pts` as C reads it.
    fn pts(&self) -> i64 {
        // SAFETY: a live encoder; NULL stores nothing.
        unsafe { oracle_encoder_frames_pts(self.0.as_ptr(), ptr::null()) }
    }
    fn push(&self, plane: usize, data: &[u8]) {
        // SAFETY: a live encoder and its plane; C copies the bytes.
        unsafe { oracle_encoder_frames_push(self.0.as_ptr(), plane, data.as_ptr(), data.len()) };
    }
    /// What waits in `plane` as C reads it.
    fn input(&self, plane: usize) -> Vec<u8> {
        let mut data = vec![0; 64];
        // SAFETY: a live encoder and its plane; C writes at most the given size.
        let size = unsafe {
            oracle_encoder_frames_peek(self.0.as_ptr(), plane, data.as_mut_ptr(), data.len())
        };
        data.truncate(size);
        data
    }
    fn output(&self, plane: usize) -> Vec<u8> {
        // SAFETY: every output buffer of a test encoder has FRAME bytes.
        unsafe {
            let buffer = oracle_encoder_frames_output(self.0.as_ptr(), plane);
            std::slice::from_raw_parts(buffer, FRAME).to_vec()
        }
    }
}

impl Drop for Encoder {
    fn drop(&mut self) {
        // SAFETY: a live test encoder, freed once.
        unsafe { oracle_encoder_frames_delete(self.0.as_ptr()) }
    }
}

/// Bytes that differ per plane.
fn bytes(plane: usize, len: usize) -> Vec<u8> {
    (0..len)
        .map(|i| u8::try_from(plane * 16 + i % 16).unwrap())
        .collect()
}

#[test]
fn both_sides_share_the_pts() {
    let encoder = Encoder::new();
    let own = encoder.own();
    assert_eq!(own.pts(), 0);
    own.set_pts(i64::MIN + 3);
    assert_eq!(encoder.pts(), i64::MIN + 3);
    let last = i64::MAX;
    // SAFETY: a live encoder, and a value for C to read.
    unsafe { oracle_encoder_frames_pts(encoder.0.as_ptr(), &raw const last) };
    assert_eq!(own.pts(), i64::MAX);
}

#[test]
fn a_push_reaches_its_plane_and_no_other() {
    for plane in 0..PLANES {
        let encoder = Encoder::new();
        let own = encoder.own();
        encoder.push(plane, &[9]);
        let data = bytes(plane, 10);
        // SAFETY: ten bytes of this test.
        unsafe { own.push_input(plane, data.as_ptr(), data.len()) };
        assert_eq!(encoder.input(plane), [&[9][..], &data].concat());
        assert!(
            (0..PLANES)
                .filter(|&other| other != plane)
                .all(|other| encoder.input(other).is_empty())
        );
        // What waits is counted on plane 0.
        assert_eq!(own.buffered(), if plane == 0 { 11 } else { 0 });
    }
}

#[test]
fn a_frame_moves_to_the_output_buffer_of_its_plane() {
    let encoder = Encoder::new();
    let own = encoder.own();
    for plane in 0..PLANES {
        encoder.push(plane, &bytes(plane, 2 * FRAME + 1));
    }
    for (frame, left) in [(0, FRAME + 1), (1, 1)] {
        for plane in 0..PLANES {
            // SAFETY: a whole frame waits, and the output buffer holds one.
            unsafe { own.pop_frame(plane, FRAME) };
            let all = bytes(plane, 2 * FRAME + 1);
            assert_eq!(encoder.output(plane), all[frame * FRAME..][..FRAME]);
            assert_eq!(encoder.input(plane), all[all.len() - left..]);
            assert_eq!(own.output(plane).cast_const(), unsafe {
                oracle_encoder_frames_output(encoder.0.as_ptr(), plane)
            });
        }
    }
}

#[test]
fn taken_input_is_the_callers_and_the_deque_starts_again() {
    let encoder = Encoder::new();
    let own = encoder.own();
    let data = bytes(3, 12);
    encoder.push(3, &data);
    let taken = own.take_input(3);
    // SAFETY: the deque was never popped, so its block starts with the bytes.
    assert_eq!(unsafe { std::slice::from_raw_parts(taken, 12) }, data);
    assert!(encoder.input(3).is_empty());
    // SAFETY: the taken block, pushed from its fourth byte, then freed once.
    unsafe {
        own.push_input(3, taken.add(4), 8);
        bfree(taken.cast());
    }
    assert_eq!(encoder.input(3), data[4..]);
    assert!(own.take_input(5).is_null(), "a deque without a block");
}

#[test]
fn freeing_the_input_empties_one_plane() {
    let encoder = Encoder::new();
    let own = encoder.own();
    encoder.push(0, &bytes(0, 5));
    encoder.push(1, &bytes(1, 5));
    own.free_input(0);
    own.free_input(0);
    assert_eq!(own.buffered(), 0);
    assert_eq!(encoder.input(1), bytes(1, 5));
}

#[test]
#[should_panic(expected = "plane")]
fn a_plane_past_the_last_is_refused() {
    let encoder = Encoder::new();
    encoder.own().free_input(PLANES);
}
