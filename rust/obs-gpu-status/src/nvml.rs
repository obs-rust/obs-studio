//! NVIDIA GPU utilization through NVML (obs-rust/obs-studio#1021).
//!
//! NVML is loaded at run time (`libnvidia-ml.so.1`, `nvml.dll`) and its
//! functions are resolved by name from a [`Symbols`] source, so a fake
//! symbol table tests the real calls. `platform::nvml` opens the library;
//! this module only resolves and calls. #1004 measured 0.68 ms per query,
//! against 87 ms for spawning `nvidia-smi`.

use std::ffi::{CStr, CString, c_char, c_void};

use crate::{RenderAdapter, Utilization};

/// Library names to try on Linux, in order. NixOS keeps the driver's
/// libraries outside the loader path, in `/run/opengl-driver/lib`.
pub const LINUX_CANDIDATES: &[&str] = &[
    "libnvidia-ml.so.1",
    "/run/opengl-driver/lib/libnvidia-ml.so.1",
];

/// Library names to try on Windows (the driver installs it in System32).
pub const WINDOWS_CANDIDATES: &[&str] = &["nvml.dll"];

/// Symbols of an opened library, by name.
pub trait Symbols: Send + Sync {
    /// The address of `name`, if the library exports it.
    fn get(&self, name: &CStr) -> Option<*mut c_void>;
}

const NVML_SUCCESS: i32 = 0;
const NVML_ERROR_NOT_SUPPORTED: i32 = 3;
const NVML_ERROR_NOT_FOUND: i32 = 6;
const NVML_ERROR_INSUFFICIENT_SIZE: i32 = 7;
const NVML_ERROR_ARGUMENT_VERSION_MISMATCH: i32 = 25;

/// Sentinel value NVML reports when per-process VRAM is unavailable.
const NVML_VALUE_NOT_AVAILABLE: u64 = u64::MAX;

/// `nvmlUtilization_t`.
#[repr(C)]
struct NvmlUtilization {
    gpu: u32,
    memory: u32,
}

/// `nvmlMemory_t` (v1).
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct NvmlMemoryV1 {
    total: u64,
    free: u64,
    used: u64,
}

/// `nvmlMemory_v2_t`.
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct NvmlMemoryV2 {
    version: u32,
    total: u64,
    reserved: u64,
    free: u64,
    used: u64,
}

const NVML_MEMORY_V2: u32 = std::mem::size_of::<NvmlMemoryV2>() as u32 | (2 << 24);

/// `nvmlProcessInfo_t` (v2/v3 layout — `pid`, `usedGpuMemory`, `gpuInstanceId`, `computeInstanceId`).
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct NvmlProcessInfoV3 {
    pid: u32,
    used_gpu_memory: u64,
    gpu_instance_id: u32,
    compute_instance_id: u32,
}

/// `nvmlProcessInfo_v1_t`.
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct NvmlProcessInfoV1 {
    pid: u32,
    used_gpu_memory: u64,
}

type InitFn = unsafe extern "C" fn() -> i32;
type HandleByPciBusIdFn = unsafe extern "C" fn(*const c_char, *mut *mut c_void) -> i32;
type UtilizationRatesFn = unsafe extern "C" fn(*mut c_void, *mut NvmlUtilization) -> i32;
type EncoderDecoderUtilFn = unsafe extern "C" fn(*mut c_void, *mut u32, *mut u32) -> i32;
type MemoryInfoV2Fn = unsafe extern "C" fn(*mut c_void, *mut NvmlMemoryV2) -> i32;
type MemoryInfoV1Fn = unsafe extern "C" fn(*mut c_void, *mut NvmlMemoryV1) -> i32;
type RunningProcsV3Fn = unsafe extern "C" fn(*mut c_void, *mut u32, *mut NvmlProcessInfoV3) -> i32;
type RunningProcsV1Fn = unsafe extern "C" fn(*mut c_void, *mut u32, *mut NvmlProcessInfoV1) -> i32;
type ProcessUtilizationFn =
    unsafe extern "C" fn(*mut c_void, *mut NvmlProcessSample, *mut u32, u64) -> i32;

