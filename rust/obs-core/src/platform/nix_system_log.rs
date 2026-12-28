//! What `libobs/obs-nix-system-log.c.h` reads from Linux and the BSDs: the
//! processor's sources, the memory and the kernel's names.
//!
//! The Linux and FreeBSD reads follow the C's `#if` branches. FreeBSD has no
//! `sysinfo()` of its own: the C takes it from the libsysinfo port, whose
//! struct only its header describes, so `obs-nix.c.h` keeps that one call.

use std::io::Read;
use std::mem::MaybeUninit;

use crate::nix_system_log::{Kernel, Memory, Processor};

/// Whether the log has the distribution or Flatpak and the desktop session.
pub(crate) const LOGS_SESSION: bool = cfg!(not(target_os = "openbsd"));

/// A file's bytes, or `None` when it cannot be opened. As with the C's
/// `getline()` loop, a failed read ends the file.
pub(crate) fn read_file(path: &str) -> Option<Vec<u8>> {
    let mut file = std::fs::File::open(path).ok()?;
    let mut bytes = Vec::new();
    // `read_to_end` keeps what it read before an error.
    let _ = file.read_to_end(&mut bytes);
    Some(bytes)
}

/// `access(path, F_OK) == 0`.
pub(crate) fn exists(path: &str) -> bool {
    std::path::Path::new(path).exists()
}

/// `getenv(name)`.
pub(crate) fn env(name: &str) -> Option<Vec<u8>> {
    use std::os::unix::ffi::OsStringExt;
    std::env::var_os(name).map(OsStringExt::into_vec)
}

/// The text of a `utsname` field, up to its NUL.
fn field(chars: &[libc::c_char]) -> Vec<u8> {
    chars
        .iter()
        .map(|c| c.to_ne_bytes()[0])
        .take_while(|&b| b != 0)
        .collect()
}

/// `uname()`.
pub(crate) fn kernel() -> Option<Kernel> {
    let mut info = MaybeUninit::<libc::utsname>::uninit();
    // SAFETY: `info` is a writable utsname.
    if unsafe { libc::uname(info.as_mut_ptr()) } < 0 {
        return None;
    }
    // SAFETY: uname() succeeded, so it filled the struct.
    let info = unsafe { info.assume_init() };
    Some(Kernel {
        sysname: field(&info.sysname),
        release: field(&info.release),
    })
}

#[cfg(target_os = "linux")]
pub(crate) fn processor() -> Option<Processor> {
    read_file("/proc/cpuinfo").map(Processor::Cpuinfo)
}

#[cfg(target_os = "freebsd")]
pub(crate) fn processor() -> Option<Processor> {
    Some(Processor::Dmesg {
        model: model(),
        dmesg: read_file("/var/run/dmesg.boot"),
    })
}

/// The C compiles its processor lines on OpenBSD but never logs them.
#[cfg(target_os = "openbsd")]
pub(crate) fn processor() -> Option<Processor> {
    None
}

/// `sysctl(HW_MODEL)`: its size, then its text.
#[cfg(target_os = "freebsd")]
fn model() -> Option<Vec<u8>> {
    let mib = [libc::CTL_HW, libc::HW_MODEL];
    let mut len: libc::size_t = 0;
    // SAFETY: a two-entry name; a NULL buffer asks only for the size.
    let sized = unsafe {
        libc::sysctl(
            mib.as_ptr(),
            2,
            std::ptr::null_mut(),
            &mut len,
            std::ptr::null(),
            0,
        )
    };
    if sized != 0 {
        return None;
    }
    let mut text = vec![0_u8; len];
    // SAFETY: as above, with a writable buffer of `len` bytes.
    let read = unsafe {
        libc::sysctl(
            mib.as_ptr(),
            2,
            text.as_mut_ptr().cast(),
            &mut len,
            std::ptr::null(),
            0,
        )
    };
    if read != 0 {
        return None;
    }
    text.truncate(len);
    text.truncate(text.iter().position(|&b| b == 0).unwrap_or(text.len()));
    Some(text)
}

#[cfg(target_os = "linux")]
#[allow(clippy::unnecessary_cast)] // c_ulong is 32 bits on a 32-bit host
pub(crate) fn memory() -> Option<Memory> {
    let mut info = MaybeUninit::<libc::sysinfo>::uninit();
    // SAFETY: `info` is a writable sysinfo struct.
    if unsafe { libc::sysinfo(info.as_mut_ptr()) } < 0 {
        return None;
    }
    // SAFETY: sysinfo() succeeded, so it filled the struct.
    let info = unsafe { info.assume_init() };
    Some(Memory::Sysinfo {
        total: info.totalram as u64,
        free: info.freeram as u64,
        buffer: info.bufferram as u64,
        unit: info.mem_unit,
    })
}

#[cfg(target_os = "freebsd")]
pub(crate) fn memory() -> Option<Memory> {
    unsafe extern "C" {
        /// `obs-nix.c.h`: libsysinfo's `sysinfo()` fields, false on failure.
        fn obs_nix_memory_info(
            total: *mut u64,
            free: *mut u64,
            buffer: *mut u64,
            unit: *mut u32,
        ) -> bool;
    }
    let (mut total, mut free, mut buffer, mut unit) = (0, 0, 0, 0);
    // SAFETY: four writable out-parameters.
    unsafe { obs_nix_memory_info(&mut total, &mut free, &mut buffer, &mut unit) }.then_some(
        Memory::Sysinfo {
            total,
            free,
            buffer,
            unit,
        },
    )
}

#[cfg(target_os = "openbsd")]
pub(crate) fn memory() -> Option<Memory> {
    let mib = [libc::CTL_HW, libc::HW_PHYSMEM64];
    let mut bytes: i64 = 0;
    let mut len = size_of::<i64>();
    // SAFETY: a two-entry name and a writable int64_t with its size.
    let read = unsafe {
        libc::sysctl(
            mib.as_ptr(),
            2,
            (&raw mut bytes).cast(),
            &mut len,
            std::ptr::null_mut(),
            0,
        )
    };
    (read >= 0).then_some(Memory::Physical(bytes))
}
