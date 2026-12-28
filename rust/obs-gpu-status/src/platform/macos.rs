//! macOS render GPU (obs-rust/obs-studio#1020): the registry ID of the
//! default Metal device (`MTLCreateSystemDefaultDevice`, then `-registryID`)
//! and the registry IDs of the `IOAccelerator` services; and the render
//! GPU's `PerformanceStatistics` for the `GPU: x%` label (#1026). Metal,
//! IOKit, CoreFoundation and the Objective-C runtime are opened once via
//! `OnceLock` through `libloading` (#7445), so the crate adds no framework to
//! the link and performs zero per-tick `dlopen`/`dlsym`/`CFString` churn.

use std::collections::BTreeMap;
use std::ffi::{CStr, c_char, c_void};
use std::sync::OnceLock;
use std::time::Instant;

use libloading::Library;

use crate::GpuDevice;
use crate::backend::GpuTelemetryBackend;
use crate::iokit::{
    IokitAcceleratorInfo, IokitAppUsageEntry, MacosPlatformProbe, MacosTelemetryBackend,
};

const METAL: &str = "/System/Library/Frameworks/Metal.framework/Metal";
const IOKIT: &str = "/System/Library/Frameworks/IOKit.framework/IOKit";
const CORE_FOUNDATION: &str = "/System/Library/Frameworks/CoreFoundation.framework/CoreFoundation";
const OBJC: &str = "/usr/lib/libobjc.A.dylib";

/// `kIOMainPortDefault` (formerly `kIOMasterPortDefault`).
const IO_MAIN_PORT_DEFAULT: u32 = 0;
/// `kCFStringEncodingUTF8`.
const CF_STRING_ENCODING_UTF8: u32 = 0x0800_0100;
/// `kCFNumberSInt64Type`.
const CF_NUMBER_SINT64: isize = 4;

type CreateDeviceFn = unsafe extern "C" fn() -> *mut c_void;
type RegisterSelFn = unsafe extern "C" fn(*const c_char) -> *mut c_void;
type SendU64Fn = unsafe extern "C" fn(*mut c_void, *mut c_void) -> u64;
type SendUsizeFn = unsafe extern "C" fn(*mut c_void, *mut c_void) -> usize;
type SendBoolFn = unsafe extern "C" fn(*mut c_void, *mut c_void) -> bool;
type SendPtrFn = unsafe extern "C" fn(*mut c_void, *mut c_void) -> *mut c_void;
type SendCStrFn = unsafe extern "C" fn(*mut c_void, *mut c_void) -> *const c_char;

type MatchingFn = unsafe extern "C" fn(*const c_char) -> *mut c_void;
type GetServicesFn = unsafe extern "C" fn(u32, *mut c_void, *mut u32) -> i32;
type NextFn = unsafe extern "C" fn(u32) -> u32;
type EntryIdFn = unsafe extern "C" fn(u32, *mut u64) -> i32;
type IoReleaseFn = unsafe extern "C" fn(u32) -> i32;
type IdMatchingFn = unsafe extern "C" fn(u64) -> *mut c_void;
type GetServiceFn = unsafe extern "C" fn(u32, *mut c_void) -> u32;
type CreatePropertyFn =
    unsafe extern "C" fn(u32, *const c_void, *const c_void, u32) -> *const c_void;
type GetChildIterFn = unsafe extern "C" fn(u32, *const c_char, *mut u32) -> i32;

type CfCreateStringFn = unsafe extern "C" fn(*const c_void, *const c_char, u32) -> *const c_void;
type CfReleaseFn = unsafe extern "C" fn(*const c_void);
type CfTypeOfFn = unsafe extern "C" fn(*const c_void) -> usize;
type CfTypeIdFn = unsafe extern "C" fn() -> usize;
type CfCountFn = unsafe extern "C" fn(*const c_void) -> isize;
type CfKeysAndValuesFn =
    unsafe extern "C" fn(*const c_void, *mut *const c_void, *mut *const c_void);
type CfGetCStringFn = unsafe extern "C" fn(*const c_void, *mut c_char, isize, u32) -> u8;
type CfNumberValueFn = unsafe extern "C" fn(*const c_void, isize, *mut c_void) -> u8;
type CfArrayValueAtFn = unsafe extern "C" fn(*const c_void, isize) -> *const c_void;
type CfDictGetValueFn = unsafe extern "C" fn(*const c_void, *const c_void) -> *const c_void;

