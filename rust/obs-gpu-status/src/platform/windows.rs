//! Windows GPU enumeration through DXGI (obs-rust/obs-studio#942):
//! `CreateDXGIFactory1`, then `IDXGIFactory1::EnumAdapters1` and
//! `IDXGIAdapter1::GetDesc1`, called through their COM vtables. The mapping
//! to [`GpuDevice`] is [`crate::dxgi::devices_from_dxgi`].

use std::collections::BTreeMap;
use std::ffi::c_void;
use std::time::Instant;

use libloading::Library;

use crate::backend::GpuTelemetryBackend;
use crate::dxgi::{AdapterDesc, DxgiVideoMemoryInfo};
use crate::pdh::{
    D3dkmtAdapterSample, D3dkmtEngineType, D3dkmtNodeSample, PdhMultiSample, WindowsPlatformProbe,
    WindowsTelemetryBackend,
};

#[repr(C)]
struct Guid {
    data1: u32,
    data2: u16,
    data3: u16,
    data4: [u8; 8],
}

/// `IID_IDXGIFactory1`: 770aae78-f26f-4dba-a829-253c83d1b387.
const IID_IDXGI_FACTORY1: Guid = Guid {
    data1: 0x770a_ae78,
    data2: 0xf26f,
    data3: 0x4dba,
    data4: [0xa8, 0x29, 0x25, 0x3c, 0x83, 0xd1, 0xb3, 0x87],
};

/// `DXGI_ERROR_NOT_FOUND`: `EnumAdapters1` ran past the last adapter.
const DXGI_ERROR_NOT_FOUND: i32 = 0x887A_0002_u32 as i32;

/// `DXGI_ADAPTER_DESC1`.
#[repr(C)]
struct AdapterDesc1 {
    description: [u16; 128],
    vendor_id: u32,
    device_id: u32,
    sub_sys_id: u32,
    revision: u32,
    dedicated_video_memory: usize,
    dedicated_system_memory: usize,
    shared_system_memory: usize,
    adapter_luid_low: u32,
    adapter_luid_high: i32,
    flags: u32,
}

// `sizeof(DXGI_ADAPTER_DESC1)` from dxgi.h on 64-bit Windows.
#[cfg(target_pointer_width = "64")]
const _: () = assert!(std::mem::size_of::<AdapterDesc1>() == 312);

/// `IID_IDXGIAdapter3`: 645967a4-1392-4310-a798-8053ce3e93fd.
const IID_IDXGI_ADAPTER3: Guid = Guid {
    data1: 0x6459_67a4,
    data2: 0x1392,
    data3: 0x4310,
    data4: [0xa7, 0x98, 0x80, 0x53, 0xce, 0x3e, 0x93, 0xfd],
};

/// `DXGI_MEMORY_SEGMENT_GROUP_LOCAL` / `NON_LOCAL`.
const DXGI_MEMORY_SEGMENT_GROUP_LOCAL: u32 = 0;
const DXGI_MEMORY_SEGMENT_GROUP_NON_LOCAL: u32 = 1;

/// `DXGI_QUERY_VIDEO_MEMORY_INFO`.
#[repr(C)]
struct DxgiQueryVideoMemoryInfo {
    budget: u64,
    current_usage: u64,
    available_for_reservation: u64,
    current_reservation: u64,
}

const _: () = assert!(std::mem::size_of::<DxgiQueryVideoMemoryInfo>() == 32);

// Vtable slots: IUnknown 0-2, IDXGIObject 3-6, IDXGIFactory 7-11,
// IDXGIFactory1 12-13; IDXGIAdapter 7-9, IDXGIAdapter1 10, IDXGIAdapter2 11,
// IDXGIAdapter3::QueryVideoMemoryInfo 14.
const SLOT_QUERY_INTERFACE: usize = 0;
const SLOT_RELEASE: usize = 2;
const SLOT_ENUM_ADAPTERS1: usize = 12;
const SLOT_IS_CURRENT: usize = 13;
const SLOT_GET_DESC1: usize = 10;
const SLOT_QUERY_VIDEO_MEMORY_INFO: usize = 14;

#[link(name = "dxgi")]
unsafe extern "system" {
    fn CreateDXGIFactory1(riid: *const Guid, factory: *mut *mut c_void) -> i32;
}

