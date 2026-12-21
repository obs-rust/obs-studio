//! Pure, device-free helpers of the D3D11 GPU timer exports: the
//! `D3D11_QUERY_DESC` builders, the non-blocking timestamp readback and the
//! `TIMESTAMP_DISJOINT` decoding, verbatim from
//! `libobs-d3d11/d3d11-timer-readback.hpp` and
//! `libobs-d3d11/d3d11-rebuild.cpp.hpp:287-311`.
//!
//! Only `core` is used here: no sibling or crate imports, no `#[no_mangle]`
//! and no `unsafe`. `rust/obs-graphics-d3d11/tests/d3d11/pure.rs` includes
//! this exact file with `#[path]` so Tier 1 tests call the production code
//! without linking the crate rlib, whose exports CGU would duplicate the
//! `obs-graphics` and `obs-c-oracle` symbols in `obs-tests-graphics`.

/// `D3D11_QUERY_TIMESTAMP` (`d3d11.h:6447`).
pub const D3D11_QUERY_TIMESTAMP: i32 = 2;
/// `D3D11_QUERY_TIMESTAMP_DISJOINT` (`d3d11.h:6448`).
pub const D3D11_QUERY_TIMESTAMP_DISJOINT: i32 = 3;
/// `D3D11_ASYNC_GETDATA_DONOTFLUSH` (`d3d11.h:6439`).
pub const D3D11_ASYNC_GETDATA_DONOTFLUSH: u32 = 1;
/// `S_OK` / `S_FALSE` (`shared/winerror.h`), the only two results the
/// readback accepts.
pub const S_OK: i32 = 0;
pub const S_FALSE: i32 = 1;

/// `D3D11_QUERY_DESC` (d3d11.h): 8 bytes.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct D3d11QueryDesc {
    pub query: i32,
    pub misc_flags: u32,
}

/// `D3D11_QUERY_DATA_TIMESTAMP_DISJOINT` (d3d11.h): 16 bytes,
/// `Frequency` at offset 0 and `Disjoint` at offset 8.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TimestampDisjoint {
    pub frequency: u64,
    pub disjoint: u32,
    pub pad: u32,
}

const _: () = {
    assert!(core::mem::size_of::<D3d11QueryDesc>() == 8);
    assert!(core::mem::size_of::<TimestampDisjoint>() == 16);
};

/// `gs_timer::Rebuild` / `gs_timer_range::Rebuild`'s query description
/// (`d3d11-rebuild.cpp.hpp:287-311`): the query type and no misc flags.
pub fn query_desc(query: i32) -> D3d11QueryDesc {
    D3d11QueryDesc {
        query,
        misc_flags: 0,
    }
}

impl TimestampDisjoint {
    /// Reads the little-endian `D3D11_QUERY_DATA_TIMESTAMP_DISJOINT` bytes
    /// `GetData` wrote.
    pub fn from_bytes(bytes: [u8; 16]) -> Self {
        Self {
            frequency: u64::from_le_bytes([
                bytes[0], bytes[1], bytes[2], bytes[3], bytes[4], bytes[5], bytes[6], bytes[7],
            ]),
            disjoint: u32::from_le_bytes([bytes[8], bytes[9], bytes[10], bytes[11]]),
            pad: u32::from_le_bytes([bytes[12], bytes[13], bytes[14], bytes[15]]),
        }
    }

    /// `disjoint` is a `BOOL`: any non-zero value means the timestamps are
    /// not comparable.
    pub fn is_disjoint(&self) -> bool {
        self.disjoint != 0
    }
}

/// `ReadTimerNonBlocking`'s arithmetic (`d3d11-timer-readback.hpp:30`):
/// `end - begin` with the oracle's unsigned wrap.
pub fn timer_ticks(begin: u64, end: u64) -> u64 {
    end.wrapping_sub(begin)
}

/// `ReadTimerNonBlocking` (`d3d11-timer-readback.hpp:18-32`): one
/// `GetData(..., D3D11_ASYNC_GETDATA_DONOTFLUSH)` call per query. `None` on
/// the first non-`S_OK` result, and the end query is then not called at
/// all.
pub fn read_timer_nonblocking<B, E>(get_begin: B, get_end: E) -> Option<u64>
where
    B: FnOnce(&mut u64) -> i32,
    E: FnOnce(&mut u64) -> i32,
{
    let mut begin = 0u64;
    if get_begin(&mut begin) != S_OK {
        return None;
    }
    let mut end = 0u64;
    if get_end(&mut end) != S_OK {
        return None;
    }
    Some(timer_ticks(begin, end))
}

/// `ReadTimerRangeNonBlocking` (`d3d11-timer-readback.hpp:34-50`): one
/// `GetData(..., D3D11_ASYNC_GETDATA_DONOTFLUSH)` call for the disjoint
/// query, decoded into its frequency and disjoint flag.
pub fn read_timer_range_nonblocking<G>(get_data: G) -> Option<TimestampDisjoint>
where
    G: FnOnce(&mut [u8; 16]) -> i32,
{
    let mut bytes = [0u8; 16];
    if get_data(&mut bytes) != S_OK {
        return None;
    }
    Some(TimestampDisjoint::from_bytes(bytes))
}
