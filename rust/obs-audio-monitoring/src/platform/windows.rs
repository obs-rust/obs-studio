//! Windows mirrored virtual-memory ring buffer via `VirtualAlloc2` +
//! `MapViewOfFile3` (Windows 10 1803+) with best-effort `VirtualLock` pinning.
//!
//! Dynamically resolves `VirtualAlloc2` and `MapViewOfFile3` from `kernelbase.dll`
//! so builds never require `onecore.lib`/`mincore.lib` and older/Wine hosts
//! cleanly fall back to `BipBuffer`.

use core::ffi::c_void;
use core::ptr;
use core::slice;

const MEM_RESERVE: u32 = 0x0000_2000;
const MEM_RELEASE: u32 = 0x0000_8000;
const MEM_RESERVE_PLACEHOLDER: u32 = 0x0004_0000;
const MEM_PRESERVE_PLACEHOLDER: u32 = 0x0000_0002;
const MEM_REPLACE_PLACEHOLDER: u32 = 0x0000_4000;
const PAGE_NOACCESS: u32 = 0x01;
const PAGE_READWRITE: u32 = 0x04;
const INVALID_HANDLE_VALUE: *mut c_void = (-1isize) as *mut c_void;

#[repr(C)]
struct SystemInfo {
    oem_id: u32,
    page_size: u32,
    min_app_addr: *mut c_void,
    max_app_addr: *mut c_void,
    active_processor_mask: usize,
    number_of_processors: u32,
    processor_type: u32,
    allocation_granularity: u32,
    processor_level: u16,
    processor_revision: u16,
}

type VirtualAlloc2Fn = unsafe extern "system" fn(
    process: *mut c_void,
    base_address: *mut c_void,
    size: usize,
    allocation_type: u32,
    page_protection: u32,
    extended_parameters: *mut c_void,
    parameter_count: u32,
) -> *mut c_void;

type MapViewOfFile3Fn = unsafe extern "system" fn(
    file_mapping: *mut c_void,
    process: *mut c_void,
    base_address: *mut c_void,
    offset: u64,
    view_size: usize,
    allocation_type: u32,
    page_protection: u32,
    extended_parameters: *mut c_void,
    parameter_count: u32,
) -> *mut c_void;

#[link(name = "kernel32")]
#[allow(non_snake_case)]
unsafe extern "system" {
    fn GetSystemInfo(info: *mut SystemInfo);
    fn GetModuleHandleW(module_name: *const u16) -> *mut c_void;
    fn GetProcAddress(module: *mut c_void, proc_name: *const u8) -> *const c_void;
    fn CreateFileMappingW(
        file: *mut c_void,
        attributes: *mut c_void,
        protect: u32,
        max_size_high: u32,
        max_size_low: u32,
        name: *const u16,
    ) -> *mut c_void;
    fn VirtualFree(address: *mut c_void, size: usize, free_type: u32) -> i32;
    fn UnmapViewOfFile(base_address: *const c_void) -> i32;
    fn CloseHandle(handle: *mut c_void) -> i32;
    fn VirtualLock(address: *const c_void, size: usize) -> i32;
    fn VirtualUnlock(address: *const c_void, size: usize) -> i32;
}

/// Adjacent double-mapped `f32` ring memory (`2 * frames` virtual floats backed
/// by `frames` physical floats).
pub(crate) struct MirroredMapping {
    ptr: *mut f32,
    frames: usize,
    bytes: usize,
    section: *mut c_void,
    pinned: bool,
}

// SAFETY: The double-mapped virtual address range is process-wide and owned by
// this struct; synchronization of disjoint read/write regions is enforced by
// `ContiguousSpscFifo`'s Acquire/Release atomics.
unsafe impl Send for MirroredMapping {}
// SAFETY: see `Send`.
unsafe impl Sync for MirroredMapping {}