/// The vtable entry at `slot` of COM object `object`.
///
/// # Safety
/// `object` is a live COM interface pointer whose vtable has `slot`.
unsafe fn vtable_slot(object: *mut c_void, slot: usize) -> *const c_void {
    // SAFETY: a COM object starts with a pointer to its vtable of function
    // pointers; the caller guarantees the slot exists.
    unsafe { *(*(object as *const *const *const c_void)).add(slot) }
}

/// # Safety
/// `object` is a live COM interface pointer the caller owns one reference to.
unsafe fn release(object: *mut c_void) {
    // SAFETY: slot 2 of every COM interface is IUnknown::Release.
    unsafe {
        let f: unsafe extern "system" fn(*mut c_void) -> u32 =
            std::mem::transmute(vtable_slot(object, SLOT_RELEASE));
        f(object);
    }
}

/// Query `IDXGIAdapter3::QueryVideoMemoryInfo` on an already-queried `IDXGIAdapter3`.
///
/// # Safety
/// `adapter3` is a live `IDXGIAdapter3` COM interface pointer.
unsafe fn query_adapter3_memory_from_iface(adapter3: *mut c_void) -> Option<DxgiVideoMemoryInfo> {
    // SAFETY: `adapter3` is a live IDXGIAdapter3; slot 14 is QueryVideoMemoryInfo.
    unsafe {
        let query_mem: unsafe extern "system" fn(
            *mut c_void,
            u32,
            u32,
            *mut DxgiQueryVideoMemoryInfo,
        ) -> i32 = std::mem::transmute(vtable_slot(adapter3, SLOT_QUERY_VIDEO_MEMORY_INFO));
        let mut local: DxgiQueryVideoMemoryInfo = std::mem::zeroed();
        let mut non_local: DxgiQueryVideoMemoryInfo = std::mem::zeroed();
        let ok_local = query_mem(adapter3, 0, DXGI_MEMORY_SEGMENT_GROUP_LOCAL, &mut local) >= 0;
        let ok_non_local = query_mem(
            adapter3,
            0,
            DXGI_MEMORY_SEGMENT_GROUP_NON_LOCAL,
            &mut non_local,
        ) >= 0;
        if !ok_local && !ok_non_local {
            return None;
        }
        Some(DxgiVideoMemoryInfo {
            local_usage: if ok_local { local.current_usage } else { 0 },
            local_budget: if ok_local { local.budget } else { 0 },
            non_local_usage: if ok_non_local {
                non_local.current_usage
            } else {
                0
            },
            non_local_budget: if ok_non_local { non_local.budget } else { 0 },
        })
    }
}

/// # Safety
/// `adapter` is a live `IDXGIAdapter1` COM interface pointer.
unsafe fn query_interface_adapter3(adapter: *mut c_void) -> Option<*mut c_void> {
    let mut adapter3: *mut c_void = std::ptr::null_mut();
    // SAFETY: slot 0 is IUnknown::QueryInterface on the live `adapter`.
    let hr = unsafe {
        let qi: unsafe extern "system" fn(*mut c_void, *const Guid, *mut *mut c_void) -> i32 =
            std::mem::transmute(vtable_slot(adapter, SLOT_QUERY_INTERFACE));
        qi(adapter, &IID_IDXGI_ADAPTER3, &mut adapter3)
    };
    if hr < 0 || adapter3.is_null() {
        None
    } else {
        Some(adapter3)
    }
}

/// Cached `IDXGIFactory1` + per-LUID `IDXGIAdapter3` handles (#7445) so 1 Hz
/// telemetry ticks call `QueryVideoMemoryInfo` directly without recreating the
/// factory or re-enumerating adapters unless `IDXGIFactory1::IsCurrent()` returns
/// false (GPU hotplug / TDR).
struct DxgiCache {
    factory: *mut c_void,
    adapters: Vec<AdapterDesc>,
    adapter3s: Vec<(u64, *mut c_void)>,
}

// SAFETY: `DxgiCache` owns its COM references exclusively inside
// `RealWindowsProbe` on the single telemetry worker thread and is never shared.
unsafe impl Send for DxgiCache {}

