//! macOS side of the [platform boundary](super): the time-constraint policy
//! for the audio thread (obs-rust/obs-studio#5771), as Core Audio's own I/O
//! threads use, the counterpart of the MMCSS "Audio" class on Windows, plus
//! Apple Silicon `os_workgroup_t` membership (`os_workgroup_join` /
//! `os_workgroup_leave`, #6353).
//!
//! The values come from [`crate::thread_priority::time_constraint`]: one
//! audio tick as the period, a quarter of it as computation, half of it as
//! constraint, preemptible. macOS needs no guard like Linux's `SIGXCPU`
//! handler: the scheduler itself demotes a time-constraint thread that uses
//! much more than its computation.

use core::ffi::{c_int, c_void};
use core::mem::transmute;

use crate::thread_priority::{WorkgroupHost, join_audio_workgroup, ns_to_mach_abs, time_constraint};

const LOG_WARNING: i32 = 200;
const LOG_INFO: i32 = 300;

/// `THREAD_TIME_CONSTRAINT_POLICY` (`mach/thread_policy.h`).
const THREAD_TIME_CONSTRAINT_POLICY: c_int = 2;
/// Its size in `integer_t` units.
const THREAD_TIME_CONSTRAINT_POLICY_COUNT: u32 = 4;
const KERN_SUCCESS: c_int = 0;

/// CoreAudio property constants (`CoreAudio/AudioHardware.h`).
const K_AUDIO_OBJECT_SYSTEM_OBJECT: u32 = 1;
const K_AUDIO_HARDWARE_PROPERTY_DEFAULT_OUTPUT_DEVICE: u32 = u32::from_be_bytes(*b"dOut");
const K_AUDIO_DEVICE_PROPERTY_IO_THREAD_OS_WORKGROUP: u32 = u32::from_be_bytes(*b"oswg");
const K_AUDIO_OBJECT_PROPERTY_SCOPE_GLOBAL: u32 = u32::from_be_bytes(*b"glob");
const K_AUDIO_OBJECT_PROPERTY_ELEMENT_MAIN: u32 = 0;

#[repr(C)]
struct ThreadTimeConstraintPolicy {
    period: u32,
    computation: u32,
    constraint: u32,
    preemptible: u32,
}

#[repr(C)]
struct MachTimebaseInfo {
    numer: u32,
    denom: u32,
}

#[repr(C)]
struct AudioObjectPropertyAddress {
    selector: u32,
    scope: u32,
    element: u32,
}

/// Oversized opaque storage for `os_workgroup_join_token_s` (40 bytes on macOS 11+ arm64/x86_64).
#[repr(C, align(8))]
#[derive(Clone, Copy)]
struct OsWorkgroupJoinToken {
    opaque: [u64; 8],
}

type AudioObjectGetPropertyDataFn = unsafe extern "C" fn(
    in_object_id: u32,
    in_address: *const AudioObjectPropertyAddress,
    in_qualifier_data_size: u32,
    in_qualifier_data: *const c_void,
    io_data_size: *mut u32,
    out_data: *mut c_void,
) -> i32;

type OsWorkgroupJoinFn =
    unsafe extern "C" fn(wg: *mut c_void, token: *mut OsWorkgroupJoinToken) -> c_int;
type OsWorkgroupLeaveFn =
    unsafe extern "C" fn(wg: *mut c_void, token: *mut OsWorkgroupJoinToken);
type OsReleaseFn = unsafe extern "C" fn(obj: *mut c_void);

unsafe extern "C" {
    fn mach_thread_self() -> u32;
    fn mach_port_deallocate(task: u32, name: u32) -> c_int;
    fn mach_timebase_info(info: *mut MachTimebaseInfo) -> c_int;
    fn thread_policy_set(
        thread: u32,
        flavor: c_int,
        policy_info: *mut ThreadTimeConstraintPolicy,
        count: u32,
    ) -> c_int;
    static mach_task_self_: u32;
}

