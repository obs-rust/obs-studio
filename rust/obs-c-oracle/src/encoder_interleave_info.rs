//! `oracle_*` build of the extracted `libobs/obs-encoder-interleave-info.c.h`
//! (oracle/encoder_interleave_info.c) and the real-named field adapters of
//! `libobs/obs-encoder-interleave-info-fields.c.h` over two recording
//! fixture encoders (#7378).
//!
//! A case arms both encoders with the four fields and says which one is
//! queried. The C reference ([`oracle_encoder_interleave_info_original`])
//! and a candidate (`obs_output::ffi::encoder_interleave_info`'s export)
//! run on it; [`oracle_encoder_interleave_info_probe`] reports whether the
//! result, the adapters' read order (`"NDFG"`) or the encoders changed. The
//! real-named adapters forward every encoder that is not one of the
//! fixture's own to the handlers installed through
//! [`oracle_encoder_interleave_info_foreign`], which is how the interleave
//! parity fixture reaches them.
//!
//! The oracle is a dev-only crate of C and does not depend on the port
//! crates, so [`EiInfo`] mirrors `struct obs_encoder_interleave_info` with
//! the same `#[repr(C)]` layout; the parity test converts field by field.
//!
//! One room is armed at a time per thread; the caller serializes (see
//! `tests/output/encoder_interleave_info_parity.rs`).

use core::ffi::c_void;

/// `struct obs_encoder_interleave_info` (`obs-internal.h`), by value.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct EiInfo {
    pub timebase_num: u32,
    pub timebase_den: u32,
    pub framesize: usize,
    /// `struct obs_encoder_group *`; NULL without a group.
    pub group: *mut c_void,
}

/// One run's armed fixture: the two encoders' fields, and which one is
/// queried.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct EiCase {
    pub first: EiInfo,
    pub second: EiInfo,
    pub flags: u8,
}

/// Where the real `struct obs_encoder` puts the four fields the adapters
/// read, and how wide each is.
#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct EiLayout {
    pub framesize_offset: usize,
    pub framesize_size: usize,
    pub timebase_num_offset: usize,
    pub timebase_num_size: usize,
    pub timebase_den_offset: usize,
    pub timebase_den_size: usize,
    pub encoder_group_offset: usize,
    pub encoder_group_size: usize,
}

/// Query the second fixture encoder instead of the first (`EI_SECOND`).
pub const SECOND: u8 = 0x01;
/// The returned structs differ ([`oracle_encoder_interleave_info_probe`]).
pub const DIFF_INFO: u32 = 0x01;
/// The candidate's reads are not the four adapters once each in order.
pub const DIFF_TRACE: u32 = 0x02;
/// A fixture encoder changed.
pub const DIFF_ENCODERS: u32 = 0x04;
/// Bad arguments.
pub const BAD_ARGS: u32 = 0x100;

/// The candidate query the probe runs (`ei_query_fn`).
pub type Query = unsafe extern "C" fn(*const c_void) -> EiInfo;
/// A foreign `timebase_num`/`timebase_den` handler (`ei_foreign_u32_fn`).
pub type ForeignU32 = unsafe extern "C" fn(*const c_void) -> u32;
/// A foreign `framesize` handler (`ei_foreign_size_fn`).
pub type ForeignSize = unsafe extern "C" fn(*const c_void) -> usize;
/// A foreign `group` handler (`ei_foreign_group_fn`).
pub type ForeignGroup = unsafe extern "C" fn(*const c_void) -> *mut c_void;

unsafe extern "C" {
    /// Store this thread's handlers for encoders the fixture does not own.
    pub fn oracle_encoder_interleave_info_foreign(
        timebase_num: ForeignU32,
        timebase_den: ForeignU32,
        framesize: ForeignSize,
        group: ForeignGroup,
    );
    /// Run `query` and the original on `case`; 0 when they agree, else the
    /// `DIFF_*` bits, or [`BAD_ARGS`].
    pub fn oracle_encoder_interleave_info_probe(query: Query, case: *const EiCase) -> u32;
    /// The original's result, and whether the encoders came back unchanged.
    pub fn oracle_encoder_interleave_info_original(
        case: *const EiCase,
        untouched: *mut bool,
    ) -> EiInfo;
    /// The real `struct obs_encoder` field offsets and sizes.
    pub fn oracle_encoder_interleave_info_layout(out: *mut EiLayout);
    /// The real-named adapters against the real fields.
    pub fn oracle_encoder_interleave_info_adapters() -> bool;
}