impl DxgiCache {
    fn new() -> Self {
        Self {
            factory: std::ptr::null_mut(),
            adapters: Vec::new(),
            adapter3s: Vec::new(),
        }
    }

    fn clear(&mut self) {
        for (_, adapter3) in self.adapter3s.drain(..) {
            if !adapter3.is_null() {
                // SAFETY: we own one COM reference per cached `IDXGIAdapter3`.
                unsafe { release(adapter3) };
            }
        }
        if !self.factory.is_null() {
            // SAFETY: we own one COM reference to `self.factory`.
            unsafe { release(self.factory) };
            self.factory = std::ptr::null_mut();
        }
        self.adapters.clear();
    }

    fn is_current(&self) -> bool {
        if self.factory.is_null() {
            return false;
        }
        // SAFETY: `self.factory` is a live `IDXGIFactory1`; slot 13 is `IsCurrent`.
        unsafe {
            let is_current: unsafe extern "system" fn(*mut c_void) -> i32 =
                std::mem::transmute(vtable_slot(self.factory, SLOT_IS_CURRENT));
            is_current(self.factory) != 0
        }
    }

    fn rebuild(&mut self) {
        self.clear();
        let mut factory: *mut c_void = std::ptr::null_mut();
        // SAFETY: a valid IID and out-pointer; on success we own `factory`.
        if unsafe { CreateDXGIFactory1(&IID_IDXGI_FACTORY1, &mut factory) } < 0 || factory.is_null()
        {
            return;
        }
        self.factory = factory;
        // SAFETY: `factory` is a live IDXGIFactory1 (slot 12 is EnumAdapters1).
        let enum_adapters1: unsafe extern "system" fn(*mut c_void, u32, *mut *mut c_void) -> i32 =
            unsafe { std::mem::transmute(vtable_slot(factory, SLOT_ENUM_ADAPTERS1)) };
        for index in 0u32.. {
            let mut adapter: *mut c_void = std::ptr::null_mut();
            // SAFETY: live factory and valid out-pointer; on success we own `adapter`.
            let hr = unsafe { enum_adapters1(factory, index, &mut adapter) };
            if hr == DXGI_ERROR_NOT_FOUND || hr < 0 || adapter.is_null() {
                break;
            }
            // SAFETY: `adapter` is a live IDXGIAdapter1; `desc` is initialized by GetDesc1.
            unsafe {
                let get_desc1: unsafe extern "system" fn(*mut c_void, *mut AdapterDesc1) -> i32 =
                    std::mem::transmute(vtable_slot(adapter, SLOT_GET_DESC1));
                let mut desc: AdapterDesc1 = std::mem::zeroed();
                if get_desc1(adapter, &mut desc) >= 0 {
                    let len = desc.description.iter().position(|&c| c == 0).unwrap_or(128);
                    let luid = (u64::from(desc.adapter_luid_high as u32) << 32)
                        | u64::from(desc.adapter_luid_low);
                    self.adapters.push(AdapterDesc {
                        description: String::from_utf16_lossy(&desc.description[..len]),
                        vendor_id: desc.vendor_id,
                        device_id: desc.device_id,
                        flags: desc.flags,
                        luid,
                        dedicated_video_memory: desc.dedicated_video_memory as u64,
                        shared_system_memory: desc.shared_system_memory as u64,
                    });
                    if let Some(adapter3) = query_interface_adapter3(adapter) {
                        self.adapter3s.push((luid, adapter3));
                    }
                }
                release(adapter);
            }
        }
    }

    fn refresh_and_sample(&mut self) -> (Vec<AdapterDesc>, BTreeMap<u64, DxgiVideoMemoryInfo>) {
        if !self.is_current() {
            self.rebuild();
        }
        let mut mem_by_luid = BTreeMap::new();
        for &(luid, adapter3) in &self.adapter3s {
            // SAFETY: `adapter3` is a live cached `IDXGIAdapter3`.
            if let Some(info) = unsafe { query_adapter3_memory_from_iface(adapter3) } {
                mem_by_luid.insert(luid, info);
            }
        }
        (self.adapters.clone(), mem_by_luid)
    }
}

impl Drop for DxgiCache {
    fn drop(&mut self) {
        self.clear();
    }
}