fn resolve_placeholder_apis() -> Option<(VirtualAlloc2Fn, MapViewOfFile3Fn)> {
    // "kernelbase.dll\0" in UTF-16.
    const KERNELBASE: [u16; 15] = [
        b'k' as u16,
        b'e' as u16,
        b'r' as u16,
        b'n' as u16,
        b'e' as u16,
        b'l' as u16,
        b'b' as u16,
        b'a' as u16,
        b's' as u16,
        b'e' as u16,
        b'.' as u16,
        b'd' as u16,
        b'l' as u16,
        b'l' as u16,
        0,
    ];
    // SAFETY: NUL-terminated UTF-16 module name; `GetModuleHandleW` returns null if absent.
    let module = unsafe { GetModuleHandleW(KERNELBASE.as_ptr()) };
    if module.is_null() {
        return None;
    }
    // SAFETY: `module` is a live loaded DLL handle and both names are NUL-terminated ASCII.
    let va2 = unsafe { GetProcAddress(module, c"VirtualAlloc2".as_ptr().cast::<u8>()) };
    // SAFETY: see above.
    let mv3 = unsafe { GetProcAddress(module, c"MapViewOfFile3".as_ptr().cast::<u8>()) };
    if va2.is_null() || mv3.is_null() {
        return None;
    }
    // SAFETY: `VirtualAlloc2` and `MapViewOfFile3` match the documented Win32 signatures.
    let va2_fn: VirtualAlloc2Fn = unsafe { core::mem::transmute(va2) };
    // SAFETY: see above.
    let mv3_fn: MapViewOfFile3Fn = unsafe { core::mem::transmute(mv3) };
    Some((va2_fn, mv3_fn))
}

unsafe fn map_adjacent_views(
    map_view_of_file3: MapViewOfFile3Fn,
    section: *mut c_void,
    placeholder1: *mut c_void,
    placeholder2: *mut c_void,
    bytes: usize,
) -> bool {
    // SAFETY: `section` has size `bytes` and `placeholder1` is a `bytes` placeholder.
    let view1 = unsafe {
        map_view_of_file3(
            section,
            ptr::null_mut(),
            placeholder1,
            0,
            bytes,
            MEM_REPLACE_PLACEHOLDER,
            PAGE_READWRITE,
            ptr::null_mut(),
            0,
        )
    };
    if view1 != placeholder1 {
        // SAFETY: clean up section and placeholders on failure.
        unsafe {
            if !view1.is_null() {
                UnmapViewOfFile(view1);
            } else {
                VirtualFree(placeholder1, 0, MEM_RELEASE);
            }
            VirtualFree(placeholder2, 0, MEM_RELEASE);
        }
        return false;
    }

    // SAFETY: `placeholder2` is a `bytes` placeholder immediately following `view1`.
    let view2 = unsafe {
        map_view_of_file3(
            section,
            ptr::null_mut(),
            placeholder2,
            0,
            bytes,
            MEM_REPLACE_PLACEHOLDER,
            PAGE_READWRITE,
            ptr::null_mut(),
            0,
        )
    };
    if view2 != placeholder2 {
        // SAFETY: clean up view1 and placeholder2 on failure.
        unsafe {
            if !view2.is_null() {
                UnmapViewOfFile(view2);
            } else {
                VirtualFree(placeholder2, 0, MEM_RELEASE);
            }
            UnmapViewOfFile(view1);
        }
        return false;
    }
    true
}