/// `nvmlProcessUtilizationSample_t`.
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct NvmlProcessSample {
    pid: u32,
    time_stamp: u64,
    sm_util: u32,
    mem_util: u32,
    enc_util: u32,
    dec_util: u32,
}

/// `nvmlProcessUtilizationInfo_v1_t`.
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct NvmlProcessUtilizationInfo {
    time_stamp: u64,
    pid: u32,
    sm_util: u32,
    mem_util: u32,
    enc_util: u32,
    dec_util: u32,
    jpg_util: u32,
    ofa_util: u32,
}

/// `nvmlProcessesUtilizationInfo_v1_t`.
#[repr(C)]
struct NvmlProcessesUtilizationInfo {
    version: u32,
    count: u32,
    last_seen: u64,
    array: *mut NvmlProcessUtilizationInfo,
}

/// `nvmlProcessesUtilizationInfo_v1`: `NVML_STRUCT_VERSION(…, 1)`, the
/// struct size with the version in the top byte.
const PROCESSES_UTILIZATION_INFO_V1: u32 =
    std::mem::size_of::<NvmlProcessesUtilizationInfo>() as u32 | (1 << 24);

type ProcessesUtilizationInfoFn =
    unsafe extern "C" fn(*mut c_void, *mut NvmlProcessesUtilizationInfo) -> i32;

/// One process sample from either NVML function: (pid, time stamp, SM %).
type ProcessSample = (u32, u64, u32);

/// A loaded and initialised NVML. It stays initialised for the life of the
/// process (no `nvmlShutdown`), like the library itself.
pub struct Nvml {
    handle_by_pci_bus_id: HandleByPciBusIdFn,
    utilization_rates: UtilizationRatesFn,
    encoder_utilization: Option<EncoderDecoderUtilFn>,
    decoder_utilization: Option<EncoderDecoderUtilFn>,
    memory_info_v2: Option<MemoryInfoV2Fn>,
    memory_info_v1: Option<MemoryInfoV1Fn>,
    graphics_procs_v3: Option<RunningProcsV3Fn>,
    graphics_procs_v1: Option<RunningProcsV1Fn>,
    compute_procs_v3: Option<RunningProcsV3Fn>,
    compute_procs_v1: Option<RunningProcsV1Fn>,
    /// Optional, preferred: newer drivers serve graphics processes only
    /// through it (driver 595 returns no samples from the older function).
    processes_utilization_info: Option<ProcessesUtilizationInfoFn>,
    /// Optional fallback for drivers without the newer function.
    process_utilization: Option<ProcessUtilizationFn>,
    /// Per device and PID, the newest process sample seen, so each call reads only
    /// newer ones and reading one PID does not use up another's samples.
    last_seen: std::sync::Mutex<std::collections::HashMap<(usize, u32), u64>>,
    /// Keeps the library loaded while the function pointers are in use.
    _lib: Box<dyn Symbols>,
}