/// Every adapter DXGI lists, software ones included; empty when DXGI fails.
pub fn dxgi_adapters() -> Vec<AdapterDesc> {
    let mut cache = DxgiCache::new();
    cache.rebuild();
    cache.adapters.clone()
}

// PDH: the `GPU Engine` counter set (obs-rust/obs-studio#1022). The parsing
// and aggregation of the samples is [`crate::pdh::pdh_utilization`].

/// `PDH_FMT_COUNTERVALUE`: a status and a union whose `double` member we read.
#[repr(C)]
struct PdhFmtCounterValue {
    c_status: u32,
    double_value: f64,
}

/// `PDH_FMT_COUNTERVALUE_ITEM_W`.
#[repr(C)]
struct PdhFmtCounterValueItemW {
    name: *const u16,
    value: PdhFmtCounterValue,
}

// `sizeof(PDH_FMT_COUNTERVALUE_ITEM_W)` from pdh.h (24 on both widths: the
// union holds a double, so the value is 8-aligned).
const _: () = assert!(std::mem::size_of::<PdhFmtCounterValueItemW>() == 24);

const PDH_FMT_DOUBLE: u32 = 0x0000_0200;
/// Per-process shares are summed afterwards, so PDH must not cap them.
const PDH_FMT_NOCAP100: u32 = 0x0000_8000;
const PDH_MORE_DATA: u32 = 0x8000_07D2;

/// The rate counter needs two collections this far apart.
const PDH_SAMPLE_INTERVAL: std::time::Duration = std::time::Duration::from_millis(100);

#[link(name = "pdh")]
unsafe extern "system" {
    fn PdhOpenQueryW(data_source: *const u16, user_data: usize, query: *mut isize) -> u32;
    fn PdhAddEnglishCounterW(
        query: isize,
        path: *const u16,
        user_data: usize,
        counter: *mut isize,
    ) -> u32;
    fn PdhCollectQueryData(query: isize) -> u32;
    fn PdhGetFormattedCounterArrayW(
        counter: isize,
        format: u32,
        buffer_size: *mut u32,
        item_count: *mut u32,
        items: *mut PdhFmtCounterValueItemW,
    ) -> u32;
    fn PdhCloseQuery(query: isize) -> u32;
}

/// Closes the query on every return path.
struct Query(isize);

impl Drop for Query {
    fn drop(&mut self) {
        // SAFETY: `self.0` came from a successful PdhOpenQueryW and is closed once.
        unsafe { PdhCloseQuery(self.0) };
    }
}

/// An open `\GPU Engine(*)\Utilization Percentage` query (#1022): opened
/// and given its counter once, then one collection per tick, with the
/// previous tick as the rate counter's baseline.
pub struct EngineQuery {
    query: Query,
    counter: isize,
    primed: bool,
}

impl EngineQuery {
    /// `None` when PDH fails (no GPU, counters disabled).
    pub fn open() -> Option<Self> {
        let mut handle: isize = 0;
        // SAFETY: a null data source (live data) and a valid out-pointer.
        if unsafe { PdhOpenQueryW(std::ptr::null(), 0, &mut handle) } != 0 {
            return None;
        }
        let query = Query(handle);
        let path: Vec<u16> = "\\GPU Engine(*)\\Utilization Percentage\0"
            .encode_utf16()
            .collect();
        let mut counter: isize = 0;
        // SAFETY: a live query, a NUL-terminated wide path and a valid out-pointer.
        if unsafe { PdhAddEnglishCounterW(query.0, path.as_ptr(), 0, &mut counter) } != 0 {
            return None;
        }
        Some(Self {
            query,
            counter,
            primed: false,
        })
    }
}

impl crate::pdh::EngineCounters for EngineQuery {
    fn collect(&mut self) -> Option<Vec<(String, f64)>> {
        // SAFETY: a live query with one counter.
        if unsafe { PdhCollectQueryData(self.query.0) } != 0 {
            return None;
        }
        if !self.primed {
            self.primed = true;
            return Some(Vec::new());
        }
        Some(read_counter(self.counter))
    }
}

