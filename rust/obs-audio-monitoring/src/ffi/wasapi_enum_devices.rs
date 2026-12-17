//! C ABI for `libobs/audio-monitoring/win32/wasapi-enum-devices.c.h` (#7051),
//! the Windows WASAPI audio monitor's device enumeration.
//!
//! The C half (`wasapi-enum-devices-adapter.c.h`) keeps every COM pointer, the
//! `PROPVARIANT` and the converted strings; the safe core in
//! [`crate::wasapi_enum_devices`] owns the branches and their order. Three
//! canonical names come from here: `obs_enum_audio_monitoring_devices()` and
//! `obs_audio_monitoring_available()` are declared `EXPORT` in `obs.h`, so
//! `rust-exports.d` exports them from the staticlib, while `devices_match()`
//! is declared `extern` by the C files that call it and stays hidden through
//! `rust-hidden.d`.
//!
//! No COM type crosses the boundary: every handle is an opaque pointer that
//! only travels back to the C that handed it out. The callback's strings are
//! the C's: `wasapi_enum_call_callback()` converts the wide id and friendly
//! name into its own 512-byte UTF-8 buffers and calls the caller's function,
//! exactly as the reference file did.

use core::ffi::{CStr, c_char, c_int, c_void};
use core::ptr;

use super::null_monitoring::EnumDeviceCallback;
use crate::wasapi_enum_devices::{self, Host};

/// `SUCCEEDED(hr)`: `HRESULT` is a signed 32-bit status, negative on failure.
fn succeeded(hr: c_int) -> bool {
    hr >= 0
}

/// `IMMDeviceEnumerator *`.
#[derive(Clone, Copy)]
struct Enumerator(*mut c_void);

/// `IMMDeviceCollection *`.
#[derive(Clone, Copy)]
struct Collection(*mut c_void);

/// `IMMDevice *`, from `Item()` or from `GetDefaultAudioEndpoint()`.
#[derive(Clone, Copy)]
struct Device(*mut c_void);

/// `IPropertyStore *`.
#[derive(Clone, Copy)]
struct Store(*mut c_void);

/// `WCHAR *`, the endpoint id `GetId()` allocated with `CoTaskMemAlloc`.
#[derive(Clone, Copy)]
struct DeviceId(*mut c_void);

/// `PROPVARIANT *`, the friendly name `wasapi_enum_friendly_name()` allocated
/// and filled.
#[derive(Clone, Copy)]
struct Name(*mut c_void);

/// The host the enumeration runs on: the callback and its data, which every
/// step passes through unchanged.
struct Adapter {
    cb: EnumDeviceCallback,
    data: *mut c_void,
}

unsafe extern "C" {
    fn wasapi_enum_create_enumerator(enumerator: *mut *mut c_void) -> c_int;
    fn wasapi_enum_enum_endpoints(enumerator: *mut c_void, collection: *mut *mut c_void) -> c_int;
    fn wasapi_enum_endpoint_count(collection: *mut c_void, count: *mut u32) -> c_int;
    fn wasapi_enum_release_enumerator(enumerator: *mut c_void);
    fn wasapi_enum_release_collection(collection: *mut c_void);
    fn wasapi_enum_item(collection: *mut c_void, index: u32, device: *mut *mut c_void) -> c_int;
    fn wasapi_enum_device_id(device: *mut c_void, id: *mut *mut c_void) -> c_int;
    fn wasapi_enum_open_property_store(device: *mut c_void, store: *mut *mut c_void) -> c_int;
    fn wasapi_enum_friendly_name(store: *mut c_void) -> *mut c_void;
    fn wasapi_enum_call_callback(
        cb: EnumDeviceCallback,
        data: *mut c_void,
        name: *mut c_void,
        id: *mut c_void,
    ) -> bool;
    fn wasapi_enum_clear_name(name: *mut c_void);
    fn wasapi_enum_release_store(store: *mut c_void);
    fn wasapi_enum_release_device(device: *mut c_void);
    fn wasapi_enum_free_id(id: *mut c_void);
    fn wasapi_enum_default_endpoint(enumerator: *mut c_void, device: *mut *mut c_void) -> c_int;
    fn wasapi_enum_id_text(id: *mut c_void, text: *mut *mut c_char);
    fn wasapi_enum_free_text(text: *mut c_char);
}

impl Host for Adapter {
    type Enumerator = Enumerator;
    type Collection = Collection;
    type Device = Device;
    type Store = Store;
    type DeviceId = DeviceId;
    type Name = Name;

    fn create_enumerator(&mut self) -> Option<Enumerator> {
        let mut enumerator = ptr::null_mut();
        // SAFETY: the adapter writes one enumerator pointer through `&mut`.
        let hr = unsafe { wasapi_enum_create_enumerator(&mut enumerator) };
        succeeded(hr).then_some(Enumerator(enumerator))
    }

    fn enum_audio_endpoints(&mut self, enumerator: Enumerator) -> Option<Collection> {
        let mut collection = ptr::null_mut();
        // SAFETY: `enumerator` is live until `release_enumerator()`.
        let hr = unsafe { wasapi_enum_enum_endpoints(enumerator.0, &mut collection) };
        succeeded(hr).then_some(Collection(collection))
    }

    fn endpoint_count(&mut self, collection: Collection) -> Option<u32> {
        let mut count = 0;
        // SAFETY: `collection` is live until `release_collection()`.
        let hr = unsafe { wasapi_enum_endpoint_count(collection.0, &mut count) };
        succeeded(hr).then_some(count)
    }

