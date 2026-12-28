//! Calls of the C ABI and their rules, for the tests and the fuzz targets
//! (`rust/obs-codec/fuzz`).

use core::ptr;

/// What `call` writes, after checking that it returns the same size without a
/// buffer, and that it leaves a buffer one byte short alone.
pub fn collect(call: impl Fn(*mut u8, usize) -> usize) -> Vec<u8> {
    let size = call(ptr::null_mut(), 0);
    let mut out = vec![0xeeu8; size + 1];
    if size > 0 {
        assert_eq!(call(out.as_mut_ptr(), size - 1), size);
        assert!(out.iter().all(|&byte| byte == 0xee), "wrote a short buffer");
    }
    assert_eq!(call(out.as_mut_ptr(), size), size);
    assert_eq!(out.pop(), Some(0xee), "wrote past the buffer");
    out
}

/// `OBS_OUTPUTS_CODEC_HEADER_OVERHEAD`.
pub const HEADER_OVERHEAD: usize = 40;

pub type HevcHeader = unsafe extern "C" fn(*const u8, usize, *mut u8, usize, *mut bool) -> usize;

/// The result and the header, after checking that `header` returns the same
/// without a buffer, leaves a buffer one byte short alone, writes no more than
/// its result, and stays below the overhead the C shim allocates.
pub fn collect_hevc_header(data: &[u8], header: HevcHeader) -> (usize, Option<Vec<u8>>) {
    let call = |out: *mut u8, capacity| {
        let mut has_header = false;
        // SAFETY: `data` is live and `out` has `capacity` bytes.
        let size = unsafe {
            header(
                data.as_ptr(),
                data.len(),
                out,
                capacity,
                &raw mut has_header,
            )
        };
        (size, has_header)
    };
    let (size, has_header) = call(ptr::null_mut(), 0);
    let mut out = vec![0xeeu8; size + 1];
    if size > 0 {
        assert_eq!(call(out.as_mut_ptr(), size - 1), (size, has_header));
        assert!(out.iter().all(|&byte| byte == 0xee), "wrote a short buffer");
    }
    assert_eq!(call(out.as_mut_ptr(), size), (size, has_header));
    assert_eq!(out.pop(), Some(0xee), "wrote past the buffer");
    if !has_header {
        assert!(out.iter().all(|&byte| byte == 0xee), "wrote no header");
        return (size, None);
    }
    assert!(size <= data.len() + HEADER_OVERHEAD);
    (size, Some(out))
}

pub type Av1Header = unsafe extern "C" fn(*const u8, usize, *mut u8, usize) -> usize;
pub type Av1Packet =
    unsafe extern "C" fn(*const u8, usize, *mut bool, *mut i32, *mut u8, usize) -> usize;

/// The header, if there is one, after the checks of [`collect`].
pub fn collect_av1_header(data: &[u8], header: Av1Header) -> Option<Vec<u8>> {
    // SAFETY: `data` is live and `out` has `capacity` bytes.
    let out = collect(|out, capacity| unsafe { header(data.as_ptr(), data.len(), out, capacity) });
    assert!(out.len() <= data.len() + HEADER_OVERHEAD);
    (!out.is_empty()).then_some(out)
}

/// The OBUs an output keeps, and the packet's keyframe flag and priority. Also
/// checks a buffer as long as the packet, which is what the plugin gives.
pub fn collect_av1_packet(
    data: &[u8],
    keyframe: bool,
    priority: i32,
    packet: Av1Packet,
) -> (Vec<u8>, bool, i32) {
    let rated = core::cell::Cell::new(None);
    let call = |out: *mut u8, capacity: usize| {
        let (mut keyframe, mut priority) = (keyframe, priority);
        // SAFETY: `data` is live and `out` has `capacity` bytes.
        let size = unsafe {
            packet(
                data.as_ptr(),
                data.len(),
                &raw mut keyframe,
                &raw mut priority,
                out,
                capacity,
            )
        };
        let rating = (keyframe, priority);
        assert_eq!(*rated.get().get_or_insert(rating), rating);
        rated.set(Some(rating));
        size
    };
    let out = collect(call);
    assert!(out.len() <= data.len());
    let mut roomy = vec![0xeeu8; data.len()];
    assert_eq!(call(roomy.as_mut_ptr(), roomy.len()), out.len());
    assert_eq!(roomy[..out.len()], out);
    assert!(roomy[out.len()..].iter().all(|&byte| byte == 0xee));
    let (keyframe, priority) = rated.get().unwrap();
    (out, keyframe, priority)
}
