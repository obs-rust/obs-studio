//! macOS render GPU (obs-rust/obs-studio#1020): the registry ID of the
//! default Metal device (`MTLCreateSystemDefaultDevice`, then `-registryID`)
//! and the registry IDs of the `IOAccelerator` services; and the render
//! GPU's `PerformanceStatistics` for the `GPU: x%` label (#1026). Metal,
//! IOKit, CoreFoundation and the Objective-C runtime are opened at run time
//! through libloading, so the crate adds no framework to the link. The choice between the two sources
//! is [`crate::render_adapter_from_registry`].

use std::collections::BTreeMap;
use std::ffi::{CStr, c_char, c_void};
use std::time::Instant;

use libloading::Library;

use crate::GpuDevice;
use crate::backend::GpuTelemetryBackend;
use crate::iokit::{
    IokitAcceleratorInfo, IokitAppUsageEntry, MacosPlatformProbe, MacosTelemetryBackend,
};

const METAL: &str = "/System/Library/Frameworks/Metal.framework/Metal";
const IOKIT: &str = "/System/Library/Frameworks/IOKit.framework/IOKit";
const OBJC: &str = "/usr/lib/libobjc.A.dylib";

/// `kIOMainPortDefault` (formerly `kIOMasterPortDefault`).
const IO_MAIN_PORT_DEFAULT: u32 = 0;

fn open(path: &str) -> Option<Library> {
    // SAFETY: system frameworks and the Objective-C runtime, which every
    // Cocoa process (OBS included) has loaded already.
    unsafe { Library::new(path) }.ok()
}

/// The registry ID of the GPU that `MTLCreateSystemDefaultDevice()` returns,
/// the device libobs-metal renders on.
pub(super) fn default_metal_registry_id() -> Option<u64> {
    type CreateDevice = unsafe extern "C" fn() -> *mut c_void;
    type RegisterSel = unsafe extern "C" fn(*const c_char) -> *mut c_void;
    type SendU64 = unsafe extern "C" fn(*mut c_void, *mut c_void) -> u64;
    type SendVoid = unsafe extern "C" fn(*mut c_void, *mut c_void);

    let metal = open(METAL)?;
    let objc = open(OBJC)?;
    // SAFETY: the symbols are read with their documented C types; the
    // libraries stay loaded until the end of this function.
    unsafe {
        let create = *metal
            .get::<CreateDevice>(b"MTLCreateSystemDefaultDevice\0")
            .ok()?;
        let sel = *objc.get::<RegisterSel>(b"sel_registerName\0").ok()?;
        let msg_send = *objc.get::<*mut c_void>(b"objc_msgSend\0").ok()?;
        let device = create();
        if device.is_null() {
            return None;
        }
        // objc_msgSend is called through a cast to each method's exact type,
        // as the arm64 ABI requires.
        let registry_id = std::mem::transmute::<*mut c_void, SendU64>(msg_send);
        let release = std::mem::transmute::<*mut c_void, SendVoid>(msg_send);
        // `-[MTLDevice registryID]` returns `uint64_t`. The device came from a
        // Create function, so this code owns it and releases it.
        let id = registry_id(device, sel(c"registryID".as_ptr()));
        release(device, sel(c"release".as_ptr()));
        Some(id)
    }
}

/// The registry entry IDs of all `IOAccelerator` services (one per GPU).
/// An error gives an empty list.
pub(super) fn accelerator_registry_ids() -> Vec<u64> {
    type Matching = unsafe extern "C" fn(*const c_char) -> *mut c_void;
    type GetServices = unsafe extern "C" fn(u32, *mut c_void, *mut u32) -> i32;
    type Next = unsafe extern "C" fn(u32) -> u32;
    type EntryId = unsafe extern "C" fn(u32, *mut u64) -> i32;
    type Release = unsafe extern "C" fn(u32) -> i32;

    let mut ids = Vec::new();
    let Some(iokit) = open(IOKIT) else {
        return ids;
    };
    // SAFETY: the symbols are read with their documented C types; `iokit`
    // stays loaded until the end of this function. Each io_object_t from the
    // iterator is released once, then the iterator.
    unsafe {
        let (Ok(matching), Ok(get_services), Ok(next), Ok(entry_id), Ok(release)) = (
            iokit.get::<Matching>(b"IOServiceMatching\0"),
            iokit.get::<GetServices>(b"IOServiceGetMatchingServices\0"),
            iokit.get::<Next>(b"IOIteratorNext\0"),
            iokit.get::<EntryId>(b"IORegistryEntryGetRegistryEntryID\0"),
            iokit.get::<Release>(b"IOObjectRelease\0"),
        ) else {
            return ids;
        };
        let dict = matching(c"IOAccelerator".as_ptr());
        if dict.is_null() {
            return ids;
        }
        let mut iter = 0u32;
        // IOServiceGetMatchingServices consumes `dict`, also on failure.
        if get_services(IO_MAIN_PORT_DEFAULT, dict, &mut iter) != 0 {
            return ids;
        }
        loop {
            let service = next(iter);
            if service == 0 {
                break;
            }
            let mut id = 0u64;
            if entry_id(service, &mut id) == 0 {
                ids.push(id);
            }
            release(service);
        }
        release(iter);
    }
    ids
}