/// Process-lifetime immutable pointer (constant `CFStringRef`, ObjC selector,
/// or retained thread-safe default `MTLDevice` singleton).
#[derive(Clone, Copy)]
struct SyncConstPtr(*const c_void);
// SAFETY: stored pointers are immutable process-lifetime CFString constants,
// ObjC selectors, or Apple's thread-safe `id<MTLDevice>` singleton.
unsafe impl Send for SyncConstPtr {}
// SAFETY: see `Send` above.
unsafe impl Sync for SyncConstPtr {}

#[derive(Clone, Copy)]
struct SyncMutPtr(*mut c_void);
// SAFETY: stored pointers are ObjC selectors or the thread-safe default `MTLDevice`.
unsafe impl Send for SyncMutPtr {}
// SAFETY: see `Send` above.
unsafe impl Sync for SyncMutPtr {}

struct MetalStaticDevice {
    _metal: Library,
    _objc: Library,
    device: SyncMutPtr,
    send_usize: SendUsizeFn,
    sel_current_allocated_size: SyncMutPtr,
    registry_id: u64,
    name: String,
    has_unified_memory: bool,
    is_low_power: bool,
    recommended_max_working_set: u64,
}

impl MetalStaticDevice {
    fn load() -> Option<Self> {
        // SAFETY: system frameworks loaded once and kept alive in a `'static` OnceLock.
        let metal = unsafe { Library::new(METAL) }.ok()?;
        // SAFETY: libobjc is loaded once and kept alive in a `'static` OnceLock.
        let objc = unsafe { Library::new(OBJC) }.ok()?;
        // SAFETY: symbols resolved with their documented C/ObjC ABI signatures.
        unsafe {
            let create = *metal
                .get::<CreateDeviceFn>(b"MTLCreateSystemDefaultDevice\0")
                .ok()?;
            let sel = *objc.get::<RegisterSelFn>(b"sel_registerName\0").ok()?;
            let msg_send = *objc.get::<*mut c_void>(b"objc_msgSend\0").ok()?;
            let device = create();
            if device.is_null() {
                return None;
            }
            let send_u64 = std::mem::transmute::<*mut c_void, SendU64Fn>(msg_send);
            let send_usize = std::mem::transmute::<*mut c_void, SendUsizeFn>(msg_send);
            let send_bool = std::mem::transmute::<*mut c_void, SendBoolFn>(msg_send);
            let send_ptr = std::mem::transmute::<*mut c_void, SendPtrFn>(msg_send);
            let send_cstr = std::mem::transmute::<*mut c_void, SendCStrFn>(msg_send);

            let registry_id = send_u64(device, sel(c"registryID".as_ptr()));
            let recommended_max_working_set =
                send_u64(device, sel(c"recommendedMaxWorkingSetSize".as_ptr()));
            let has_unified_memory = send_bool(device, sel(c"hasUnifiedMemory".as_ptr()));
            let is_low_power = send_bool(device, sel(c"isLowPower".as_ptr()));
            let sel_current_allocated_size = sel(c"currentAllocatedSize".as_ptr());

            let ns_name = send_ptr(device, sel(c"name".as_ptr()));
            let name = if ns_name.is_null() {
                String::new()
            } else {
                let utf8 = send_cstr(ns_name, sel(c"UTF8String".as_ptr()));
                if utf8.is_null() {
                    String::new()
                } else {
                    CStr::from_ptr(utf8).to_string_lossy().into_owned()
                }
            };

            Some(Self {
                _metal: metal,
                _objc: objc,
                device: SyncMutPtr(device),
                send_usize,
                sel_current_allocated_size: SyncMutPtr(sel_current_allocated_size),
                registry_id,
                name,
                has_unified_memory,
                is_low_power,
                recommended_max_working_set,
            })
        }
    }

    fn current_allocated_size(&self) -> u64 {
        // SAFETY: `self.device` is retained for process lifetime; `send_usize`
        // matches `-[MTLDevice currentAllocatedSize]` (`NSUInteger`).
        unsafe { (self.send_usize)(self.device.0, self.sel_current_allocated_size.0) as u64 }
    }
}