/// One sample of `\GPU Engine(*)\Utilization Percentage`: every instance
/// name with its value. Empty when PDH fails (no GPU, counters disabled).
/// Blocks for [`PDH_SAMPLE_INTERVAL`]; the label keeps an [`EngineQuery`]
/// open instead.
pub fn gpu_engine_samples() -> Vec<(String, f64)> {
    use crate::pdh::EngineCounters;
    let Some(mut query) = EngineQuery::open() else {
        return Vec::new();
    };
    if query.collect().is_none() {
        return Vec::new();
    }
    std::thread::sleep(PDH_SAMPLE_INTERVAL);
    query.collect().unwrap_or_default()
}

/// The values of a collected wildcard counter, by instance name. Empty when
/// PDH has none (for example no GPU process yet).
fn read_counter(counter: isize) -> Vec<(String, f64)> {
    let format = PDH_FMT_DOUBLE | PDH_FMT_NOCAP100;
    // Instances come and go between the sizing call and the read, so retry.
    for _ in 0..3 {
        let mut size: u32 = 0;
        let mut count: u32 = 0;
        // SAFETY: a null buffer with size 0 asks PDH for the size needed.
        let status = unsafe {
            PdhGetFormattedCounterArrayW(
                counter,
                format,
                &mut size,
                &mut count,
                std::ptr::null_mut(),
            )
        };
        if status != PDH_MORE_DATA || size == 0 {
            return Vec::new();
        }
        // u64 storage keeps the items 8-aligned; PDH puts the names after them.
        let mut buffer = vec![0u64; (size as usize).div_ceil(8)];
        let items = buffer.as_mut_ptr().cast::<PdhFmtCounterValueItemW>();
        // SAFETY: `buffer` holds at least `size` writable, 8-aligned bytes.
        let status =
            unsafe { PdhGetFormattedCounterArrayW(counter, format, &mut size, &mut count, items) };
        if status == PDH_MORE_DATA {
            continue;
        }
        if status != 0 {
            return Vec::new();
        }
        let mut samples = Vec::with_capacity(count as usize);
        for i in 0..count as usize {
            // SAFETY: PDH wrote `count` items into `buffer`; each name is a
            // NUL-terminated wide string inside `buffer`, alive until it drops.
            unsafe {
                let item = &*items.add(i);
                let status = item.value.c_status;
                if !crate::pdh::is_valid_cstatus(status) || item.name.is_null() {
                    continue;
                }
                let mut len = 0;
                while *item.name.add(len) != 0 {
                    len += 1;
                }
                let name = String::from_utf16_lossy(std::slice::from_raw_parts(item.name, len));
                samples.push((name, item.value.double_value));
            }
        }
        return samples;
    }
    Vec::new()
}

/// Single open `PDH_HQUERY` carrying `\GPU Engine(*)\Utilization Percentage`
/// plus optional `\GPU Adapter Memory(*)\Dedicated Usage` and
/// `\GPU Process Memory(*)\Dedicated Usage` (#6896).
struct MultiPdhQuery {
    query: Query,
    engine_counter: isize,
    adapter_mem_counter: Option<isize>,
    proc_mem_counter: Option<isize>,
    primed: bool,
}

impl MultiPdhQuery {
    fn add_optional(query: isize, path: &str) -> Option<isize> {
        let wide: Vec<u16> = path.encode_utf16().chain(std::iter::once(0)).collect();
        let mut counter: isize = 0;
        // SAFETY: `query` is live, `wide` is NUL-terminated, `counter` is valid.
        if unsafe { PdhAddEnglishCounterW(query, wide.as_ptr(), 0, &mut counter) } == 0 {
            Some(counter)
        } else {
            None
        }
    }

    fn open() -> Option<Self> {
        let mut handle: isize = 0;
        // SAFETY: live-data query with valid out-pointer.
        if unsafe { PdhOpenQueryW(std::ptr::null(), 0, &mut handle) } != 0 {
            return None;
        }
        let query = Query(handle);
        let engine_counter =
            Self::add_optional(query.0, "\\GPU Engine(*)\\Utilization Percentage")?;
        let adapter_mem_counter =
            Self::add_optional(query.0, "\\GPU Adapter Memory(*)\\Dedicated Usage");
        let proc_mem_counter =
            Self::add_optional(query.0, "\\GPU Process Memory(*)\\Dedicated Usage");
        Some(Self {
            query,
            engine_counter,
            adapter_mem_counter,
            proc_mem_counter,
            primed: false,
        })
    }

