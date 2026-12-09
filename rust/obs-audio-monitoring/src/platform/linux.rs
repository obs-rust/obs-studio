//! Linux mirrored virtual-memory ring buffer via `memfd_create` + adjacent `mmap`.

use core::ffi::c_void;
use core::ptr;
use core::slice;

/// Adjacent double-mapped `f32` ring memory (`2 * frames` virtual floats backed
/// by `frames` physical floats).
pub(crate) struct MirroredMapping {
    ptr: *mut f32,
    frames: usize,
    bytes: usize,
    pinned: bool,
}

// SAFETY: The double-mapped virtual address range is process-wide and owned by
// this struct; synchronization of disjoint read/write regions is enforced by
// `ContiguousSpscFifo`'s Acquire/Release atomics.
unsafe impl Send for MirroredMapping {}
// SAFETY: see `Send`.
unsafe impl Sync for MirroredMapping {}

impl MirroredMapping {
    pub(crate) fn new(min_frames: usize) -> Option<Self> {
        if min_frames == 0 {
            return None;
        }
        // SAFETY: `sysconf(_SC_PAGESIZE)` has no preconditions.
        let raw_page = unsafe { libc::sysconf(libc::_SC_PAGESIZE) };
        if raw_page <= 0 {
            return None;
        }
        let page_size = raw_page as usize;
        if !page_size.is_power_of_two() {
            return None;
        }

        let min_bytes = min_frames.checked_mul(core::mem::size_of::<f32>())?;
        let bytes = min_bytes.max(page_size).checked_next_power_of_two()?;
        let total_bytes = bytes.checked_mul(2)?;
        if total_bytes > isize::MAX as usize {
            return None;
        }
        let frames = bytes / core::mem::size_of::<f32>();

        // SAFETY: C-string literal is NUL-terminated and `MFD_CLOEXEC` is valid.
        let fd = unsafe { libc::memfd_create(c"obs_audio_ring".as_ptr(), libc::MFD_CLOEXEC) };
        if fd < 0 {
            return None;
        }

        // SAFETY: `fd` is a live memfd owned by this call.
        if unsafe { libc::ftruncate(fd, bytes as libc::off_t) } != 0 {
            // SAFETY: `fd` is open.
            unsafe { libc::close(fd) };
            return None;
        }

        // Reserve a contiguous 2x virtual address range.
        // SAFETY: `MAP_PRIVATE | MAP_ANONYMOUS` with `PROT_NONE` reserves address space only.
        let base = unsafe {
            libc::mmap(
                ptr::null_mut(),
                total_bytes,
                libc::PROT_NONE,
                libc::MAP_PRIVATE | libc::MAP_ANONYMOUS,
                -1,
                0,
            )
        };
        if base == libc::MAP_FAILED || base.is_null() {
            // SAFETY: `fd` is open.
            unsafe { libc::close(fd) };
            return None;
        }

        // Map the first half at `base`.
        // SAFETY: `base` is page-aligned and reserved for `total_bytes`.
        let first = unsafe {
            libc::mmap(
                base,
                bytes,
                libc::PROT_READ | libc::PROT_WRITE,
                libc::MAP_SHARED | libc::MAP_FIXED,
                fd,
                0,
            )
        };
        if first != base {
            // SAFETY: `base` was returned by `mmap` with length `total_bytes`.
            unsafe {
                libc::munmap(base, total_bytes);
                libc::close(fd);
            }
            return None;
        }

        // Map the second half immediately adjacent at `base + bytes`.
        // SAFETY: `base.byte_add(bytes)` lies within the `total_bytes` reservation.
        let second_target = unsafe { base.byte_add(bytes) };
        // SAFETY: `second_target` is page-aligned and reserved for `bytes`.
        let second = unsafe {
            libc::mmap(
                second_target,
                bytes,
                libc::PROT_READ | libc::PROT_WRITE,
                libc::MAP_SHARED | libc::MAP_FIXED,
                fd,
                0,
            )
        };
        // SAFETY: `fd` is no longer needed once both mappings exist.
        unsafe { libc::close(fd) };
        if second != second_target {
            // SAFETY: `base` covers the entire `total_bytes` range.
            unsafe { libc::munmap(base, total_bytes) };
            return None;
        }

        // Best-effort physical RAM pinning; ignore EPERM/ENOMEM under tight RLIMIT_MEMLOCK.
        // SAFETY: `base` is mapped read/write for `bytes`.
        let pinned = unsafe { libc::mlock(base, bytes) } == 0;

        Some(Self {
            ptr: base.cast::<f32>(),
            frames,
            bytes,
            pinned,
        })
    }

    #[inline]
    pub(crate) const fn len_frames(&self) -> usize {
        self.frames
    }

    #[inline]
    pub(crate) const fn is_pinned(&self) -> bool {
        self.pinned
    }

    /// # Safety
    /// `start_frame < self.frames`, `len <= self.frames`, and no concurrent
    /// writer may mutate the `[start_frame .. start_frame + len)` logical range.
    #[inline]
    pub(crate) unsafe fn slice_at(&self, start_frame: usize, len: usize) -> &[f32] {
        // SAFETY: `start_frame + len <= 2 * self.frames`, fully inside the mirrored mapping.
        unsafe { slice::from_raw_parts(self.ptr.add(start_frame), len) }
    }

    /// # Safety
    /// `start_frame < self.frames`, `len <= self.frames`, and no concurrent
    /// reader or writer may access the `[start_frame .. start_frame + len)` logical range.
    #[inline]
    #[allow(clippy::mut_from_ref)]
    pub(crate) unsafe fn slice_mut_at(&self, start_frame: usize, len: usize) -> &mut [f32] {
        // SAFETY: `start_frame + len <= 2 * self.frames`, disjoint from any active reader slice.
        unsafe { slice::from_raw_parts_mut(self.ptr.add(start_frame), len) }
    }
}

impl Drop for MirroredMapping {
    fn drop(&mut self) {
        let base = self.ptr.cast::<c_void>();
        if self.pinned {
            // SAFETY: `base` was locked for `self.bytes` in `new`.
            unsafe { libc::munlock(base, self.bytes) };
        }
        // SAFETY: `base` was mapped for `2 * self.bytes` in `new`.
        unsafe { libc::munmap(base, self.bytes * 2) };
    }
}