    fn item(&mut self, collection: Collection, index: u32) -> Option<Device> {
        let mut device = ptr::null_mut();
        // SAFETY: `collection` is live until `release_collection()`.
        let hr = unsafe { wasapi_enum_item(collection.0, index, &mut device) };
        succeeded(hr).then_some(Device(device))
    }

    fn device_id(&mut self, device: Device) -> Option<DeviceId> {
        let mut id = ptr::null_mut();
        // SAFETY: `device` is live until `release_device()`.
        let hr = unsafe { wasapi_enum_device_id(device.0, &mut id) };
        succeeded(hr).then_some(DeviceId(id))
    }

    fn open_property_store(&mut self, device: Device) -> Option<Store> {
        let mut store = ptr::null_mut();
        // SAFETY: `device` is live until `release_device()`.
        let hr = unsafe { wasapi_enum_open_property_store(device.0, &mut store) };
        succeeded(hr).then_some(Store(store))
    }

    fn friendly_name(&mut self, store: Store) -> Option<Name> {
        // SAFETY: `store` is live until `release_store()`.
        let name = unsafe { wasapi_enum_friendly_name(store.0) };
        (!name.is_null()).then_some(Name(name))
    }

    fn call_callback(&mut self, name: Name, id: DeviceId) -> bool {
        // SAFETY: both handles are live; the C half converts the two values
        // into its own buffers before calling `cb(data, ...)`.
        unsafe { wasapi_enum_call_callback(self.cb, self.data, name.0, id.0) }
    }

    fn clear_name(&mut self, name: Name) {
        // SAFETY: `name` is the variant `friendly_name()` handed out, cleared
        // and freed once.
        unsafe { wasapi_enum_clear_name(name.0) };
    }

    fn release_store(&mut self, store: Store) {
        // SAFETY: `store` is live and released once.
        unsafe { wasapi_enum_release_store(store.0) };
    }

    fn release_device(&mut self, device: Device) {
        // SAFETY: `device` is live and released once.
        unsafe { wasapi_enum_release_device(device.0) };
    }

    fn free_id(&mut self, id: DeviceId) {
        // SAFETY: `id` is live and freed once.
        unsafe { wasapi_enum_free_id(id.0) };
    }

    fn release_enumerator(&mut self, enumerator: Enumerator) {
        // SAFETY: `enumerator` is live and released once.
        unsafe { wasapi_enum_release_enumerator(enumerator.0) };
    }

    fn release_collection(&mut self, collection: Collection) {
        // SAFETY: `collection` is live and released once.
        unsafe { wasapi_enum_release_collection(collection.0) };
    }

    fn default_endpoint(&mut self, enumerator: Enumerator) -> Option<Device> {
        let mut device = ptr::null_mut();
        // SAFETY: `enumerator` is live until `release_enumerator()`.
        let hr = unsafe { wasapi_enum_default_endpoint(enumerator.0, &mut device) };
        succeeded(hr).then_some(Device(device))
    }

    fn id_text(&mut self, id: DeviceId) -> Vec<u8> {
        let mut text = ptr::null_mut();
        // SAFETY: `id` is live until `free_id()`.
        unsafe { wasapi_enum_id_text(id.0, &mut text) };
        if text.is_null() {
            return Vec::new();
        }
        // SAFETY: os_wcs_to_utf8_ptr() returns a NUL-terminated string.
        let bytes = unsafe { CStr::from_ptr(text) }.to_bytes().to_vec();
        // SAFETY: the same allocation, freed once.
        unsafe { wasapi_enum_free_text(text) };
        bytes
    }
}

/// `obs_enum_audio_monitoring_devices()`: the C's own name, exported from the
/// staticlib because `obs.h` declares it `EXPORT`. `cb` is the caller's and is
/// called for every endpoint; the C never checks it for NULL either.
#[unsafe(no_mangle)]
pub extern "C" fn obs_enum_audio_monitoring_devices(cb: EnumDeviceCallback, data: *mut c_void) {
    let mut adapter = Adapter { cb, data };
    wasapi_enum_devices::enumerate_devices(&mut adapter);
}

/// `obs_audio_monitoring_available()`: the C's own name, exported from the
/// staticlib because `obs.h` declares it `EXPORT`.
#[unsafe(no_mangle)]
pub extern "C" fn obs_audio_monitoring_available() -> bool {
    wasapi_enum_devices::available()
}

/// `devices_match()`: the C's own name, hidden through `rust-hidden.d` because
/// the files that call it declare it `extern` instead of `EXPORT`. Either id
/// may be NULL, which matches nothing.
#[unsafe(no_mangle)]
pub extern "C" fn devices_match(id1: *const c_char, id2: *const c_char) -> bool {
    let mut adapter = Adapter {
        cb: None,
        data: ptr::null_mut(),
    };
    let id1 = id_bytes(id1);
    let id2 = id_bytes(id2);
    wasapi_enum_devices::devices_match(&mut adapter, id1.as_deref(), id2.as_deref())
}

/// One C string as owned bytes, or `None` for the C's NULL.
fn id_bytes(id: *const c_char) -> Option<Vec<u8>> {
    if id.is_null() {
        None
    } else {
        // SAFETY: the C callers pass a NUL-terminated string that outlives the
        // call, as `devices_match()`'s `strcmp()` assumed.
        Some(unsafe { CStr::from_ptr(id) }.to_bytes().to_vec())
    }
}