struct IokitCfSymbols {
    _iokit: Library,
    _cf: Library,
    io_service_matching: MatchingFn,
    io_service_get_matching_services: GetServicesFn,
    io_iterator_next: NextFn,
    io_registry_entry_get_id: EntryIdFn,
    io_object_release: IoReleaseFn,
    io_registry_entry_id_matching: IdMatchingFn,
    io_service_get_matching_service: GetServiceFn,
    io_registry_entry_create_cf_property: CreatePropertyFn,
    io_registry_entry_get_child_iterator: GetChildIterFn,
    cf_release: CfReleaseFn,
    cf_get_type_id: CfTypeOfFn,
    cf_dict_get_count: CfCountFn,
    cf_dict_get_keys_and_values: CfKeysAndValuesFn,
    cf_string_get_cstring: CfGetCStringFn,
    cf_number_get_value: CfNumberValueFn,
    cf_array_get_count: CfCountFn,
    cf_array_get_value_at_index: CfArrayValueAtFn,
    cf_dict_get_value: CfDictGetValueFn,
    dict_type_id: usize,
    string_type_id: usize,
    number_type_id: usize,
    array_type_id: usize,
    key_performance_statistics: SyncConstPtr,
    key_model: SyncConstPtr,
    key_io_class: SyncConstPtr,
    key_io_user_client_creator: SyncConstPtr,
    key_app_usage: SyncConstPtr,
    key_accumulated_gpu_time: SyncConstPtr,
}

impl IokitCfSymbols {
    fn load() -> Option<Self> {
        // SAFETY: system frameworks loaded once and kept alive in a `'static` OnceLock.
        let iokit = unsafe { Library::new(IOKIT) }.ok()?;
        // SAFETY: CoreFoundation loaded once and kept alive in a `'static` OnceLock.
        let cf = unsafe { Library::new(CORE_FOUNDATION) }.ok()?;
        // SAFETY: all symbols resolved once with documented IOKit/CF signatures;
        // constant `CFStringRef` keys live for process lifetime inside the OnceLock.
        unsafe {
            let create_string = *cf
                .get::<CfCreateStringFn>(b"CFStringCreateWithCString\0")
                .ok()?;
            let make_key = |cstr: &CStr| -> Option<SyncConstPtr> {
                let p = create_string(std::ptr::null(), cstr.as_ptr(), CF_STRING_ENCODING_UTF8);
                (!p.is_null()).then_some(SyncConstPtr(p))
            };
            let dict_type = *cf.get::<CfTypeIdFn>(b"CFDictionaryGetTypeID\0").ok()?;
            let string_type = *cf.get::<CfTypeIdFn>(b"CFStringGetTypeID\0").ok()?;
            let number_type = *cf.get::<CfTypeIdFn>(b"CFNumberGetTypeID\0").ok()?;
            let array_type = *cf.get::<CfTypeIdFn>(b"CFArrayGetTypeID\0").ok()?;
            Some(Self {
                io_service_matching: *iokit.get::<MatchingFn>(b"IOServiceMatching\0").ok()?,
                io_service_get_matching_services: *iokit
                    .get::<GetServicesFn>(b"IOServiceGetMatchingServices\0")
                    .ok()?,
                io_iterator_next: *iokit.get::<NextFn>(b"IOIteratorNext\0").ok()?,
                io_registry_entry_get_id: *iokit
                    .get::<EntryIdFn>(b"IORegistryEntryGetRegistryEntryID\0")
                    .ok()?,
                io_object_release: *iokit.get::<IoReleaseFn>(b"IOObjectRelease\0").ok()?,
                io_registry_entry_id_matching: *iokit
                    .get::<IdMatchingFn>(b"IORegistryEntryIDMatching\0")
                    .ok()?,
                io_service_get_matching_service: *iokit
                    .get::<GetServiceFn>(b"IOServiceGetMatchingService\0")
                    .ok()?,
                io_registry_entry_create_cf_property: *iokit
                    .get::<CreatePropertyFn>(b"IORegistryEntryCreateCFProperty\0")
                    .ok()?,
                io_registry_entry_get_child_iterator: *iokit
                    .get::<GetChildIterFn>(b"IORegistryEntryGetChildIterator\0")
                    .ok()?,
                cf_release: *cf.get::<CfReleaseFn>(b"CFRelease\0").ok()?,
                cf_get_type_id: *cf.get::<CfTypeOfFn>(b"CFGetTypeID\0").ok()?,
                cf_dict_get_count: *cf.get::<CfCountFn>(b"CFDictionaryGetCount\0").ok()?,
                cf_dict_get_keys_and_values: *cf
                    .get::<CfKeysAndValuesFn>(b"CFDictionaryGetKeysAndValues\0")
                    .ok()?,
                cf_string_get_cstring: *cf.get::<CfGetCStringFn>(b"CFStringGetCString\0").ok()?,
                cf_number_get_value: *cf.get::<CfNumberValueFn>(b"CFNumberGetValue\0").ok()?,
                cf_array_get_count: *cf.get::<CfCountFn>(b"CFArrayGetCount\0").ok()?,
                cf_array_get_value_at_index: *cf
                    .get::<CfArrayValueAtFn>(b"CFArrayGetValueAtIndex\0")
                    .ok()?,
                cf_dict_get_value: *cf.get::<CfDictGetValueFn>(b"CFDictionaryGetValue\0").ok()?,
                dict_type_id: dict_type(),
                string_type_id: string_type(),
                number_type_id: number_type(),
                array_type_id: array_type(),
                key_performance_statistics: make_key(c"PerformanceStatistics")?,
                key_model: make_key(c"model")?,
                key_io_class: make_key(c"IOClass")?,
                key_io_user_client_creator: make_key(c"IOUserClientCreator")?,
                key_app_usage: make_key(c"AppUsage")?,
                key_accumulated_gpu_time: make_key(c"accumulatedGPUTime")?,
                _iokit: iokit,
                _cf: cf,
            })
        }
    }