impl Nvml {
    /// Resolve the functions this crate calls and run `nvmlInit_v2`. A
    /// missing symbol or a failing init gives `None`.
    pub fn load(lib: Box<dyn Symbols>) -> Option<Self> {
        // SAFETY: each name is read with the C type NVML documents for it.
        let (init, handle_by_pci_bus_id, utilization_rates) = unsafe {
            (
                function::<InitFn>(&*lib, c"nvmlInit_v2")?,
                function::<HandleByPciBusIdFn>(&*lib, c"nvmlDeviceGetHandleByPciBusId_v2")?,
                function::<UtilizationRatesFn>(&*lib, c"nvmlDeviceGetUtilizationRates")?,
            )
        };
        // SAFETY: optional symbols read with their documented NVML C signatures.
        let (
            encoder_utilization,
            decoder_utilization,
            memory_info_v2,
            memory_info_v1,
            graphics_procs_v3,
            graphics_procs_v1,
            compute_procs_v3,
            compute_procs_v1,
            processes_utilization_info,
            process_utilization,
        ) = unsafe {
            (
                function::<EncoderDecoderUtilFn>(&*lib, c"nvmlDeviceGetEncoderUtilization"),
                function::<EncoderDecoderUtilFn>(&*lib, c"nvmlDeviceGetDecoderUtilization"),
                function::<MemoryInfoV2Fn>(&*lib, c"nvmlDeviceGetMemoryInfo_v2"),
                function::<MemoryInfoV1Fn>(&*lib, c"nvmlDeviceGetMemoryInfo"),
                function::<RunningProcsV3Fn>(&*lib, c"nvmlDeviceGetGraphicsRunningProcesses_v3")
                    .or_else(|| {
                        function::<RunningProcsV3Fn>(
                            &*lib,
                            c"nvmlDeviceGetGraphicsRunningProcesses_v2",
                        )
                    }),
                function::<RunningProcsV1Fn>(&*lib, c"nvmlDeviceGetGraphicsRunningProcesses"),
                function::<RunningProcsV3Fn>(&*lib, c"nvmlDeviceGetComputeRunningProcesses_v3")
                    .or_else(|| {
                        function::<RunningProcsV3Fn>(
                            &*lib,
                            c"nvmlDeviceGetComputeRunningProcesses_v2",
                        )
                    }),
                function::<RunningProcsV1Fn>(&*lib, c"nvmlDeviceGetComputeRunningProcesses"),
                function::<ProcessesUtilizationInfoFn>(
                    &*lib,
                    c"nvmlDeviceGetProcessesUtilizationInfo",
                ),
                function::<ProcessUtilizationFn>(&*lib, c"nvmlDeviceGetProcessUtilization"),
            )
        };
        // SAFETY: nvmlInit_v2 takes no arguments; the library is loaded.
        if unsafe { init() } != NVML_SUCCESS {
            return None;
        }
        Some(Self {
            handle_by_pci_bus_id,
            utilization_rates,
            encoder_utilization,
            decoder_utilization,
            memory_info_v2,
            memory_info_v1,
            graphics_procs_v3,
            graphics_procs_v1,
            compute_procs_v3,
            compute_procs_v1,
            processes_utilization_info,
            process_utilization,
            last_seen: std::sync::Mutex::new(std::collections::HashMap::new()),
            _lib: lib,
        })
    }

    /// Utilization of the GPU at the render adapter's PCI address
    /// (`nvmlDeviceGetHandleByPciBusId_v2` takes the sysfs form,
    /// `0000:2b:00.0`). Other adapters, an unknown address and a reading
    /// above 100 % are [`Utilization::Unavailable`].
    pub fn utilization(&self, adapter: &RenderAdapter) -> Utilization {
        let Some(device) = self.device(adapter) else {
            return Utilization::Unavailable;
        };
        let mut rates = NvmlUtilization { gpu: 0, memory: 0 };
        // SAFETY: `device` came from NVML; `rates` is a writable
        // nvmlUtilization_t.
        if unsafe { (self.utilization_rates)(device, &mut rates) } != NVML_SUCCESS {
            return Utilization::Unavailable;
        }
        u8::try_from(rates.gpu)
            .ok()
            .filter(|&p| p <= 100)
            .map_or(Utilization::Unavailable, Utilization::Percent)
    }
}

impl Nvml {
    /// The NVML device at the render adapter's PCI address.
    fn device(&self, adapter: &RenderAdapter) -> Option<*mut c_void> {
        let RenderAdapter::Pci(address) = adapter else {
            return None;
        };
        let bus_id = CString::new(address.as_str()).ok()?;
        let mut device = std::ptr::null_mut();
        // SAFETY: a NUL-terminated bus ID and a writable out-pointer, as
        // nvmlDeviceGetHandleByPciBusId_v2 requires; `_lib` is loaded.
        let ret = unsafe { (self.handle_by_pci_bus_id)(bus_id.as_ptr(), &mut device) };
        (ret == NVML_SUCCESS && !device.is_null()).then_some(device)
    }
}