impl MirroredMapping {
    pub(crate) fn new(min_frames: usize) -> Option<Self> {
        if min_frames == 0 {
            return None;
        }
        let (virtual_alloc2, map_view_of_file3) = resolve_placeholder_apis()?;

        // SAFETY: `SystemInfo` is a plain C struct initialized by `GetSystemInfo`.
        let mut sys_info: SystemInfo = unsafe { core::mem::zeroed() };
        // SAFETY: `sys_info` is a valid out-pointer.
        unsafe { GetSystemInfo(&mut sys_info) };
        let granularity = sys_info.allocation_granularity as usize;
        if granularity == 0 || !granularity.is_power_of_two() {
            return None;
        }

        let min_bytes = min_frames.checked_mul(core::mem::size_of::<f32>())?;
        let bytes = min_bytes.max(granularity).checked_next_power_of_two()?;
        let total_bytes = bytes.checked_mul(2)?;
        if total_bytes > isize::MAX as usize {
            return None;
        }
        let frames = bytes / core::mem::size_of::<f32>();

        // 1. Reserve 2 * bytes placeholder region.
        // SAFETY: valid `VirtualAlloc2` placeholder reservation.
        let placeholder1 = unsafe {
            virtual_alloc2(
                ptr::null_mut(),
                ptr::null_mut(),
                total_bytes,
                MEM_RESERVE | MEM_RESERVE_PLACEHOLDER,
                PAGE_NOACCESS,
                ptr::null_mut(),
                0,
            )
        };
        if placeholder1.is_null() {
            return None;
        }

        // 2. Split into two adjacent placeholders of size `bytes`.
        // SAFETY: `placeholder1` is a `total_bytes` placeholder; splitting at `bytes` leaves two halves.
        if unsafe { VirtualFree(placeholder1, bytes, MEM_RELEASE | MEM_PRESERVE_PLACEHOLDER) } == 0
        {
            // SAFETY: release original placeholder on split failure.
            unsafe { VirtualFree(placeholder1, 0, MEM_RELEASE) };
            return None;
        }
        // SAFETY: `placeholder2` is the second split placeholder at `placeholder1 + bytes`.
        let placeholder2 = unsafe { placeholder1.byte_add(bytes) };

        // 3. Create pagefile-backed section of size `bytes`.
        let bytes_u64 = bytes as u64;
        let max_high = (bytes_u64 >> 32) as u32;
        let max_low = bytes_u64 as u32;
        // SAFETY: anonymous pagefile section with read/write access.
        let section = unsafe {
            CreateFileMappingW(
                INVALID_HANDLE_VALUE,
                ptr::null_mut(),
                PAGE_READWRITE,
                max_high,
                max_low,
                ptr::null(),
            )
        };
        if section.is_null() {
            // SAFETY: release both split placeholders.
            unsafe {
                VirtualFree(placeholder1, 0, MEM_RELEASE);
                VirtualFree(placeholder2, 0, MEM_RELEASE);
            }
            return None;
        }

        // 4. Replace both placeholders with adjacent views of the same section.
        // SAFETY: `section` and both split placeholders are live and sized to `bytes`.
        if !unsafe {
            map_adjacent_views(
                map_view_of_file3,
                section,
                placeholder1,
                placeholder2,
                bytes,
            )
        } {
            // SAFETY: close section on view mapping failure.
            unsafe { CloseHandle(section) };
            return None;
        }

        // 5. Best-effort physical RAM pinning via `VirtualLock` (gracefully degrades if quota refuses).
        // SAFETY: `placeholder1` is now mapped read/write for `bytes`.
        let pinned = unsafe { VirtualLock(placeholder1, bytes) } != 0;

        Some(Self {
            ptr: placeholder1.cast::<f32>(),
            frames,
            bytes,
            section,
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
        let view1 = self.ptr.cast::<c_void>();
        // SAFETY: `view2` is the adjacent second view mapped at `view1 + self.bytes`.
        let view2 = unsafe { view1.byte_add(self.bytes) };
        if self.pinned {
            // SAFETY: `view1` was locked for `self.bytes` in `new`.
            unsafe { VirtualUnlock(view1, self.bytes) };
        }
        // SAFETY: both views and `self.section` were created in `new`.
        unsafe {
            UnmapViewOfFile(view2);
            UnmapViewOfFile(view1);
            CloseHandle(self.section);
        }
    }
}
