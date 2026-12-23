//! Tier 1 tests for obs-rust/obs-studio#1021: NVML utilization through a
//! fake symbol table. The fake functions are real `extern "C"` functions,
//! so the resolve-and-call code runs as it does against libnvidia-ml.

#![allow(unsafe_code)] // the fake NVML functions write through out-pointers

use std::collections::HashMap;
use std::ffi::{CStr, c_char, c_void};

use obs_gpu_status::nvml::{LINUX_CANDIDATES, Nvml, Symbols, WINDOWS_CANDIDATES, utilization};
use obs_gpu_status::{RenderAdapter, Utilization};

const NVML_SUCCESS: i32 = 0;
const NVML_ERROR_NOT_FOUND: i32 = 6;
const NVML_ERROR_DRIVER_NOT_LOADED: i32 = 9;

/// The PCI address of the fake GPU and the handle NVML gives for it.
const BUS_ID: &str = "0000:2b:00.0";
const HANDLE: usize = 0x3060;

#[repr(C)]
struct NvmlUtilization {
    gpu: u32,
    memory: u32,
}

extern "C" fn init_ok() -> i32 {
    NVML_SUCCESS
}

extern "C" fn init_no_driver() -> i32 {
    NVML_ERROR_DRIVER_NOT_LOADED
}

extern "C" fn handle_by_bus_id(bus_id: *const c_char, device: *mut *mut c_void) -> i32 {
    // SAFETY: NVML's contract: a NUL-terminated bus ID and a writable out-pointer.
    let bus_id = unsafe { CStr::from_ptr(bus_id) };
    if bus_id.to_str() != Ok(BUS_ID) {
        return NVML_ERROR_NOT_FOUND;
    }
    unsafe { *device = HANDLE as *mut c_void };
    NVML_SUCCESS
}

macro_rules! utilization_rates {
    ($name:ident, $gpu:expr) => {
        extern "C" fn $name(device: *mut c_void, out: *mut NvmlUtilization) -> i32 {
            if device as usize != HANDLE {
                return NVML_ERROR_NOT_FOUND;
            }
            // SAFETY: NVML's contract: a writable out-pointer.
            unsafe {
                *out = NvmlUtilization {
                    gpu: $gpu,
                    memory: 12,
                }
            };
            NVML_SUCCESS
        }
    };
}
utilization_rates!(rates_37, 37);
utilization_rates!(rates_250, 250);