    /// Read a CFString property from `entry` using a pre-allocated constant key.
    ///
    /// # Safety
    /// `entry` must be a valid `io_registry_entry_t`.
    unsafe fn read_cf_string_property(&self, entry: u32, key: SyncConstPtr) -> Option<String> {
        // SAFETY: `self` holds valid cached symbols and a valid CFString key.
        unsafe {
            let prop =
                (self.io_registry_entry_create_cf_property)(entry, key.0, std::ptr::null(), 0);
            if prop.is_null() {
                return None;
            }
            let mut result = None;
            if (self.cf_get_type_id)(prop) == self.string_type_id {
                let mut buf = [0 as c_char; 256];
                if (self.cf_string_get_cstring)(
                    prop,
                    buf.as_mut_ptr(),
                    buf.len() as isize,
                    CF_STRING_ENCODING_UTF8,
                ) != 0
                {
                    result = Some(CStr::from_ptr(buf.as_ptr()).to_string_lossy().into_owned());
                }
            }
            (self.cf_release)(prop);
            result
        }
    }

    /// Look up an `io_service_t` by its registry ID; caller must release with `io_object_release`.
    fn lookup_service(&self, registry_id: u64) -> u32 {
        // SAFETY: `IORegistryEntryIDMatching` + `IOServiceGetMatchingService` consumes `dict`.
        unsafe {
            let dict = (self.io_registry_entry_id_matching)(registry_id);
            if dict.is_null() {
                return 0;
            }
            (self.io_service_get_matching_service)(IO_MAIN_PORT_DEFAULT, dict)
        }
    }
}

fn metal_device() -> Option<&'static MetalStaticDevice> {
    static METAL_DEV: OnceLock<Option<MetalStaticDevice>> = OnceLock::new();
    METAL_DEV.get_or_init(MetalStaticDevice::load).as_ref()
}

fn iokit_symbols() -> Option<&'static IokitCfSymbols> {
    static SYMS: OnceLock<Option<IokitCfSymbols>> = OnceLock::new();
    SYMS.get_or_init(IokitCfSymbols::load).as_ref()
}

/// The registry ID of the GPU that `MTLCreateSystemDefaultDevice()` returns,
/// the device libobs-metal renders on.
pub(super) fn default_metal_registry_id() -> Option<u64> {
    metal_device().map(|m| m.registry_id)
}

/// The registry entry IDs of all `IOAccelerator` services (one per GPU).
/// An error gives an empty list.
pub(super) fn accelerator_registry_ids() -> Vec<u64> {
    let mut ids = Vec::new();
    let Some(syms) = iokit_symbols() else {
        return ids;
    };
    // SAFETY: cached IOKit symbols; each returned service and iterator is released once.
    unsafe {
        let dict = (syms.io_service_matching)(c"IOAccelerator".as_ptr());
        if dict.is_null() {
            return ids;
        }
        let mut iter = 0u32;
        if (syms.io_service_get_matching_services)(IO_MAIN_PORT_DEFAULT, dict, &mut iter) != 0 {
            return ids;
        }
        loop {
            let service = (syms.io_iterator_next)(iter);
            if service == 0 {
                break;
            }
            let mut id = 0u64;
            if (syms.io_registry_entry_get_id)(service, &mut id) == 0 {
                ids.push(id);
            }
            (syms.io_object_release)(service);
        }
        (syms.io_object_release)(iter);
    }
    ids
}

