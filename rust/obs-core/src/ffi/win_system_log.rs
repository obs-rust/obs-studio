//! Windows' hidden log_system_info entry, called by obs_startup. Keep the
//! original format strings and arguments: a log handler observes both, and
//! the frontend uses the address of the format to identify repeated lines.
#![cfg(windows)]

use core::ffi::{c_char, c_int};
use obs_util::platform::windows::host;

use crate::win_system_log::{self, Entry, Host, Version};

const LOG_INFO: c_int = 300;
const LOG_WARNING: c_int = 200;

/// The Windows operations that can emit lines of their own.
pub struct Log {
    pub blog: unsafe extern "C" fn(c_int, *const c_char, ...),
    pub processor: unsafe extern "C" fn(),
    pub administrator: unsafe extern "C" fn(),
    pub security: unsafe extern "C" fn(),
    pub conflicts: unsafe extern "C" fn(),
}

impl Log {
    /// # Safety
    ///
    /// The callbacks must be valid on this thread. The logger must consume
    /// its arguments according to the format and the release ID must remain
    /// a live C string through the call.
    pub unsafe fn write(
        &self,
        entry: Entry,
        details: impl FnOnce() -> (*const c_char, bool, bool),
    ) {
        let blog = self.blog;
        // SAFETY: all formats are static and match the promoted arguments.
        // The four native probes take no arguments and run synchronously.
        unsafe {
            match entry {
                Entry::Processor => (self.processor)(),
                Entry::Cores { physical, logical } => blog(
                    LOG_INFO,
                    c"Physical Cores: %d, Logical Cores: %d".as_ptr(),
                    physical,
                    logical,
                ),
                Entry::Memory { total_mb, free_mb } => {
                    let note = if cfg!(target_pointer_width = "64") {
                        c""
                    } else {
                        c" (NOTE: 32bit programs cannot use more than 3gb)"
                    };
                    blog(
                        LOG_INFO,
                        c"Physical Memory: %luMB Total, %luMB Free%s".as_ptr(),
                        total_mb,
                        free_mb,
                        note.as_ptr(),
                    );
                }
                Entry::Windows(ver) => {
                    let (release, b64, arm64) = details();
                    let arch = if arm64 { c"ARM " } else { c"" };
                    let bits = if b64 { c"64" } else { c"32" };
                    blog(
                        LOG_INFO,
                        c"Windows Version: %d.%d Build %d (release: %s; revision: %d; %s%s-bit)"
                            .as_ptr(),
                        ver.major,
                        ver.minor,
                        ver.build,
                        release,
                        ver.revision,
                        arch.as_ptr(),
                        bits.as_ptr(),
                    );
                }
                Entry::EmulationWarning => blog(
                    LOG_WARNING,
                    c"Windows ARM64: Running with x64 emulation".as_ptr(),
                ),
                Entry::Administrator => (self.administrator)(),
                Entry::GamingHeading => blog(LOG_INFO, c"Windows 10/11 Gaming Features:".as_ptr()),
                Entry::Setting(line) => blog(
                    LOG_INFO,
                    c"\t%s: %s".as_ptr(),
                    line.label.as_ptr(),
                    line.text.as_ptr(),
                ),
                Entry::SecurityProducts => (self.security)(),
                Entry::ConflictingSoftware => (self.conflicts)(),
            }
        }
    }
}

unsafe extern "C" {
    fn blog(level: c_int, format: *const c_char, ...);
    fn obs_windows_log_processor_info();
    fn obs_windows_log_admin_status();
    fn obs_windows_log_security_products();
    fn obs_windows_log_conflicting_software();
}

struct Libobs;

impl Host for Libobs {
    fn version(&mut self) -> Version {
        let v = host::win_ver();
        Version {
            major: v.major,
            minor: v.minor,
            build: v.build,
            revision: v.revis,
        }
    }

    fn cores(&mut self) -> (i32, i32) {
        (host::physical_cores(), host::logical_cores())
    }

    fn memory_bytes(&mut self) -> (u64, u64) {
        host::physical_memory()
    }

    fn emulated(&mut self) -> bool {
        host::emulation_status()
    }

    fn user_dword(&mut self, key: &str, name: &str) -> Option<u32> {
        // winreg.h sign-extends the predefined 32-bit handle to pointer width.
        const HKEY_CURRENT_USER: isize = 0x8000_0001u32 as i32 as isize;
        let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<_>>();
        let result = host::reg_dword(HKEY_CURRENT_USER, &wide(key), &wide(name));
        crate::win_system_info::gaming_found(result.status).then_some(result.value)
    }

    fn emit(&mut self, entry: Entry) {
        const LOG: Log = Log {
            blog,
            processor: obs_windows_log_processor_info,
            administrator: obs_windows_log_admin_status,
            security: obs_windows_log_security_products,
            conflicts: obs_windows_log_conflicting_software,
        };
        // SAFETY: obs_startup runs these probes on the startup thread. The
        // release ID is the process-lifetime buffer populated by win_ver.
        unsafe {
            LOG.write(entry, || {
                (
                    host::win_release_id().cast(),
                    host::is_64_bit_windows(),
                    host::is_arm64_windows(),
                )
            })
        }
    }
}

/// # Safety
///
/// Called from obs_startup on the thread that initialized COM.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn log_system_info() {
    win_system_log::log_system_info(&mut Libobs);
}