#[derive(Default)]
struct FakeLib(HashMap<&'static CStr, usize>);

impl FakeLib {
    fn with(mut self, name: &'static CStr, f: *const ()) -> Self {
        self.0.insert(name, f as usize);
        self
    }

    fn full(init: *const (), rates: *const ()) -> Self {
        Self::default()
            .with(c"nvmlInit_v2", init)
            .with(
                c"nvmlDeviceGetHandleByPciBusId_v2",
                handle_by_bus_id as *const (),
            )
            .with(c"nvmlDeviceGetUtilizationRates", rates)
    }
}

impl Symbols for FakeLib {
    fn get(&self, name: &CStr) -> Option<*mut c_void> {
        self.0.get(name).map(|&a| a as *mut c_void)
    }
}

fn pci(addr: &str) -> RenderAdapter {
    RenderAdapter::Pci(addr.into())
}

#[test]
fn utilization_maps_to_a_percent() {
    let nvml = Nvml::load(Box::new(FakeLib::full(
        init_ok as *const (),
        rates_37 as *const (),
    )))
    .expect("fake NVML loads");
    assert_eq!(nvml.utilization(&pci(BUS_ID)), Utilization::Percent(37));
}

#[test]
fn missing_library_is_unavailable() {
    assert_eq!(utilization(None, &pci(BUS_ID)), Utilization::Unavailable);
}

#[test]
fn missing_symbol_is_unavailable() {
    let lib = FakeLib::default()
        .with(c"nvmlInit_v2", init_ok as *const ())
        .with(
            c"nvmlDeviceGetHandleByPciBusId_v2",
            handle_by_bus_id as *const (),
        );
    assert!(Nvml::load(Box::new(lib)).is_none());
}

#[test]
fn failing_init_is_unavailable() {
    let lib = FakeLib::full(init_no_driver as *const (), rates_37 as *const ());
    assert!(Nvml::load(Box::new(lib)).is_none());
}

#[test]
fn gpu_nvml_does_not_know_is_unavailable() {
    // An AMD or Intel card next to an NVIDIA one: NVML has no handle for it.
    let nvml = Nvml::load(Box::new(FakeLib::full(
        init_ok as *const (),
        rates_37 as *const (),
    )))
    .unwrap();
    assert_eq!(
        nvml.utilization(&pci("0000:2c:00.0")),
        Utilization::Unavailable
    );
}

#[test]
fn adapter_without_pci_address_is_unavailable() {
    let nvml = Nvml::load(Box::new(FakeLib::full(
        init_ok as *const (),
        rates_37 as *const (),
    )))
    .unwrap();
    for adapter in [
        RenderAdapter::Ambiguous,
        RenderAdapter::Unknown,
        RenderAdapter::RegistryId(0x1_0000_0b5b),
        RenderAdapter::Luid(0xd2a1),
    ] {
        assert_eq!(
            nvml.utilization(&adapter),
            Utilization::Unavailable,
            "{adapter:?}"
        );
    }
}

#[test]
fn percent_above_100_is_unavailable() {
    let nvml = Nvml::load(Box::new(FakeLib::full(
        init_ok as *const (),
        rates_250 as *const (),
    )))
    .unwrap();
    assert_eq!(nvml.utilization(&pci(BUS_ID)), Utilization::Unavailable);
}

#[test]
fn candidates_cover_the_loader_path_and_nixos() {
    assert_eq!(LINUX_CANDIDATES[0], "libnvidia-ml.so.1");
    assert!(LINUX_CANDIDATES.contains(&"/run/opengl-driver/lib/libnvidia-ml.so.1"));
    assert_eq!(WINDOWS_CANDIDATES, &["nvml.dll"]);
}

// nvmlDeviceGetProcessUtilization (the tooltip's "OBS's own share").

const NVML_ERROR_INSUFFICIENT_SIZE: i32 = 7;
const OBS_PID: u32 = 4242;

/// `nvmlProcessUtilizationSample_t`.
#[repr(C)]
#[derive(Clone, Copy)]
struct Sample {
    pid: u32,
    time_stamp: u64,
    sm_util: u32,
    mem_util: u32,
    enc_util: u32,
    dec_util: u32,
}

const fn sample(pid: u32, time_stamp: u64, sm_util: u32) -> Sample {
    Sample {
        pid,
        time_stamp,
        sm_util,
        mem_util: 0,
        enc_util: 0,
        dec_util: 0,
    }
}

/// OBS twice (20 % and 30 %) and another process (50 %).
const SAMPLES: [Sample; 3] = [
    sample(OBS_PID, 100, 20),
    sample(999, 150, 50),
    sample(OBS_PID, 200, 30),
];

/// The NVML size protocol: without samples newer than `last_seen`,
/// NVML_ERROR_NOT_FOUND; a call with too small a buffer gets
/// NVML_ERROR_INSUFFICIENT_SIZE and the needed count; then the samples. Each
/// generated function records the `last_seen` of every call in its own
/// static, so tests running in parallel do not mix.
macro_rules! process_utilization {
    ($name:ident, $seen:ident) => {
        static $seen: std::sync::Mutex<Vec<u64>> = std::sync::Mutex::new(Vec::new());

        extern "C" fn $name(
            device: *mut c_void,
            out: *mut Sample,
            count: *mut u32,
            last_seen: u64,
        ) -> i32 {
            if device as usize != HANDLE {
                return NVML_ERROR_NOT_FOUND;
            }
            $seen
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .push(last_seen);
            let fresh: Vec<Sample> = SAMPLES
                .iter()
                .copied()
                .filter(|s| s.time_stamp > last_seen)
                .collect();
            if fresh.is_empty() {
                return NVML_ERROR_NOT_FOUND;
            }
            // SAFETY: NVML's contract: `count` is writable, `out` holds `*count`.
            unsafe {
                if out.is_null() || (*count as usize) < fresh.len() {
                    *count = fresh.len() as u32;
                    return NVML_ERROR_INSUFFICIENT_SIZE;
                }
                for (i, s) in fresh.iter().enumerate() {
                    *out.add(i) = *s;
                }
                *count = fresh.len() as u32;
            }
            NVML_SUCCESS
        }
    };
}
process_utilization!(process_utilization_seen, SEEN);
process_utilization!(process_utilization, UNUSED_SEEN);

fn with_process(lib: FakeLib) -> FakeLib {
    lib.with(
        c"nvmlDeviceGetProcessUtilization",
        process_utilization as *const (),
    )
}

#[test]
fn process_share_is_the_mean_of_its_samples_and_only_new_samples_count() {
    let lib = FakeLib::full(init_ok as *const (), rates_37 as *const ()).with(
        c"nvmlDeviceGetProcessUtilization",
        process_utilization_seen as *const (),
    );
    let nvml = Nvml::load(Box::new(lib)).unwrap();
    assert_eq!(nvml.process_utilization(&pci(BUS_ID), OBS_PID), Some(25));
    // The next call asks only for samples after the newest one seen (200):
    // there are none, so there is no share. Calls: size and fill with 0,
    // then size with 200.
    assert_eq!(nvml.process_utilization(&pci(BUS_ID), OBS_PID), None);
    assert_eq!(*SEEN.lock().unwrap(), vec![0, 0, 200]);
}

#[test]
fn process_without_samples_has_no_share() {
    // A process without GPU work in the window has no sample.
    let nvml = Nvml::load(Box::new(with_process(FakeLib::full(
        init_ok as *const (),
        rates_37 as *const (),
    ))))
    .unwrap();
    assert_eq!(nvml.process_utilization(&pci(BUS_ID), 31337), None);
}

#[test]
fn process_share_is_optional() {
    // Older drivers lack the symbol: the whole-GPU value still works.
    let nvml = Nvml::load(Box::new(FakeLib::full(
        init_ok as *const (),
        rates_37 as *const (),
    )))
    .unwrap();
    assert_eq!(nvml.utilization(&pci(BUS_ID)), Utilization::Percent(37));
    assert_eq!(nvml.process_utilization(&pci(BUS_ID), OBS_PID), None);
}

// nvmlDeviceGetProcessesUtilizationInfo: driver 595.104.02 (RTX 3060) gives
// graphics processes (OBS, Xorg) only through this one; the older
// nvmlDeviceGetProcessUtilization returns NVML_ERROR_NOT_FOUND there.

const NVML_ERROR_ARGUMENT_VERSION_MISMATCH: i32 = 25;

/// `nvmlProcessUtilizationInfo_v1_t`.
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct InfoSample {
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
struct InfoV1 {
    version: u32,
    count: u32,
    last_seen: u64,
    array: *mut InfoSample,
}

/// `nvmlProcessesUtilizationInfo_v1`: NVML_STRUCT_VERSION(…, 1).
const INFO_V1: u32 = std::mem::size_of::<InfoV1>() as u32 | (1 << 24);

/// The size query of the real driver reports its buffer capacity (72), not
/// the number of samples; the fill call then sets the real count.
const DRIVER_CAPACITY: u32 = 72;

macro_rules! processes_utilization_info {
    ($name:ident, $seen:ident) => {
        static $seen: std::sync::Mutex<Vec<u64>> = std::sync::Mutex::new(Vec::new());

        extern "C" fn $name(device: *mut c_void, info: *mut InfoV1) -> i32 {
            if device as usize != HANDLE {
                return NVML_ERROR_NOT_FOUND;
            }
            // SAFETY: NVML's contract: a writable, versioned struct.
            let info = unsafe { &mut *info };
            if info.version != INFO_V1 {
                return NVML_ERROR_ARGUMENT_VERSION_MISMATCH;
            }
            $seen
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .push(info.last_seen);
            let fresh: Vec<Sample> = SAMPLES
                .iter()
                .copied()
                .filter(|s| s.time_stamp > info.last_seen)
                .collect();
            if fresh.is_empty() {
                return NVML_ERROR_NOT_FOUND;
            }
            if info.array.is_null() || info.count < DRIVER_CAPACITY {
                info.count = DRIVER_CAPACITY;
                return NVML_ERROR_INSUFFICIENT_SIZE;
            }
            for (i, s) in fresh.iter().enumerate() {
                // SAFETY: `array` holds `count` (>= the capacity) entries.
                unsafe {
                    *info.array.add(i) = InfoSample {
                        time_stamp: s.time_stamp,
                        pid: s.pid,
                        sm_util: s.sm_util,
                        ..Default::default()
                    }
                };
            }
            info.count = fresh.len() as u32;
            NVML_SUCCESS
        }
    };
}
processes_utilization_info!(info_seen, INFO_SEEN);
processes_utilization_info!(info_plain, UNUSED_INFO_SEEN);

/// Driver 595: the old function exists but finds no samples.
extern "C" fn process_utilization_595(_: *mut c_void, _: *mut Sample, _: *mut u32, _: u64) -> i32 {
    NVML_ERROR_NOT_FOUND
}

#[test]
fn processes_utilization_info_gives_the_share_and_only_new_samples() {
    let lib = FakeLib::full(init_ok as *const (), rates_37 as *const ()).with(
        c"nvmlDeviceGetProcessesUtilizationInfo",
        info_seen as *const (),
    );
    let nvml = Nvml::load(Box::new(lib)).unwrap();
    assert_eq!(nvml.process_utilization(&pci(BUS_ID), OBS_PID), Some(25));
    assert_eq!(nvml.process_utilization(&pci(BUS_ID), OBS_PID), None);
    // Size and fill with 0, then size with the newest sample seen (200).
    assert_eq!(*INFO_SEEN.lock().unwrap(), vec![0, 0, 200]);
}

#[test]
fn processes_utilization_info_is_preferred_over_the_old_function() {
    // As on driver 595: both symbols exist, only the new one has samples.
    let lib = FakeLib::full(init_ok as *const (), rates_37 as *const ())
        .with(
            c"nvmlDeviceGetProcessUtilization",
            process_utilization_595 as *const (),
        )
        .with(
            c"nvmlDeviceGetProcessesUtilizationInfo",
            info_plain as *const (),
        );
    let nvml = Nvml::load(Box::new(lib)).unwrap();
    assert_eq!(nvml.process_utilization(&pci(BUS_ID), OBS_PID), Some(25));
}

#[test]
fn each_pid_keeps_its_own_window() {
    // Reading OBS's share must not use up the other process's samples.
    let lib = FakeLib::full(init_ok as *const (), rates_37 as *const ()).with(
        c"nvmlDeviceGetProcessesUtilizationInfo",
        info_plain as *const (),
    );
    let nvml = Nvml::load(Box::new(lib)).unwrap();
    assert_eq!(nvml.process_utilization(&pci(BUS_ID), OBS_PID), Some(25));
    assert_eq!(nvml.process_utilization(&pci(BUS_ID), 999), Some(50));
    assert_eq!(nvml.process_utilization(&pci(BUS_ID), OBS_PID), None);
}

extern "C" fn handle_two_devices(bus_id: *const c_char, device: *mut *mut c_void) -> i32 {
    // SAFETY: the caller provides a terminated bus ID and writable output.
    let bus_id = unsafe { CStr::from_ptr(bus_id) };
    let handle = match bus_id.to_bytes() {
        b"0000:2b:00.0" => HANDLE,
        b"0000:2c:00.0" => HANDLE + 1,
        _ => return NVML_ERROR_NOT_FOUND,
    };
    // SAFETY: the output points to the caller's handle slot.
    unsafe { *device = handle as *mut c_void };
    NVML_SUCCESS
}

extern "C" fn process_two_devices(
    device: *mut c_void,
    out: *mut Sample,
    count: *mut u32,
    last_seen: u64,
) -> i32 {
    if ![HANDLE, HANDLE + 1].contains(&(device as usize)) {
        return NVML_ERROR_NOT_FOUND;
    }
    // Both GPUs have samples in the same sampling window.
    // SAFETY: delegates with the same writable buffer contract.
    process_utilization(HANDLE as *mut c_void, out, count, last_seen)
}

#[test]
fn each_adapter_keeps_its_own_process_window() {
    let lib = FakeLib::full(init_ok as *const (), rates_37 as *const ())
        .with(
            c"nvmlDeviceGetHandleByPciBusId_v2",
            handle_two_devices as *const (),
        )
        .with(
            c"nvmlDeviceGetProcessUtilization",
            process_two_devices as *const (),
        );
    let nvml = Nvml::load(Box::new(lib)).unwrap();
    assert_eq!(nvml.process_utilization(&pci(BUS_ID), OBS_PID), Some(25));
    assert_eq!(
        nvml.process_utilization(&pci("0000:2c:00.0"), OBS_PID),
        Some(25)
    );
    assert_eq!(nvml.process_utilization(&pci(BUS_ID), OBS_PID), None);
}

extern "C" fn info_not_supported(_: *mut c_void, _: *mut InfoV1) -> i32 {
    3 // NVML_ERROR_NOT_SUPPORTED
}

#[test]
fn unsupported_new_process_api_falls_back_to_old_api() {
    let lib = with_process(FakeLib::full(init_ok as *const (), rates_37 as *const ())).with(
        c"nvmlDeviceGetProcessesUtilizationInfo",
        info_not_supported as *const (),
    );
    let nvml = Nvml::load(Box::new(lib)).unwrap();
    assert_eq!(nvml.process_utilization(&pci(BUS_ID), OBS_PID), Some(25));
}

#[repr(C)]
struct NvmlMemoryV2Fake {
    version: u32,
    total: u64,
    reserved: u64,
    free: u64,
    used: u64,
}

#[repr(C)]
struct NvmlProcessInfoV3Fake {
    pid: u32,
    used_gpu_memory: u64,
    gpu_instance_id: u32,
    compute_instance_id: u32,
}

extern "C" fn fake_encoder_util(device: *mut c_void, util: *mut u32, sampling_us: *mut u32) -> i32 {
    if device as usize != HANDLE {
        return NVML_ERROR_NOT_FOUND;
    }
    unsafe {
        *util = 48;
        *sampling_us = 100_000;
    }
    NVML_SUCCESS
}

extern "C" fn fake_decoder_util(device: *mut c_void, util: *mut u32, sampling_us: *mut u32) -> i32 {
    if device as usize != HANDLE {
        return NVML_ERROR_NOT_FOUND;
    }
    unsafe {
        *util = 17;
        *sampling_us = 100_000;
    }
    NVML_SUCCESS
}

extern "C" fn fake_memory_v2(device: *mut c_void, mem: *mut NvmlMemoryV2Fake) -> i32 {
    if device as usize != HANDLE {
        return NVML_ERROR_NOT_FOUND;
    }
    unsafe {
        (*mem).total = 12_000_000_000;
        (*mem).reserved = 200_000_000;
        (*mem).free = 8_800_000_000;
        (*mem).used = 3_000_000_000;
    }
    NVML_SUCCESS
}

extern "C" fn fake_graphics_procs_v3(
    device: *mut c_void,
    count: *mut u32,
    infos: *mut NvmlProcessInfoV3Fake,
) -> i32 {
    if device as usize != HANDLE {
        return NVML_ERROR_NOT_FOUND;
    }
    unsafe {
        if *count < 2 {
            *count = 2;
            return 7; // NVML_ERROR_INSUFFICIENT_SIZE
        }
        *count = 2;
        *infos.add(0) = NvmlProcessInfoV3Fake {
            pid: OBS_PID,
            used_gpu_memory: 500_000_000,
            gpu_instance_id: 0xFFFF_FFFF,
            compute_instance_id: 0xFFFF_FFFF,
        };
        *infos.add(1) = NvmlProcessInfoV3Fake {
            pid: 9001,
            used_gpu_memory: 1_200_000_000,
            gpu_instance_id: 0xFFFF_FFFF,
            compute_instance_id: 0xFFFF_FFFF,
        };
    }
    NVML_SUCCESS
}

#[test]
fn reads_encoder_decoder_memory_v2_and_running_processes_v3_with_retry() {
    let lib = FakeLib::full(init_ok as *const (), rates_37 as *const ())
        .with(
            c"nvmlDeviceGetEncoderUtilization",
            fake_encoder_util as *const (),
        )
        .with(
            c"nvmlDeviceGetDecoderUtilization",
            fake_decoder_util as *const (),
        )
        .with(c"nvmlDeviceGetMemoryInfo_v2", fake_memory_v2 as *const ())
        .with(
            c"nvmlDeviceGetGraphicsRunningProcesses_v3",
            fake_graphics_procs_v3 as *const (),
        );
    let nvml = Nvml::load(Box::new(lib)).unwrap();
    assert_eq!(nvml.encoder_utilization(&pci(BUS_ID)), Some(48));
    assert_eq!(nvml.decoder_utilization(&pci(BUS_ID)), Some(17));
    let mem = nvml.memory_info(&pci(BUS_ID)).expect("memory_info");
    assert_eq!(mem.total_bytes, 12_000_000_000);
    assert_eq!(mem.used_bytes, 3_000_000_000);
    let procs = nvml
        .running_processes(&pci(BUS_ID))
        .expect("running_processes");
    assert_eq!(procs.len(), 2);
    assert_eq!(procs[0].pid, OBS_PID);
    assert_eq!(procs[0].used_gpu_memory, Some(500_000_000));
}

#[test]
fn linux_backend_degrades_cleanly_in_flatpak_pid_namespace() {
    use obs_gpu_status::backend::{GpuRole, GpuTelemetryBackend, TelemetryScope};
    use obs_gpu_status::fdinfo::FdinfoProcessSnapshot;
    use obs_gpu_status::linux_model::{LinuxNvmlSample, LinuxPlatformProbe, LinuxTelemetryBackend};
    use obs_gpu_status::nvml::{NvmlMemoryInfo, NvmlRunningProcess};
    use obs_gpu_status::{AmdGpuMetrics, DrmCardInfo, GpuDevice, RenderHint, Vendor};

    struct FlatpakNvidiaProbe;
    impl LinuxPlatformProbe for FlatpakNvidiaProbe {
        fn detect_drm_cards(&mut self) -> Vec<DrmCardInfo> {
            vec![DrmCardInfo {
                card_index: 0,
                pci: Some(BUS_ID.into()),
                vendor: Vendor::Nvidia,
                device_id: Some("2504".into()),
                render_node: true,
                role: GpuRole::Discrete,
                vram_total_bytes: None,
                vram_used_bytes: None,
                is_runtime_suspended: false,
            }]
        }
        fn extra_nvidia_devices(&mut self) -> Vec<GpuDevice> {
            vec![GpuDevice {
                vendor: Vendor::Nvidia,
                device_id: Some("2504".into()),
                name: Some("NVIDIA GeForce RTX 3060".into()),
                render_node: true,
            }]
        }
        fn resolve_adapter(&self, _hint: RenderHint<'_>) -> RenderAdapter {
            pci(BUS_ID)
        }
        fn amdgpu_metrics(&mut self, _pci: &str) -> Option<AmdGpuMetrics> {
            None
        }
        fn amdgpu_busy(&mut self, _pci: &str) -> Utilization {
            Utilization::Unavailable
        }
        fn nvml_sample(
            &mut self,
            _pci: &str,
            _self_pid: u32,
            skip_host_pids: bool,
        ) -> Option<LinuxNvmlSample> {
            assert!(
                skip_host_pids,
                "Flatpak PID namespace must skip host-PID matching"
            );
            Some(LinuxNvmlSample {
                whole: Some(37),
                encoder: Some(48),
                decoder: Some(17),
                memory: Some(NvmlMemoryInfo {
                    total_bytes: 12_000_000_000,
                    used_bytes: 3_000_000_000,
                    free_bytes: 9_000_000_000,
                }),
                obs_percent: None,
                running_processes: vec![NvmlRunningProcess {
                    pid: 9999,
                    used_gpu_memory: Some(500_000_000),
                }],
            })
        }
        fn intel_pmu_utilization(&mut self, _pci: &str) -> Option<Utilization> {
            None
        }
        fn read_fdinfo_processes(&mut self) -> (u64, Vec<FdinfoProcessSnapshot>, bool) {
            (1_000_000_000, Vec::new(), false)
        }
        fn is_pid_namespaced(&self) -> bool {
            true
        }
        fn self_pid(&self) -> u32 {
            2
        }
        fn process_name(&mut self, _pid: u32) -> Option<String> {
            None
        }
    }

    let mut backend = LinuxTelemetryBackend::new(FlatpakNvidiaProbe);
    let frame = backend.sample(&pci(BUS_ID));
    assert!(frame.capabilities.whole_gpu_utilization);
    assert!(!frame.capabilities.per_process_utilization);
    assert!(!frame.capabilities.top_external_processes);
    assert_eq!(frame.capabilities.scope, TelemetryScope::ObsOnlySandboxed);
    assert!(frame.capabilities.engine_breakdown.video_encode);
    assert!(frame.capabilities.engine_breakdown.video_decode);
    assert_eq!(frame.gpus.len(), 1);
    assert_eq!(frame.gpus[0].utilization, Utilization::Percent(37));
    assert_eq!(frame.gpus[0].engines.video_encode, Some(48));
    assert_eq!(frame.gpus[0].engines.video_decode, Some(17));
    assert!(frame.gpus[0].top_processes.is_empty());
}

#[test]
fn linux_backend_nvidia_only_skips_fdinfo_scan() {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use obs_gpu_status::backend::{GpuRole, GpuTelemetryBackend};
    use obs_gpu_status::fdinfo::FdinfoProcessSnapshot;
    use obs_gpu_status::linux_model::{LinuxNvmlSample, LinuxPlatformProbe, LinuxTelemetryBackend};
    use obs_gpu_status::nvml::NvmlMemoryInfo;
    use obs_gpu_status::{AmdGpuMetrics, DrmCardInfo, GpuDevice, RenderHint, Vendor};

    struct NvidiaOnlyProbe {
        fdinfo_calls: Arc<AtomicUsize>,
    }
    impl LinuxPlatformProbe for NvidiaOnlyProbe {
        fn detect_drm_cards(&mut self) -> Vec<DrmCardInfo> {
            vec![DrmCardInfo {
                card_index: 0,
                pci: Some(BUS_ID.into()),
                vendor: Vendor::Nvidia,
                device_id: Some("2504".into()),
                render_node: true,
                role: GpuRole::Discrete,
                vram_total_bytes: None,
                vram_used_bytes: None,
                is_runtime_suspended: false,
            }]
        }
        fn extra_nvidia_devices(&mut self) -> Vec<GpuDevice> {
            Vec::new()
        }
        fn resolve_adapter(&self, _hint: RenderHint<'_>) -> RenderAdapter {
            pci(BUS_ID)
        }
        fn amdgpu_metrics(&mut self, _pci: &str) -> Option<AmdGpuMetrics> {
            None
        }
        fn amdgpu_busy(&mut self, _pci: &str) -> Utilization {
            Utilization::Unavailable
        }
        fn nvml_sample(
            &mut self,
            _pci: &str,
            _self_pid: u32,
            _skip_host_pids: bool,
        ) -> Option<LinuxNvmlSample> {
            Some(LinuxNvmlSample {
                whole: Some(25),
                encoder: Some(10),
                decoder: Some(5),
                memory: Some(NvmlMemoryInfo {
                    total_bytes: 8_000_000_000,
                    used_bytes: 2_000_000_000,
                    free_bytes: 6_000_000_000,
                }),
                obs_percent: Some(12),
                running_processes: Vec::new(),
            })
        }
        fn intel_pmu_utilization(&mut self, _pci: &str) -> Option<Utilization> {
            None
        }
        fn read_fdinfo_processes(&mut self) -> (u64, Vec<FdinfoProcessSnapshot>, bool) {
            self.fdinfo_calls.fetch_add(1, Ordering::Relaxed);
            (1_000_000_000, Vec::new(), true)
        }
        fn is_pid_namespaced(&self) -> bool {
            false
        }
        fn self_pid(&self) -> u32 {
            42
        }
        fn process_name(&mut self, _pid: u32) -> Option<String> {
            None
        }
    }

    let fdinfo_calls = Arc::new(AtomicUsize::new(0));
    let mut backend = LinuxTelemetryBackend::new(NvidiaOnlyProbe {
        fdinfo_calls: Arc::clone(&fdinfo_calls),
    });
    for _ in 0..3 {
        let frame = backend.sample(&pci(BUS_ID));
        assert_eq!(frame.gpus.len(), 1);
        assert_eq!(frame.gpus[0].utilization, Utilization::Percent(25));
    }
    assert_eq!(
        fdinfo_calls.load(Ordering::Relaxed),
        0,
        "NVIDIA-only hosts must never invoke read_fdinfo_processes()"
    );
}

#[test]
fn linux_backend_suspended_amd_card_skips_fdinfo_scan() {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use obs_gpu_status::backend::{GpuRole, GpuTelemetryBackend};
    use obs_gpu_status::fdinfo::FdinfoProcessSnapshot;
    use obs_gpu_status::linux_model::{LinuxNvmlSample, LinuxPlatformProbe, LinuxTelemetryBackend};
    use obs_gpu_status::{AmdGpuMetrics, DrmCardInfo, GpuDevice, RenderHint, Vendor};

    struct SuspendedAmdProbe {
        fdinfo_calls: Arc<AtomicUsize>,
    }
    impl LinuxPlatformProbe for SuspendedAmdProbe {
        fn detect_drm_cards(&mut self) -> Vec<DrmCardInfo> {
            vec![DrmCardInfo {
                card_index: 0,
                pci: Some(BUS_ID.into()),
                vendor: Vendor::Amd,
                device_id: Some("73df".into()),
                render_node: true,
                role: GpuRole::Discrete,
                vram_total_bytes: None,
                vram_used_bytes: None,
                is_runtime_suspended: true,
            }]
        }
        fn extra_nvidia_devices(&mut self) -> Vec<GpuDevice> {
            Vec::new()
        }
        fn resolve_adapter(&self, _hint: RenderHint<'_>) -> RenderAdapter {
            pci(BUS_ID)
        }
        fn amdgpu_metrics(&mut self, _pci: &str) -> Option<AmdGpuMetrics> {
            None
        }
        fn amdgpu_busy(&mut self, _pci: &str) -> Utilization {
            Utilization::Unavailable
        }
        fn nvml_sample(
            &mut self,
            _pci: &str,
            _self_pid: u32,
            _skip_host_pids: bool,
        ) -> Option<LinuxNvmlSample> {
            None
        }
        fn intel_pmu_utilization(&mut self, _pci: &str) -> Option<Utilization> {
            None
        }
        fn read_fdinfo_processes(&mut self) -> (u64, Vec<FdinfoProcessSnapshot>, bool) {
            self.fdinfo_calls.fetch_add(1, Ordering::Relaxed);
            (1_000_000_000, Vec::new(), true)
        }
        fn is_pid_namespaced(&self) -> bool {
            false
        }
        fn self_pid(&self) -> u32 {
            42
        }
        fn process_name(&mut self, _pid: u32) -> Option<String> {
            None
        }
    }

    let fdinfo_calls = Arc::new(AtomicUsize::new(0));
    let mut backend = LinuxTelemetryBackend::new(SuspendedAmdProbe {
        fdinfo_calls: Arc::clone(&fdinfo_calls),
    });
    let frame = backend.sample(&pci(BUS_ID));
    assert_eq!(frame.gpus[0].utilization, Utilization::Percent(0));
    assert_eq!(frame.gpus[0].backend_tag, "amdgpu-suspended");
    assert_eq!(
        fdinfo_calls.load(Ordering::Relaxed),
        0,
        "runtime-suspended AMD cards must not trigger read_fdinfo_processes()"
    );
}