/// Samples newer than `last_seen` from `nvmlDeviceGetProcessesUtilizationInfo`.
/// The size query reports the driver's buffer capacity (72 on driver 595),
/// not the number of samples; the fill call sets the real count.
fn samples_v1_info(
    get: ProcessesUtilizationInfoFn,
    device: *mut c_void,
    last_seen: u64,
) -> Result<Vec<ProcessSample>, i32> {
    let mut info = NvmlProcessesUtilizationInfo {
        version: PROCESSES_UTILIZATION_INFO_V1,
        count: 0,
        last_seen,
        array: std::ptr::null_mut(),
    };
    // SAFETY: a versioned struct with a null array asks for the size.
    let ret = unsafe { get(device, &mut info) };
    if ret != NVML_ERROR_INSUFFICIENT_SIZE {
        return Err(ret);
    }
    if info.count == 0 {
        return Ok(Vec::new());
    }
    let mut buffer = vec![NvmlProcessUtilizationInfo::default(); info.count as usize];
    info.array = buffer.as_mut_ptr();
    // SAFETY: `array` holds `count` writable entries.
    let ret = unsafe { get(device, &mut info) };
    if ret != NVML_SUCCESS {
        return Err(ret);
    }
    buffer.truncate(info.count as usize);
    Ok(buffer
        .iter()
        .map(|s| (s.pid, s.time_stamp, s.sm_util))
        .collect())
}

/// Samples newer than `last_seen` from the older
/// `nvmlDeviceGetProcessUtilization` (same size protocol, plain arguments).
fn samples_v0(
    get: ProcessUtilizationFn,
    device: *mut c_void,
    last_seen: u64,
) -> Option<Vec<ProcessSample>> {
    let mut count = 0u32;
    // SAFETY: a null buffer with count 0 asks NVML for the size.
    let ret = unsafe { get(device, std::ptr::null_mut(), &mut count, last_seen) };
    if ret != NVML_ERROR_INSUFFICIENT_SIZE || count == 0 {
        return None;
    }
    let mut buffer = vec![NvmlProcessSample::default(); count as usize];
    // SAFETY: `buffer` holds `count` writable entries.
    if unsafe { get(device, buffer.as_mut_ptr(), &mut count, last_seen) } != NVML_SUCCESS {
        return None;
    }
    buffer.truncate(count as usize);
    Some(
        buffer
            .iter()
            .map(|s| (s.pid, s.time_stamp, s.sm_util))
            .collect(),
    )
}

/// The symbol `name` of `lib` as the function pointer type `F`.
///
/// # Safety
/// `F` must be the C type of `name` in the library behind `lib`.
unsafe fn function<F: Copy>(lib: &dyn Symbols, name: &CStr) -> Option<F> {
    const { assert!(std::mem::size_of::<F>() == std::mem::size_of::<*mut c_void>()) };
    let address = lib.get(name).filter(|p| !p.is_null())?;
    // SAFETY: a non-null code address read as `F`, which the caller vouches
    // for; the size check above rules out non-pointer types.
    Some(unsafe { std::mem::transmute_copy::<*mut c_void, F>(&address) })
}

impl Nvml {
    /// The SM utilization of process `pid` since the previous call (#1004:
    /// the tooltip shows OBS's own share), from
    /// `nvmlDeviceGetProcessesUtilizationInfo`, or the older
    /// `nvmlDeviceGetProcessUtilization` on drivers without it. `None`
    /// without either symbol, without a PCI address, or without a sample for
    /// `pid` in the window (no GPU work). The driver reports PIDs in the
    /// caller's PID namespace (checked in an LXC container, driver 595).
    pub fn process_utilization(&self, adapter: &RenderAdapter, pid: u32) -> Option<u32> {
        let device = self.device(adapter)?;
        let mut seen = self.last_seen.lock().unwrap_or_else(|e| e.into_inner());
        let key = (device as usize, pid);
        let last_seen = seen.get(&key).copied().unwrap_or(0);
        let samples = match (self.processes_utilization_info, self.process_utilization) {
            (Some(get), fallback) => match samples_v1_info(get, device, last_seen) {
                Ok(samples) => samples,
                // A symbol can exist while this GPU or struct version is unsupported.
                Err(NVML_ERROR_NOT_SUPPORTED | NVML_ERROR_ARGUMENT_VERSION_MISMATCH) => {
                    samples_v0(fallback?, device, last_seen)?
                }
                Err(_) => return None,
            },
            (None, Some(get)) => samples_v0(get, device, last_seen)?,
            (None, None) => return None,
        };
        if let Some(newest) = samples.iter().map(|&(_, ts, _)| ts).max() {
            seen.insert(key, last_seen.max(newest));
        }
        let own: Vec<u32> = samples
            .iter()
            .filter(|&&(p, _, _)| p == pid)
            .map(|&(_, _, sm)| sm)
            .collect();
        if own.is_empty() {
            return None;
        }
        let mean = own.iter().map(|&u| u64::from(u)).sum::<u64>() / own.len() as u64;
        u32::try_from(mean).ok().filter(|&m| m <= 100)
    }
}