struct MacosWorkgroupHost {
    get_prop: Option<AudioObjectGetPropertyDataFn>,
    join_fn: Option<OsWorkgroupJoinFn>,
    leave_fn: Option<OsWorkgroupLeaveFn>,
    release_fn: Option<OsReleaseFn>,
}

impl MacosWorkgroupHost {
    fn resolve() -> Self {
        // SAFETY: `dlsym(RTLD_DEFAULT, ...)` on valid NUL-terminated C strings.
        unsafe {
            let get_prop = libc::dlsym(
                libc::RTLD_DEFAULT,
                c"AudioObjectGetPropertyData".as_ptr(),
            );
            let join_fn = libc::dlsym(libc::RTLD_DEFAULT, c"os_workgroup_join".as_ptr());
            let leave_fn = libc::dlsym(libc::RTLD_DEFAULT, c"os_workgroup_leave".as_ptr());
            let release_fn = libc::dlsym(libc::RTLD_DEFAULT, c"os_release".as_ptr());
            Self {
                get_prop: (!get_prop.is_null())
                    .then(|| transmute::<*mut c_void, AudioObjectGetPropertyDataFn>(get_prop)),
                join_fn: (!join_fn.is_null())
                    .then(|| transmute::<*mut c_void, OsWorkgroupJoinFn>(join_fn)),
                leave_fn: (!leave_fn.is_null())
                    .then(|| transmute::<*mut c_void, OsWorkgroupLeaveFn>(leave_fn)),
                release_fn: (!release_fn.is_null())
                    .then(|| transmute::<*mut c_void, OsReleaseFn>(release_fn)),
            }
        }
    }
}

impl WorkgroupHost for MacosWorkgroupHost {
    type Handle = *mut c_void;
    type Token = OsWorkgroupJoinToken;

    fn query_default_audio_workgroup(&mut self) -> Result<Self::Handle, String> {
        let Some(get_prop) = self.get_prop else {
            return Err("CoreAudio unavailable".into());
        };
        let mut device_id: u32 = 0;
        let mut dev_size = core::mem::size_of::<u32>() as u32;
        let dev_addr = AudioObjectPropertyAddress {
            selector: K_AUDIO_HARDWARE_PROPERTY_DEFAULT_OUTPUT_DEVICE,
            scope: K_AUDIO_OBJECT_PROPERTY_SCOPE_GLOBAL,
            element: K_AUDIO_OBJECT_PROPERTY_ELEMENT_MAIN,
        };
        // SAFETY: live out-parameter matching `dev_size`.
        let status = unsafe {
            get_prop(
                K_AUDIO_OBJECT_SYSTEM_OBJECT,
                &dev_addr,
                0,
                core::ptr::null(),
                &mut dev_size,
                (&mut device_id as *mut u32).cast::<c_void>(),
            )
        };
        if status != 0 || device_id == 0 {
            return Err(format!("default output device query failed ({status})"));
        }

        let mut wg: *mut c_void = core::ptr::null_mut();
        let mut wg_size = core::mem::size_of::<*mut c_void>() as u32;
        let wg_addr = AudioObjectPropertyAddress {
            selector: K_AUDIO_DEVICE_PROPERTY_IO_THREAD_OS_WORKGROUP,
            scope: K_AUDIO_OBJECT_PROPERTY_SCOPE_GLOBAL,
            element: K_AUDIO_OBJECT_PROPERTY_ELEMENT_MAIN,
        };
        // SAFETY: live out-parameter matching `wg_size`.
        let wg_status = unsafe {
            get_prop(
                device_id,
                &wg_addr,
                0,
                core::ptr::null(),
                &mut wg_size,
                (&mut wg as *mut *mut c_void).cast::<c_void>(),
            )
        };
        if wg_status != 0 || wg.is_null() {
            return Err(format!("os_workgroup unavailable ({wg_status})"));
        }
        Ok(wg)
    }