const CORE_FOUNDATION: &str = "/System/Library/Frameworks/CoreFoundation.framework/CoreFoundation";

/// `kCFStringEncodingUTF8`.
const CF_STRING_ENCODING_UTF8: u32 = 0x0800_0100;
/// `kCFNumberSInt64Type`.
const CF_NUMBER_SINT64: isize = 4;

/// The number entries of the `PerformanceStatistics` dictionary of the
/// `IOAccelerator` service with registry entry ID `registry_id`
/// (obs-rust/obs-studio#1026), for [`crate::iokit::device_utilization`].
/// Entries that are not numbers are left out; an error gives an empty list.
#[expect(
    clippy::too_many_lines,
    reason = "FFI table: one block per CoreFoundation call, in order"
)]
pub(super) fn accelerator_statistics(registry_id: u64) -> Vec<(String, i64)> {
    type IdMatching = unsafe extern "C" fn(u64) -> *mut c_void;
    type GetService = unsafe extern "C" fn(u32, *mut c_void) -> u32;
    type CreateProperty =
        unsafe extern "C" fn(u32, *const c_void, *const c_void, u32) -> *const c_void;
    type Release = unsafe extern "C" fn(u32) -> i32;
    type CreateString = unsafe extern "C" fn(*const c_void, *const c_char, u32) -> *const c_void;
    type CfRelease = unsafe extern "C" fn(*const c_void);
    type TypeOf = unsafe extern "C" fn(*const c_void) -> usize;
    type TypeId = unsafe extern "C" fn() -> usize;
    type Count = unsafe extern "C" fn(*const c_void) -> isize;
    type KeysAndValues =
        unsafe extern "C" fn(*const c_void, *mut *const c_void, *mut *const c_void);
    type GetCString = unsafe extern "C" fn(*const c_void, *mut c_char, isize, u32) -> u8;
    type NumberValue = unsafe extern "C" fn(*const c_void, isize, *mut c_void) -> u8;

    let mut stats = Vec::new();
    let (Some(iokit), Some(cf)) = (open(IOKIT), open(CORE_FOUNDATION)) else {
        return stats;
    };
    // SAFETY: the symbols are read with their documented C types; both
    // libraries stay loaded until the end of this function. The service is
    // released once, the key string and the copied dictionary are
    // CFReleased once; keys and values are borrowed from the dictionary and
    // read only while it is alive.
    unsafe {
        let (
            Ok(id_matching),
            Ok(get_service),
            Ok(create_property),
            Ok(release),
            Ok(create_string),
            Ok(cf_release),
            Ok(type_of),
            Ok(dictionary_type),
            Ok(string_type),
            Ok(number_type),
            Ok(count),
            Ok(keys_and_values),
            Ok(get_cstring),
            Ok(number_value),
        ) = (
            iokit.get::<IdMatching>(b"IORegistryEntryIDMatching\0"),
            iokit.get::<GetService>(b"IOServiceGetMatchingService\0"),
            iokit.get::<CreateProperty>(b"IORegistryEntryCreateCFProperty\0"),
            iokit.get::<Release>(b"IOObjectRelease\0"),
            cf.get::<CreateString>(b"CFStringCreateWithCString\0"),
            cf.get::<CfRelease>(b"CFRelease\0"),
            cf.get::<TypeOf>(b"CFGetTypeID\0"),
            cf.get::<TypeId>(b"CFDictionaryGetTypeID\0"),
            cf.get::<TypeId>(b"CFStringGetTypeID\0"),
            cf.get::<TypeId>(b"CFNumberGetTypeID\0"),
            cf.get::<Count>(b"CFDictionaryGetCount\0"),
            cf.get::<KeysAndValues>(b"CFDictionaryGetKeysAndValues\0"),
            cf.get::<GetCString>(b"CFStringGetCString\0"),
            cf.get::<NumberValue>(b"CFNumberGetValue\0"),
        )
        else {
            return stats;
        };
        let dict = id_matching(registry_id);
        if dict.is_null() {
            return stats;
        }
        // IOServiceGetMatchingService consumes `dict`, also on failure.
        let service = get_service(IO_MAIN_PORT_DEFAULT, dict);
        if service == 0 {
            return stats;
        }
        let key = create_string(
            std::ptr::null(),
            c"PerformanceStatistics".as_ptr(),
            CF_STRING_ENCODING_UTF8,
        );
        let property = if key.is_null() {
            std::ptr::null()
        } else {
            let property = create_property(service, key, std::ptr::null(), 0);
            cf_release(key);
            property
        };
        release(service);
        if property.is_null() {
            return stats;
        }
        if type_of(property) == dictionary_type() {
            let n = usize::try_from(count(property)).unwrap_or(0);
            let mut keys = vec![std::ptr::null(); n];
            let mut values = vec![std::ptr::null(); n];
            keys_and_values(property, keys.as_mut_ptr(), values.as_mut_ptr());
            for (&k, &v) in keys.iter().zip(&values) {
                if k.is_null()
                    || v.is_null()
                    || type_of(k) != string_type()
                    || type_of(v) != number_type()
                {
                    continue;
                }
                let mut name = [0 as c_char; 128];
                if get_cstring(
                    k,
                    name.as_mut_ptr(),
                    name.len() as isize,
                    CF_STRING_ENCODING_UTF8,
                ) == 0
                {
                    continue;
                }
                let mut value = 0i64;
                // Returns false for a value that does not fit an i64
                // exactly (a fraction); leave that entry out.
                if number_value(v, CF_NUMBER_SINT64, (&raw mut value).cast()) == 0 {
                    continue;
                }
                let name = std::ffi::CStr::from_ptr(name.as_ptr());
                stats.push((name.to_string_lossy().into_owned(), value));
            }
        }
        cf_release(property);
    }
    stats
}