    fn collect(&mut self) -> Option<PdhMultiSample> {
        // SAFETY: `self.query` is a live PDH query with at least one counter.
        if unsafe { PdhCollectQueryData(self.query.0) } != 0 {
            return None;
        }
        if !self.primed {
            self.primed = true;
            return Some(PdhMultiSample::default());
        }
        let engine_samples = read_counter(self.engine_counter);
        let adapter_memory_samples = self.adapter_mem_counter.map_or_else(Vec::new, read_counter);
        let process_memory_samples = self.proc_mem_counter.map_or_else(Vec::new, read_counter);
        Some(PdhMultiSample {
            engine_samples,
            adapter_memory_samples,
            process_memory_samples,
        })
    }
}

const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;

#[link(name = "kernel32")]
unsafe extern "system" {
    fn OpenProcess(desired_access: u32, inherit_handle: i32, process_id: u32) -> *mut c_void;
    fn QueryFullProcessImageNameW(
        process: *mut c_void,
        flags: u32,
        exe_name: *mut u16,
        size: *mut u32,
    ) -> i32;
    fn CloseHandle(handle: *mut c_void) -> i32;
    fn GetCurrentProcess() -> *mut c_void;
}

/// Resolve a process's executable basename using `PROCESS_QUERY_LIMITED_INFORMATION`.
/// Returns `None` on `ACCESS_DENIED` (elevated/PPL processes) so callers fall back
/// to `"PID <n>"` while still reporting GPU utilization.
fn resolve_process_name(pid: u32) -> Option<String> {
    if pid == 0 {
        return Some("System Idle Process".to_owned());
    }
    // SAFETY: standard Win32 handle open; closed before returning.
    let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    if handle.is_null() {
        return None;
    }
    let mut buf = [0u16; 512];
    let mut len = buf.len() as u32;
    // SAFETY: `handle` is live; `buf` holds `len` writable u16 slots.
    let ok = unsafe { QueryFullProcessImageNameW(handle, 0, buf.as_mut_ptr(), &mut len) };
    // SAFETY: `handle` came from OpenProcess and is closed once.
    unsafe { CloseHandle(handle) };
    if ok == 0 || len == 0 {
        return None;
    }
    let full = String::from_utf16_lossy(&buf[..len as usize]);
    let base = full.rsplit(['\\', '/']).next().unwrap_or(&full);
    (!base.is_empty()).then(|| base.to_owned())
}

// Non-admin `D3DKMTQueryStatistics` fallback (`gdi32.dll`, #6896).

#[repr(C)]
#[derive(Clone, Copy)]
struct WinLuid {
    low_part: u32,
    high_part: i32,
}

impl WinLuid {
    fn from_u64(luid: u64) -> Self {
        Self {
            low_part: luid as u32,
            high_part: (luid >> 32) as u32 as i32,
        }
    }
}

#[repr(C)]
struct D3dkmtOpenAdapterFromLuid {
    adapter_luid: WinLuid,
    h_adapter: u32,
}

#[repr(C)]
struct D3dkmtCloseAdapter {
    h_adapter: u32,
}

#[repr(C)]
struct D3dkmtQueryAdapterInfo {
    h_adapter: u32,
    info_type: i32,
    private_driver_data: *mut c_void,
    private_driver_data_size: u32,
}

#[repr(C)]
struct D3dkmtNodeMetadata {
    node_ordinal_and_adapter_index: u32,
    engine_type: i32,
    friendly_name: [u16; 32],
    flags: u32,
    gpu_mmu_supported: u8,
    io_mmu_supported: u8,
    _pad: [u8; 2],
}

const _: () = assert!(std::mem::size_of::<D3dkmtNodeMetadata>() == 80);

/// Matches WDK `D3DKMT_QUERYSTATISTICS` (`d3dkmthk.h`):
/// `Type`, `AdapterLuid`, `hProcess`, `QueryResult` (776 bytes, align 8),
/// and `QueryNode.NodeId`.
#[repr(C)]
struct D3dkmtQueryStatistics {
    query_type: i32,
    adapter_luid: WinLuid,
    h_process: *mut c_void,
    query_result: [u64; 97],
    query_node_id: u32,
}

#[cfg(target_pointer_width = "64")]
const _: () = assert!(std::mem::size_of::<D3dkmtQueryStatistics>() == 808);