/// The number entries of the `PerformanceStatistics` dictionary of the
/// `IOAccelerator` service with registry entry ID `registry_id` (#1026).
pub(super) fn accelerator_statistics(registry_id: u64) -> Vec<(String, i64)> {
    let mut stats = Vec::new();
    let Some(syms) = iokit_symbols() else {
        return stats;
    };
    let service = syms.lookup_service(registry_id);
    if service == 0 {
        return stats;
    }
    // SAFETY: `service` and `property` are released before return; borrowed keys
    // and values are read only while `property` is alive.
    unsafe {
        let property = (syms.io_registry_entry_create_cf_property)(
            service,
            syms.key_performance_statistics.0,
            std::ptr::null(),
            0,
        );
        (syms.io_object_release)(service);
        if property.is_null() {
            return stats;
        }
        if (syms.cf_get_type_id)(property) == syms.dict_type_id {
            let n = usize::try_from((syms.cf_dict_get_count)(property)).unwrap_or(0);
            let mut keys = vec![std::ptr::null(); n];
            let mut values = vec![std::ptr::null(); n];
            (syms.cf_dict_get_keys_and_values)(property, keys.as_mut_ptr(), values.as_mut_ptr());
            for (&k, &v) in keys.iter().zip(&values) {
                if k.is_null()
                    || v.is_null()
                    || (syms.cf_get_type_id)(k) != syms.string_type_id
                    || (syms.cf_get_type_id)(v) != syms.number_type_id
                {
                    continue;
                }
                let mut name = [0 as c_char; 128];
                if (syms.cf_string_get_cstring)(
                    k,
                    name.as_mut_ptr(),
                    name.len() as isize,
                    CF_STRING_ENCODING_UTF8,
                ) == 0
                {
                    continue;
                }
                let mut value = 0i64;
                if (syms.cf_number_get_value)(v, CF_NUMBER_SINT64, (&raw mut value).cast()) == 0 {
                    continue;
                }
                let name = CStr::from_ptr(name.as_ptr());
                stats.push((name.to_string_lossy().into_owned(), value));
            }
        }
        (syms.cf_release)(property);
    }
    stats
}

/// Walk child `IOUserClient` entries under `registry_id` to extract
/// `IOUserClientCreator` and `AppUsage[].accumulatedGPUTime` (non-root, #6899).
fn read_accelerator_app_usage(registry_id: u64) -> Option<Vec<IokitAppUsageEntry>> {
    let syms = iokit_symbols()?;
    let service = syms.lookup_service(registry_id);
    if service == 0 {
        return None;
    }
    // SAFETY: cached IOKit/CF symbols; all handles and created CF objects are released.
    unsafe {
        let mut iter = 0u32;
        if (syms.io_registry_entry_get_child_iterator)(service, c"IOService".as_ptr(), &mut iter)
            != 0
        {
            (syms.io_object_release)(service);
            return None;
        }
        let mut entries = Vec::new();
        let mut saw_any_client = false;
        loop {
            let child = (syms.io_iterator_next)(iter);
            if child == 0 {
                break;
            }
            let mut cid = 0u64;
            if (syms.io_registry_entry_get_id)(child, &mut cid) == 0
                && let Some(creator) =
                    syms.read_cf_string_property(child, syms.key_io_user_client_creator)
            {
                let prop = (syms.io_registry_entry_create_cf_property)(
                    child,
                    syms.key_app_usage.0,
                    std::ptr::null(),
                    0,
                );
                if !prop.is_null() {
                    if (syms.cf_get_type_id)(prop) == syms.array_type_id {
                        saw_any_client = true;
                        let count = (syms.cf_array_get_count)(prop);
                        let mut sum_ns = 0u64;
                        for idx in 0..count {
                            let elem = (syms.cf_array_get_value_at_index)(prop, idx);
                            if elem.is_null() || (syms.cf_get_type_id)(elem) != syms.dict_type_id {
                                continue;
                            }
                            let val =
                                (syms.cf_dict_get_value)(elem, syms.key_accumulated_gpu_time.0);
                            if !val.is_null() && (syms.cf_get_type_id)(val) == syms.number_type_id {
                                let mut raw = 0i64;
                                if (syms.cf_number_get_value)(
                                    val,
                                    CF_NUMBER_SINT64,
                                    (&raw mut raw).cast(),
                                ) != 0
                                    && raw > 0
                                {
                                    sum_ns = sum_ns.saturating_add(raw as u64);
                                }
                            }
                        }
                        entries.push(IokitAppUsageEntry {
                            entry_id: cid,
                            creator,
                            accumulated_gpu_time_ns: sum_ns,
                        });
                    }
                    (syms.cf_release)(prop);
                }
            }
            (syms.io_object_release)(child);
        }
        (syms.io_object_release)(iter);
        (syms.io_object_release)(service);
        saw_any_client.then_some(entries)
    }
}