/// Utilization through `nvml`, or [`Utilization::Unavailable`] without it.
pub fn utilization(nvml: Option<&Nvml>, adapter: &RenderAdapter) -> Utilization {
    nvml.map_or(Utilization::Unavailable, |n| n.utilization(adapter))
}

/// Device VRAM totals from `nvmlDeviceGetMemoryInfo_v2` (or v1 fallback).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NvmlMemoryInfo {
    pub total_bytes: u64,
    pub used_bytes: u64,
    pub free_bytes: u64,
}

/// One running graphics/compute process from NVML `RunningProcesses_v3` (v2/v1 fallback).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NvmlRunningProcess {
    pub pid: u32,
    pub used_gpu_memory: Option<u64>,
}

/// Detects whether the current process runs inside a sandboxed PID namespace
/// (e.g., Flatpak `/.flatpak-info` or container `/run/.containerenv` or nested `NSpid`).
pub fn is_pid_namespaced(root: &std::path::Path) -> bool {
    if root.join(".flatpak-info").exists() || root.join("run/.containerenv").exists() {
        return true;
    }
    if let Ok(status) = std::fs::read_to_string(root.join("proc/self/status")) {
        for line in status.lines() {
            if let Some(rest) = line.strip_prefix("NSpid:") {
                let count = rest.split_whitespace().count();
                if count > 1 {
                    return true;
                }
            }
        }
    }
    false
}

fn query_procs_v3(get: RunningProcsV3Fn, device: *mut c_void) -> Option<Vec<NvmlRunningProcess>> {
    let mut count = 0u32;
    for _ in 0..3 {
        if count == 0 {
            // SAFETY: null buffer with count 0 asks NVML for the entry count.
            let ret = unsafe { get(device, &mut count, std::ptr::null_mut()) };
            if ret == NVML_SUCCESS {
                return Some(Vec::new());
            }
            if ret != NVML_ERROR_INSUFFICIENT_SIZE || count == 0 {
                return None;
            }
        }
        let mut buf = vec![NvmlProcessInfoV3::default(); count as usize];
        // SAFETY: `buf` holds `count` writable `NvmlProcessInfoV3` items.
        let ret = unsafe { get(device, &mut count, buf.as_mut_ptr()) };
        if ret == NVML_ERROR_INSUFFICIENT_SIZE {
            continue;
        }
        if ret != NVML_SUCCESS {
            return None;
        }
        buf.truncate(count as usize);
        return Some(
            buf.into_iter()
                .map(|p| NvmlRunningProcess {
                    pid: p.pid,
                    used_gpu_memory: (p.used_gpu_memory != NVML_VALUE_NOT_AVAILABLE)
                        .then_some(p.used_gpu_memory),
                })
                .collect(),
        );
    }
    None
}

fn query_procs_v1(get: RunningProcsV1Fn, device: *mut c_void) -> Option<Vec<NvmlRunningProcess>> {
    let mut count = 0u32;
    for _ in 0..3 {
        if count == 0 {
            // SAFETY: null buffer with count 0 asks NVML for the entry count.
            let ret = unsafe { get(device, &mut count, std::ptr::null_mut()) };
            if ret == NVML_SUCCESS {
                return Some(Vec::new());
            }
            if ret != NVML_ERROR_INSUFFICIENT_SIZE || count == 0 {
                return None;
            }
        }
        let mut buf = vec![NvmlProcessInfoV1::default(); count as usize];
        // SAFETY: `buf` holds `count` writable `NvmlProcessInfoV1` items.
        let ret = unsafe { get(device, &mut count, buf.as_mut_ptr()) };
        if ret == NVML_ERROR_INSUFFICIENT_SIZE {
            continue;
        }
        if ret != NVML_SUCCESS {
            return None;
        }
        buf.truncate(count as usize);
        return Some(
            buf.into_iter()
                .map(|p| NvmlRunningProcess {
                    pid: p.pid,
                    used_gpu_memory: (p.used_gpu_memory != NVML_VALUE_NOT_AVAILABLE)
                        .then_some(p.used_gpu_memory),
                })
                .collect(),
        );
    }
    None
}