struct MetalDeviceMeta {
    registry_id: u64,
    name: String,
    has_unified_memory: bool,
    is_low_power: bool,
    current_allocated: u64,
    recommended_max_working_set: u64,
}

/// Query `MTLCreateSystemDefaultDevice()` for its registry ID, name, unified
/// memory flag, low-power flag, and current/recommended working-set memory.
fn default_metal_device_meta() -> Option<MetalDeviceMeta> {
    type CreateDevice = unsafe extern "C" fn() -> *mut c_void;
    type RegisterSel = unsafe extern "C" fn(*const c_char) -> *mut c_void;
    type SendU64 = unsafe extern "C" fn(*mut c_void, *mut c_void) -> u64;
    type SendUsize = unsafe extern "C" fn(*mut c_void, *mut c_void) -> usize;
    type SendBool = unsafe extern "C" fn(*mut c_void, *mut c_void) -> bool;
    type SendPtr = unsafe extern "C" fn(*mut c_void, *mut c_void) -> *mut c_void;
    type SendCStr = unsafe extern "C" fn(*mut c_void, *mut c_void) -> *const c_char;
    type SendVoid = unsafe extern "C" fn(*mut c_void, *mut c_void);

    let metal = open(METAL)?;
    let objc = open(OBJC)?;
    // SAFETY: system frameworks stay loaded for the call; `objc_msgSend` is
    // transmuted to each method's exact C ABI signature (required on arm64).
    unsafe {
        let create = *metal
            .get::<CreateDevice>(b"MTLCreateSystemDefaultDevice\0")
            .ok()?;
        let sel = *objc.get::<RegisterSel>(b"sel_registerName\0").ok()?;
        let msg_send = *objc.get::<*mut c_void>(b"objc_msgSend\0").ok()?;
        let device = create();
        if device.is_null() {
            return None;
        }
        let send_u64 = std::mem::transmute::<*mut c_void, SendU64>(msg_send);
        let send_usize = std::mem::transmute::<*mut c_void, SendUsize>(msg_send);
        let send_bool = std::mem::transmute::<*mut c_void, SendBool>(msg_send);
        let send_ptr = std::mem::transmute::<*mut c_void, SendPtr>(msg_send);
        let send_cstr = std::mem::transmute::<*mut c_void, SendCStr>(msg_send);
        let send_void = std::mem::transmute::<*mut c_void, SendVoid>(msg_send);

        let registry_id = send_u64(device, sel(c"registryID".as_ptr()));
        let current_allocated = send_usize(device, sel(c"currentAllocatedSize".as_ptr())) as u64;
        let recommended_max_working_set =
            send_u64(device, sel(c"recommendedMaxWorkingSetSize".as_ptr()));
        let has_unified_memory = send_bool(device, sel(c"hasUnifiedMemory".as_ptr()));
        let is_low_power = send_bool(device, sel(c"isLowPower".as_ptr()));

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

        send_void(device, sel(c"release".as_ptr()));
        Some(MetalDeviceMeta {
            registry_id,
            name,
            has_unified_memory,
            is_low_power,
            current_allocated,
            recommended_max_working_set,
        })
    }
}