const KMTQAITYPE_NODEMETADATA: i32 = 25;
const D3DKMT_QUERYSTATISTICS_ADAPTER: i32 = 0;
const D3DKMT_QUERYSTATISTICS_NODE: i32 = 5;
const D3DKMT_QUERYSTATISTICS_PROCESS_NODE: i32 = 6;

fn d3dkmt_engine_type(raw: i32) -> D3dkmtEngineType {
    match raw {
        1 => D3dkmtEngineType::ThreeD,
        2 => D3dkmtEngineType::VideoDecode,
        3 => D3dkmtEngineType::VideoEncode,
        4 => D3dkmtEngineType::VideoProcessing,
        6 => D3dkmtEngineType::Copy,
        _ => D3dkmtEngineType::Other,
    }
}

struct D3dkmtReader {
    gdi32: Library,
    started_at: Instant,
}

impl D3dkmtReader {
    fn open() -> Option<Self> {
        // SAFETY: `gdi32.dll` is a core Windows system DLL always present on Windows.
        let gdi32 = unsafe { Library::new("gdi32.dll") }.ok()?;
        Some(Self {
            gdi32,
            started_at: Instant::now(),
        })
    }

    fn collect(&self, luids: &[u64]) -> Option<(u64, Vec<D3dkmtAdapterSample>)> {
        type OpenFromLuid = unsafe extern "system" fn(*mut D3dkmtOpenAdapterFromLuid) -> i32;
        type CloseAdapter = unsafe extern "system" fn(*const D3dkmtCloseAdapter) -> i32;
        type QueryAdapterInfo = unsafe extern "system" fn(*const D3dkmtQueryAdapterInfo) -> i32;
        type QueryStats = unsafe extern "system" fn(*mut D3dkmtQueryStatistics) -> i32;

        // SAFETY: symbols are loaded from `gdi32.dll` with their documented WDK signatures;
        // `self.gdi32` outlives all symbol uses in this method.
        unsafe {
            let open_adapter = *self
                .gdi32
                .get::<OpenFromLuid>(b"D3DKMTOpenAdapterFromLuid\0")
                .ok()?;
            let close_adapter = *self
                .gdi32
                .get::<CloseAdapter>(b"D3DKMTCloseAdapter\0")
                .ok()?;
            let query_adapter_info = *self
                .gdi32
                .get::<QueryAdapterInfo>(b"D3DKMTQueryAdapterInfo\0")
                .ok()?;
            let query_stats = *self
                .gdi32
                .get::<QueryStats>(b"D3DKMTQueryStatistics\0")
                .ok()?;

            let cur_proc = GetCurrentProcess();
            let mut out = Vec::with_capacity(luids.len());
            for &luid in luids {
                let win_luid = WinLuid::from_u64(luid);
                let mut adapter_q: D3dkmtQueryStatistics = std::mem::zeroed();
                adapter_q.query_type = D3DKMT_QUERYSTATISTICS_ADAPTER;
                adapter_q.adapter_luid = win_luid;
                if query_stats(&mut adapter_q) < 0 {
                    continue;
                }
                let node_count = ((adapter_q.query_result[0] >> 32) as u32).min(64);
                let mut open_arg = D3dkmtOpenAdapterFromLuid {
                    adapter_luid: win_luid,
                    h_adapter: 0,
                };
                let has_handle = open_adapter(&mut open_arg) >= 0 && open_arg.h_adapter != 0;

                let mut nodes = Vec::with_capacity(node_count as usize);
                for ordinal in 0..node_count {
                    let mut engine_type = D3dkmtEngineType::Other;
                    if has_handle {
                        let mut meta: D3dkmtNodeMetadata = std::mem::zeroed();
                        meta.node_ordinal_and_adapter_index = ordinal;
                        let info = D3dkmtQueryAdapterInfo {
                            h_adapter: open_arg.h_adapter,
                            info_type: KMTQAITYPE_NODEMETADATA,
                            private_driver_data: (&raw mut meta).cast(),
                            private_driver_data_size: std::mem::size_of::<D3dkmtNodeMetadata>()
                                as u32,
                        };
                        if query_adapter_info(&info) >= 0 {
                            engine_type = d3dkmt_engine_type(meta.engine_type);
                        }
                    }

                    let mut node_q: D3dkmtQueryStatistics = std::mem::zeroed();
                    node_q.query_type = D3DKMT_QUERYSTATISTICS_NODE;
                    node_q.adapter_luid = win_luid;
                    node_q.query_node_id = ordinal;
                    if query_stats(&mut node_q) < 0 {
                        continue;
                    }
                    let global_running = (node_q.query_result[0] as i64).max(0) as u64;

                    let mut proc_q: D3dkmtQueryStatistics = std::mem::zeroed();
                    proc_q.query_type = D3DKMT_QUERYSTATISTICS_PROCESS_NODE;
                    proc_q.adapter_luid = win_luid;
                    proc_q.h_process = cur_proc;
                    proc_q.query_node_id = ordinal;
                    let self_running = if query_stats(&mut proc_q) >= 0 {
                        (proc_q.query_result[0] as i64).max(0) as u64
                    } else {
                        0
                    };

                    nodes.push(D3dkmtNodeSample {
                        node_ordinal: ordinal,
                        engine_type,
                        global_running_time_100ns: global_running,
                        self_running_time_100ns: self_running,
                    });
                }

                if has_handle {
                    let close_arg = D3dkmtCloseAdapter {
                        h_adapter: open_arg.h_adapter,
                    };
                    close_adapter(&close_arg);
                }

                if !nodes.is_empty() {
                    out.push(D3dkmtAdapterSample { luid, nodes });
                }
            }
            let ts_100ns = (self.started_at.elapsed().as_nanos() / 100) as u64;
            Some((ts_100ns, out))
        }
    }
}