    fn join_workgroup(&mut self, workgroup: &Self::Handle) -> Result<Self::Token, String> {
        let Some(join_fn) = self.join_fn else {
            return Err("os_workgroup_join symbol unavailable".into());
        };
        let mut token = OsWorkgroupJoinToken { opaque: [0; 8] };
        // SAFETY: `workgroup` is a live retained `os_workgroup_t` and `token` has sufficient space.
        let rc = unsafe { join_fn(*workgroup, &mut token) };
        if rc != 0 {
            if let Some(release_fn) = self.release_fn {
                // SAFETY: balance retained workgroup from CoreAudio on join failure.
                unsafe { release_fn(*workgroup) };
            }
            return Err(format!("errno {rc}"));
        }
        Ok(token)
    }

    fn leave_workgroup(&mut self, workgroup: &Self::Handle, mut token: Self::Token) {
        if let Some(leave_fn) = self.leave_fn {
            // SAFETY: leaves the workgroup previously joined on this thread.
            unsafe { leave_fn(*workgroup, &mut token) };
        }
        if let Some(release_fn) = self.release_fn {
            // SAFETY: releases the retained workgroup returned by CoreAudio.
            unsafe { release_fn(*workgroup) };
        }
    }
}

/// The time-constraint policy and optional CoreAudio `os_workgroup_t` membership
/// for the audio thread's lifetime.
pub(crate) struct AudioThreadClass {
    line: Option<(i32, String)>,
    workgroup: Option<(*mut c_void, OsWorkgroupJoinToken)>,
}

impl AudioThreadClass {
    pub(crate) fn enter(samples_per_sec: u32) -> Self {
        let values = time_constraint(samples_per_sec);
        let mut timebase = MachTimebaseInfo { numer: 0, denom: 0 };
        // SAFETY: `timebase` is a live out-parameter.
        let timebase_ok = unsafe { mach_timebase_info(&mut timebase) } == KERN_SUCCESS;
        let mut line = if !timebase_ok {
            (
                LOG_WARNING,
                "audio thread: default priority (mach_timebase_info failed)".to_string(),
            )
        } else {
            let abs = |ns| ns_to_mach_abs(ns, timebase.numer, timebase.denom);
            let mut policy = ThreadTimeConstraintPolicy {
                period: abs(values.period_ns),
                computation: abs(values.computation_ns),
                constraint: abs(values.constraint_ns),
                preemptible: 1,
            };
            // SAFETY: the calling thread's port, a live policy struct and its
            // documented count; the port reference is released after the call.
            let result = unsafe {
                let thread = mach_thread_self();
                let result = thread_policy_set(
                    thread,
                    THREAD_TIME_CONSTRAINT_POLICY,
                    &mut policy,
                    THREAD_TIME_CONSTRAINT_POLICY_COUNT,
                );
                mach_port_deallocate(mach_task_self_, thread);
                result
            };
            if result == KERN_SUCCESS {
                (
                    LOG_INFO,
                    format!(
                        "audio thread: time-constraint policy (period {:.3} ms, \
                         computation {:.3} ms, constraint {:.3} ms)",
                        values.period_ns as f64 / 1e6,
                        values.computation_ns as f64 / 1e6,
                        values.constraint_ns as f64 / 1e6,
                    ),
                )
            } else {
                (
                    LOG_WARNING,
                    format!("audio thread: default priority (thread_policy_set: {result})"),
                )
            }
        };

        let mut wg_host = MacosWorkgroupHost::resolve();
        let joined = join_audio_workgroup(&mut wg_host);
        if let Some(wg_notice) = joined.notice {
            line.1.push_str("; ");
            line.1.push_str(&wg_notice);
        }
        let workgroup = joined.handle.zip(joined.token);

        Self {
            line: Some(line),
            workgroup,
        }
    }

    /// The startup line, once.
    pub(crate) fn notice(&mut self) -> Option<(i32, String)> {
        self.line.take()
    }
}

impl Drop for AudioThreadClass {
    fn drop(&mut self) {
        if let Some((wg, token)) = self.workgroup.take() {
            let mut wg_host = MacosWorkgroupHost::resolve();
            wg_host.leave_workgroup(&wg, token);
        }
    }
}