/// Helper to read a string property (`model` or `IOClass`) from an `io_registry_entry_t`.
///
/// # Safety
/// `iokit` and `cf` must be live loaded libraries; `entry` must be a valid IOKit entry.
unsafe fn read_cf_string_property(
    iokit: &Library,
    cf: &Library,
    entry: u32,
    key_cstr: &CStr,
) -> Option<String> {
    type CreateProperty =
        unsafe extern "C" fn(u32, *const c_void, *const c_void, u32) -> *const c_void;
    type CreateString = unsafe extern "C" fn(*const c_void, *const c_char, u32) -> *const c_void;
    type CfRelease = unsafe extern "C" fn(*const c_void);
    type TypeOf = unsafe extern "C" fn(*const c_void) -> usize;
    type TypeId = unsafe extern "C" fn() -> usize;
    type GetCString = unsafe extern "C" fn(*const c_void, *mut c_char, isize, u32) -> u8;

    // SAFETY: caller guarantees live libraries and valid `entry`.
    unsafe {
        let create_property = *iokit
            .get::<CreateProperty>(b"IORegistryEntryCreateCFProperty\0")
            .ok()?;
        let create_string = *cf
            .get::<CreateString>(b"CFStringCreateWithCString\0")
            .ok()?;
        let cf_release = *cf.get::<CfRelease>(b"CFRelease\0").ok()?;
        let type_of = *cf.get::<TypeOf>(b"CFGetTypeID\0").ok()?;
        let string_type = *cf.get::<TypeId>(b"CFStringGetTypeID\0").ok()?;
        let get_cstring = *cf.get::<GetCString>(b"CFStringGetCString\0").ok()?;

        let key = create_string(std::ptr::null(), key_cstr.as_ptr(), CF_STRING_ENCODING_UTF8);
        if key.is_null() {
            return None;
        }
        let prop = create_property(entry, key, std::ptr::null(), 0);
        cf_release(key);
        if prop.is_null() {
            return None;
        }
        let mut result = None;
        if type_of(prop) == string_type() {
            let mut buf = [0 as c_char; 256];
            if get_cstring(
                prop,
                buf.as_mut_ptr(),
                buf.len() as isize,
                CF_STRING_ENCODING_UTF8,
            ) != 0
            {
                result = Some(CStr::from_ptr(buf.as_ptr()).to_string_lossy().into_owned());
            }
        }
        cf_release(prop);
        result
    }
}