struct RealWindowsProbe {
    dxgi: DxgiCache,
    pdh: Option<MultiPdhQuery>,
    pdh_failed: bool,
    d3dkmt: Option<D3dkmtReader>,
    mem_cache: BTreeMap<u64, DxgiVideoMemoryInfo>,
    pid_names: BTreeMap<u32, Option<String>>,
}

impl RealWindowsProbe {
    fn new() -> Self {
        Self {
            dxgi: DxgiCache::new(),
            pdh: None,
            pdh_failed: false,
            d3dkmt: None,
            mem_cache: BTreeMap::new(),
            pid_names: BTreeMap::new(),
        }
    }
}

impl WindowsPlatformProbe for RealWindowsProbe {
    fn enumerate_dxgi(&mut self) -> Vec<AdapterDesc> {
        let (adapters, mem) = self.dxgi.refresh_and_sample();
        self.mem_cache = mem;
        adapters
    }

    fn query_video_memory_info(&mut self, luid: u64) -> Option<DxgiVideoMemoryInfo> {
        self.mem_cache.get(&luid).copied()
    }

    fn collect_pdh(&mut self) -> Option<PdhMultiSample> {
        if self.pdh_failed {
            return None;
        }
        if self.pdh.is_none() {
            self.pdh = MultiPdhQuery::open();
            if self.pdh.is_none() {
                self.pdh_failed = true;
                return None;
            }
        }
        let sample = self.pdh.as_mut()?.collect();
        if sample.is_none() {
            self.pdh = None;
            self.pdh_failed = true;
        }
        sample
    }

    fn collect_d3dkmt(&mut self, luids: &[u64]) -> Option<(u64, Vec<D3dkmtAdapterSample>)> {
        if self.d3dkmt.is_none() {
            self.d3dkmt = D3dkmtReader::open();
        }
        self.d3dkmt.as_ref()?.collect(luids)
    }

    fn self_pid(&self) -> u32 {
        std::process::id()
    }

    fn process_name(&mut self, pid: u32) -> Option<String> {
        if self.pid_names.len() > 256 {
            self.pid_names.clear();
        }
        self.pid_names
            .entry(pid)
            .or_insert_with(|| resolve_process_name(pid))
            .clone()
    }
}

/// Host Windows [`GpuTelemetryBackend`] using DXGI + single-query PDH +
/// automatic `D3DKMTQueryStatistics` fallback (#6896).
pub(super) fn telemetry_backend() -> Box<dyn GpuTelemetryBackend> {
    Box::new(WindowsTelemetryBackend::new(RealWindowsProbe::new()))
}