impl Nvml {
    pub fn encoder_utilization(&self, adapter: &RenderAdapter) -> Option<u8> {
        let get = self.encoder_utilization?;
        let device = self.device(adapter)?;
        let (mut util, mut period_us) = (0u32, 0u32);
        // SAFETY: `device` is a live NVML device handle; both out pointers are valid.
        let ret = unsafe { get(device, &mut util, &mut period_us) };
        if ret != NVML_SUCCESS {
            return None;
        }
        u8::try_from(util).ok().filter(|&p| p <= 100)
    }

    pub fn decoder_utilization(&self, adapter: &RenderAdapter) -> Option<u8> {
        let get = self.decoder_utilization?;
        let device = self.device(adapter)?;
        let (mut util, mut period_us) = (0u32, 0u32);
        // SAFETY: `device` is a live NVML device handle; both out pointers are valid.
        let ret = unsafe { get(device, &mut util, &mut period_us) };
        if ret != NVML_SUCCESS {
            return None;
        }
        u8::try_from(util).ok().filter(|&p| p <= 100)
    }

    pub fn memory_info(&self, adapter: &RenderAdapter) -> Option<NvmlMemoryInfo> {
        let device = self.device(adapter)?;
        if let Some(get_v2) = self.memory_info_v2 {
            let mut m = NvmlMemoryV2 {
                version: NVML_MEMORY_V2,
                ..Default::default()
            };
            // SAFETY: versioned `NvmlMemoryV2` struct with valid handle.
            let ret = unsafe { get_v2(device, &mut m) };
            if ret == NVML_SUCCESS {
                return Some(NvmlMemoryInfo {
                    total_bytes: m.total,
                    used_bytes: m.used,
                    free_bytes: m.free,
                });
            }
            if ret != NVML_ERROR_NOT_SUPPORTED && ret != NVML_ERROR_ARGUMENT_VERSION_MISMATCH {
                return None;
            }
        }
        let get_v1 = self.memory_info_v1?;
        let mut m = NvmlMemoryV1::default();
        // SAFETY: valid `NvmlMemoryV1` out pointer with live handle.
        if unsafe { get_v1(device, &mut m) } == NVML_SUCCESS {
            Some(NvmlMemoryInfo {
                total_bytes: m.total,
                used_bytes: m.used,
                free_bytes: m.free,
            })
        } else {
            None
        }
    }

    /// Running graphics and compute processes on `adapter`, merged by PID.
    pub fn running_processes(&self, adapter: &RenderAdapter) -> Option<Vec<NvmlRunningProcess>> {
        let device = self.device(adapter)?;
        let gfx = self
            .graphics_procs_v3
            .and_then(|f| query_procs_v3(f, device))
            .or_else(|| {
                self.graphics_procs_v1
                    .and_then(|f| query_procs_v1(f, device))
            });
        let comp = self
            .compute_procs_v3
            .and_then(|f| query_procs_v3(f, device))
            .or_else(|| {
                self.compute_procs_v1
                    .and_then(|f| query_procs_v1(f, device))
            });
        if gfx.is_none() && comp.is_none() {
            return None;
        }
        let mut by_pid: std::collections::BTreeMap<u32, Option<u64>> =
            std::collections::BTreeMap::new();
        for p in gfx.into_iter().flatten().chain(comp.into_iter().flatten()) {
            by_pid
                .entry(p.pid)
                .and_modify(|cur| {
                    if let Some(m) = p.used_gpu_memory {
                        *cur = Some(cur.map_or(m, |c| c.saturating_add(m)));
                    }
                })
                .or_insert(p.used_gpu_memory);
        }
        let _ = NVML_ERROR_NOT_FOUND;
        Some(
            by_pid
                .into_iter()
                .map(|(pid, used_gpu_memory)| NvmlRunningProcess {
                    pid,
                    used_gpu_memory,
                })
                .collect(),
        )
    }
}