/// Walk child `IOUserClient` entries under `registry_id` to extract
/// `IOUserClientCreator` and `AppUsage[].accumulatedGPUTime` (non-root, #6899).
#[expect(
    clippy::too_many_lines,
    reason = "FFI table: IOKit child iterator + CoreFoundation array/dict walk"
)]
fn read_accelerator_app_usage(registry_id: u64) -> Option<Vec<IokitAppUsageEntry>> {
    type IdMatching = unsafe extern "C" fn(u64) -> *mut c_void;
    type GetService = unsafe extern "C" fn(u32, *mut c_void) -> u32;
    type GetChildIter = unsafe extern "C" fn(u32, *const c_char, *mut u32) -> i32;
    type Next = unsafe extern "C" fn(u32) -> u32;
    type EntryId = unsafe extern "C" fn(u32, *mut u64) -> i32;
    type CreateProperty =
        unsafe extern "C" fn(u32, *const c_void, *const c_void, u32) -> *const c_void;
    type Release = unsafe extern "C" fn(u32) -> i32;
    type CreateString = unsafe extern "C" fn(*const c_void, *const c_char, u32) -> *const c_void;
    type CfRelease = unsafe extern "C" fn(*const c_void);
    type TypeOf = unsafe extern "C" fn(*const c_void) -> usize;
    type TypeId = unsafe extern "C" fn() -> usize;
    type ArrayCount = unsafe extern "C" fn(*const c_void) -> isize;
    type ArrayValueAt = unsafe extern "C" fn(*const c_void, isize) -> *const c_void;
    type DictGetValue = unsafe extern "C" fn(*const c_void, *const c_void) -> *const c_void;
    type NumberValue = unsafe extern "C" fn(*const c_void, isize, *mut c_void) -> u8;

    let (Some(iokit), Some(cf)) = (open(IOKIT), open(CORE_FOUNDATION)) else {
        return None;
    };
    // SAFETY: symbols resolved with documented IOKit/CF signatures; all
    // returned IOKit handles and created CF objects are released before return.
    unsafe {
        let id_matching = *iokit
            .get::<IdMatching>(b"IORegistryEntryIDMatching\0")
            .ok()?;
        let get_service = *iokit
            .get::<GetService>(b"IOServiceGetMatchingService\0")
            .ok()?;
        let get_children = *iokit
            .get::<GetChildIter>(b"IORegistryEntryGetChildIterator\0")
            .ok()?;
        let next = *iokit.get::<Next>(b"IOIteratorNext\0").ok()?;
        let entry_id_fn = *iokit
            .get::<EntryId>(b"IORegistryEntryGetRegistryEntryID\0")
            .ok()?;
        let create_property = *iokit
            .get::<CreateProperty>(b"IORegistryEntryCreateCFProperty\0")
            .ok()?;
        let release = *iokit.get::<Release>(b"IOObjectRelease\0").ok()?;
        let create_string = *cf
            .get::<CreateString>(b"CFStringCreateWithCString\0")
            .ok()?;
        let cf_release = *cf.get::<CfRelease>(b"CFRelease\0").ok()?;
        let type_of = *cf.get::<TypeOf>(b"CFGetTypeID\0").ok()?;
        let array_type = *cf.get::<TypeId>(b"CFArrayGetTypeID\0").ok()?;
        let dict_type = *cf.get::<TypeId>(b"CFDictionaryGetTypeID\0").ok()?;
        let number_type = *cf.get::<TypeId>(b"CFNumberGetTypeID\0").ok()?;
        let array_count = *cf.get::<ArrayCount>(b"CFArrayGetCount\0").ok()?;
        let array_at = *cf.get::<ArrayValueAt>(b"CFArrayGetValueAtIndex\0").ok()?;
        let dict_get = *cf.get::<DictGetValue>(b"CFDictionaryGetValue\0").ok()?;
        let number_value = *cf.get::<NumberValue>(b"CFNumberGetValue\0").ok()?;

        let dict = id_matching(registry_id);
        if dict.is_null() {
            return None;
        }
        let service = get_service(IO_MAIN_PORT_DEFAULT, dict);
        if service == 0 {
            return None;
        }
        let mut iter = 0u32;
        if get_children(service, c"IOService".as_ptr(), &mut iter) != 0 {
            release(service);
            return None;
        }
        let app_usage_key = create_string(
            std::ptr::null(),
            c"AppUsage".as_ptr(),
            CF_STRING_ENCODING_UTF8,
        );
        let gpu_time_key = create_string(
            std::ptr::null(),
            c"accumulatedGPUTime".as_ptr(),
            CF_STRING_ENCODING_UTF8,
        );

        let mut entries = Vec::new();
        let mut saw_any_client = false;
        loop {
            let child = next(iter);
            if child == 0 {
                break;
            }
            let mut cid = 0u64;
            if entry_id_fn(child, &mut cid) == 0
                && let Some(creator) =
                    read_cf_string_property(&iokit, &cf, child, c"IOUserClientCreator")
                && !app_usage_key.is_null()
                && !gpu_time_key.is_null()
            {
                let prop = create_property(child, app_usage_key, std::ptr::null(), 0);
                if !prop.is_null() {
                    if type_of(prop) == array_type() {
                        saw_any_client = true;
                        let count = array_count(prop);
                        let mut sum_ns = 0u64;
                        for idx in 0..count {
                            let elem = array_at(prop, idx);
                            if elem.is_null() || type_of(elem) != dict_type() {
                                continue;
                            }
                            let val = dict_get(elem, gpu_time_key);
                            if !val.is_null() && type_of(val) == number_type() {
                                let mut raw = 0i64;
                                if number_value(val, CF_NUMBER_SINT64, (&raw mut raw).cast()) != 0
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
                    cf_release(prop);
                }
            }
            release(child);
        }
        if !app_usage_key.is_null() {
            cf_release(app_usage_key);
        }
        if !gpu_time_key.is_null() {
            cf_release(gpu_time_key);
        }
        release(iter);
        release(service);
        saw_any_client.then_some(entries)
    }
}

/// Enumerate every `IOAccelerator` service with its metadata, stats, and
/// matching `MTLDevice` memory pressure info (#6899).
fn enumerate_io_accelerators() -> Vec<IokitAcceleratorInfo> {
    let ids = accelerator_registry_ids();
    let metal_meta = default_metal_device_meta();
    let mut out = Vec::with_capacity(ids.len());

    let (iokit, cf) = (open(IOKIT), open(CORE_FOUNDATION));
    let mut name_map: BTreeMap<u64, (String, String)> = BTreeMap::new();
    if let (Some(iokit), Some(cf)) = (iokit.as_ref(), cf.as_ref()) {
        type IdMatching = unsafe extern "C" fn(u64) -> *mut c_void;
        type GetService = unsafe extern "C" fn(u32, *mut c_void) -> u32;
        type Release = unsafe extern "C" fn(u32) -> i32;
        // SAFETY: symbols read with documented IOKit signatures; each service released once.
        unsafe {
            if let (Ok(id_matching), Ok(get_service), Ok(release)) = (
                iokit.get::<IdMatching>(b"IORegistryEntryIDMatching\0"),
                iokit.get::<GetService>(b"IOServiceGetMatchingService\0"),
                iokit.get::<Release>(b"IOObjectRelease\0"),
            ) {
                for &id in &ids {
                    let dict = id_matching(id);
                    if dict.is_null() {
                        continue;
                    }
                    let service = get_service(IO_MAIN_PORT_DEFAULT, dict);
                    if service == 0 {
                        continue;
                    }
                    let model =
                        read_cf_string_property(iokit, cf, service, c"model").unwrap_or_default();
                    let io_class =
                        read_cf_string_property(iokit, cf, service, c"IOClass").unwrap_or_default();
                    name_map.insert(id, (model, io_class));
                    release(service);
                }
            }
        }
    }

    for registry_id in ids {
        let (mut name, io_class) = name_map.remove(&registry_id).unwrap_or_default();
        let is_default_metal = metal_meta
            .as_ref()
            .is_some_and(|m| m.registry_id == registry_id);
        let (has_unified_memory, is_low_power, current_alloc, max_working_set) = if is_default_metal
        {
            let m = metal_meta.as_ref().expect("checked is_some");
            if name.is_empty() {
                name = m.name.clone();
            }
            (
                m.has_unified_memory,
                m.is_low_power,
                Some(m.current_allocated),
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
    crate::iokit::devices_from_iokit(&enumerate_io_accelerators())
}

struct RealMacosProbe {
    started_at: Instant,
    app_usage_available: Option<bool>,
}

impl RealMacosProbe {
    fn new() -> Self {
        Self {
            started_at: Instant::now(),
            app_usage_available: None,
        }
    }
}

impl MacosPlatformProbe for RealMacosProbe {
    fn enumerate_accelerators(&mut self) -> Vec<IokitAcceleratorInfo> {
        enumerate_io_accelerators()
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