fn read_accelerator_name_and_class(registry_id: u64) -> (String, String) {
    let Some(syms) = iokit_symbols() else {
        return (String::new(), String::new());
    };
    let service = syms.lookup_service(registry_id);
    if service == 0 {
        return (String::new(), String::new());
    }
    // SAFETY: `service` is a valid `io_service_t` released immediately below.
    unsafe {
        let model = syms
            .read_cf_string_property(service, syms.key_model)
            .unwrap_or_default();
        let io_class = syms
            .read_cf_string_property(service, syms.key_io_class)
            .unwrap_or_default();
        (syms.io_object_release)(service);
        (model, io_class)
    }
}

/// Enumerate every `IOAccelerator` service with its metadata, stats, and
/// matching `MTLDevice` memory pressure info (#6899), reusing cached
/// `(model, io_class)` metadata across 1 Hz ticks (#7445).
fn enumerate_io_accelerators(
    name_cache: &mut BTreeMap<u64, (String, String)>,
) -> Vec<IokitAcceleratorInfo> {
    let ids = accelerator_registry_ids();
    let metal = metal_device();
    let mut out = Vec::with_capacity(ids.len());

    for registry_id in ids {
        let (cached_model, io_class) = name_cache
            .entry(registry_id)
            .or_insert_with(|| read_accelerator_name_and_class(registry_id))
            .clone();
        let mut name = cached_model;
        let is_default_metal = metal.is_some_and(|m| m.registry_id == registry_id);
        let (has_unified_memory, is_low_power, current_alloc, max_working_set) = if is_default_metal
        {
            let m = metal.expect("checked is_some");
            if name.is_empty() {
                name = m.name.clone();
            }
            (
                m.has_unified_memory,
                m.is_low_power,
                Some(m.current_allocated_size()),
                Some(m.recommended_max_working_set),
            )
        } else {
            (io_class.starts_with("AGXAccelerator"), false, None, None)
        };
        let stats = accelerator_statistics(registry_id);
        out.push(IokitAcceleratorInfo {
            registry_id,
            name,
            io_class,
            vendor_id: None,
            has_unified_memory,
            is_low_power,
            stats,
            metal_current_allocated_bytes: current_alloc,
            metal_recommended_max_working_set_bytes: max_working_set,
        });
    }
    out
}

pub(super) fn system_devices() -> Vec<GpuDevice> {
    let mut cache = BTreeMap::new();
    crate::iokit::devices_from_iokit(&enumerate_io_accelerators(&mut cache))
}

struct RealMacosProbe {
    started_at: Instant,
    app_usage_available: Option<bool>,
    accelerator_names: BTreeMap<u64, (String, String)>,
}

impl RealMacosProbe {
    fn new() -> Self {
        Self {
            started_at: Instant::now(),
            app_usage_available: None,
            accelerator_names: BTreeMap::new(),
        }
    }
}

impl MacosPlatformProbe for RealMacosProbe {
    fn enumerate_accelerators(&mut self) -> Vec<IokitAcceleratorInfo> {
        enumerate_io_accelerators(&mut self.accelerator_names)
    }

    fn default_metal_registry_id(&self) -> Option<u64> {
        default_metal_registry_id()
    }

    fn read_app_usage(&mut self, registry_id: u64) -> Option<(u64, Vec<IokitAppUsageEntry>)> {
        if self.app_usage_available == Some(false) {
            return None;
        }
        let entries = read_accelerator_app_usage(registry_id);
        if self.app_usage_available.is_none() {
            self.app_usage_available = Some(entries.is_some());
        }
        let ts_ns = self.started_at.elapsed().as_nanos() as u64;
        entries.map(|e| (ts_ns, e))
    }

    fn self_pid(&self) -> u32 {
        std::process::id()
    }
}

/// Host macOS [`GpuTelemetryBackend`] (#6899).
pub(super) fn telemetry_backend() -> Box<dyn GpuTelemetryBackend> {
    Box::new(MacosTelemetryBackend::new(RealMacosProbe::new()))
}
