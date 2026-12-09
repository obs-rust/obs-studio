//! macOS mirrored virtual-memory ring buffer via `mach_vm_allocate` + `mach_vm_remap`.

use core::slice;

type KernReturn = i32;
type VmProt = i32;
type MachPort = u32;
type MachVmAddress = u64;
type MachVmSize = u64;

const KERN_SUCCESS: KernReturn = 0;
const VM_FLAGS_FIXED: i32 = 0x0000;
const VM_FLAGS_ANYWHERE: i32 = 0x0001;
const VM_FLAGS_OVERWRITE: i32 = 0x4000;
const VM_INHERIT_NONE: u32 = 2;

unsafe extern "C" {
    static mach_task_self_: MachPort;

    fn mach_vm_allocate(
        target: MachPort,
        address: *mut MachVmAddress,
        size: MachVmSize,
        flags: i32,
    ) -> KernReturn;

    fn mach_vm_deallocate(target: MachPort, address: MachVmAddress, size: MachVmSize)
    -> KernReturn;

    fn mach_vm_remap(
        target_task: MachPort,
        target_address: *mut MachVmAddress,
        size: MachVmSize,
        mask: MachVmAddress,
        flags: i32,
        src_task: MachPort,
        src_address: MachVmAddress,
        copy: i32,
        cur_protection: *mut VmProt,
        max_protection: *mut VmProt,
        inheritance: u32,
    ) -> KernReturn;
}

/// Adjacent double-mapped `f32` ring memory (`2 * frames` virtual floats backed
/// by `frames` physical floats).
pub(crate) struct MirroredMapping {
    ptr: *mut f32,
    frames: usize,
    bytes: usize,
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

        // SAFETY: `mach_task_self_` is the current Mach task port.
        let task = unsafe { mach_task_self_ };
        let mut base_addr: MachVmAddress = 0;

        // Allocate 2 * bytes so the kernel finds a contiguous virtual range.
        // SAFETY: `base_addr` is an out-param; zero-filled pages are returned on success.
        let kr = unsafe {
            mach_vm_allocate(
                task,
                &mut base_addr,
                total_bytes as MachVmSize,
                VM_FLAGS_ANYWHERE,
            )
        };
        if kr != KERN_SUCCESS || base_addr == 0 {
            return None;
        }

        let mut mirror_addr = base_addr.checked_add(bytes as MachVmAddress)?;
        let mut cur_prot: VmProt = 0;
        let mut max_prot: VmProt = 0;

        // Overwrite the second half with an alias of the first half's physical pages.
        // SAFETY: `mirror_addr` lies inside our `total_bytes` allocation.
        let kr_remap = unsafe {
            mach_vm_remap(
                task,
                &mut mirror_addr,
                bytes as MachVmSize,
                0,
                VM_FLAGS_FIXED | VM_FLAGS_OVERWRITE,
                task,
                base_addr,
                0,
                &mut cur_prot,
                &mut max_prot,
                VM_INHERIT_NONE,
            )
        };
        if kr_remap != KERN_SUCCESS || mirror_addr != base_addr + (bytes as MachVmAddress) {
            // SAFETY: `base_addr` was allocated for `total_bytes`.
            unsafe {
                mach_vm_deallocate(task, base_addr, total_bytes as MachVmSize);
            }
            return None;
        }

        Some(Self {
            ptr: (base_addr as usize) as *mut f32,
            frames,
            bytes,
        })
    }

    #[inline]
    pub(crate) const fn len_frames(&self) -> usize {
        self.frames
    }

    #[inline]
    pub(crate) const fn is_pinned(&self) -> bool {
        false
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
        // SAFETY: `self.ptr` was allocated with `mach_vm_allocate` for `2 * self.bytes`.
        unsafe {
            mach_vm_deallocate(
                mach_task_self_,
                (self.ptr as usize) as MachVmAddress,
                (self.bytes * 2) as MachVmSize,
            );
        }
    }
}
