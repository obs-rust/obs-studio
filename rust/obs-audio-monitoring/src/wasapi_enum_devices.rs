//! Safe core of the Windows WASAPI audio monitor's device enumeration (#7051):
//! the endpoint list `obs_enum_audio_monitoring_devices()` hands the settings
//! UI and `devices_match()`, which decides whether a monitoring device id
//! names the default endpoint.
//!
//! The C half is `libobs/audio-monitoring/win32/wasapi-enum-devices.c.h`. It
//! keeps the local COM pointers and the control flow; every COM call, the
//! wide-to-UTF-8 conversions and the device callback are steps of
//! `wasapi-enum-devices-adapter.c.h`. This module makes the decisions: which
//! step runs, in what order, and what a failed one means.
//!
//! The order is the C's:
//!
//! - [`enumerate_devices()`] creates the `IMMDeviceEnumerator`, asks for the
//!   active render endpoints and walks them by index. A failure before the
//!   walk releases what was created and returns; the enumerator is released
//!   before the collection. A failure inside one device skips that device and
//!   keeps walking, and a callback that returns `false` ends the walk.
//! - one device reads its id, opens its property store, reads
//!   `PKEY_Device_FriendlyName` and hands both UTF-8 strings to the callback.
//!   The name is cleared and the store, the device and the id are released in
//!   that order, whether or not the callback asked to continue.
//! - [`devices_match()`] treats a NULL id as no match, resolves `"default"` on
//!   either side through `GetDefaultAudioEndpoint(eRender, eConsole)`, and
//!   compares the two byte strings. The default endpoint is looked up at most
//!   once for the pair; a failed lookup resolves to the empty string.
//! - [`available()`] is the Windows backend's constant `true`.
//!
//! What the core does not own is the COM objects, the `PROPVARIANT` and the
//! converted strings: they stay behind [`Host`], whose shipped implementation
//! (`ffi/wasapi_enum_devices.rs` over `wasapi-enum-devices-adapter.c.h`)
//! keeps every pointer on its side of the ABI. The handle each method hands
//! out is the one its release takes back, so the pairing is the type's.

#![deny(
    clippy::arithmetic_side_effects,
    clippy::as_conversions,
    clippy::indexing_slicing,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::todo,
    clippy::unimplemented,
    clippy::unreachable
)]

/// The C state the enumeration's rules run on. Each method is one call of
/// `wasapi-enum-devices.c.h` or of the adapter it includes, and the ones that
/// touch a COM object or a converted value name that call.
pub trait Host {
    /// `IMMDeviceEnumerator *`.
    type Enumerator: Copy;
    /// `IMMDeviceCollection *`.
    type Collection: Copy;
    /// `IMMDevice *`, from `Item()` or from `GetDefaultAudioEndpoint()`.
    type Device: Copy;
    /// `IPropertyStore *`.
    type Store: Copy;
    /// `WCHAR *`, the endpoint id `GetId()` allocated with `CoTaskMemAlloc`.
    type DeviceId: Copy;
    /// `PROPVARIANT *`, the friendly name `wasapi_enum_friendly_name()`
    /// allocated and filled.
    type Name: Copy;

    /// `CoCreateInstance(&CLSID_MMDeviceEnumerator, NULL, CLSCTX_ALL,
    /// &IID_IMMDeviceEnumerator, &enumerator)`: the enumerator, or `None` when
    /// the call failed.
    fn create_enumerator(&mut self) -> Option<Self::Enumerator>;
    /// `enumerator->lpVtbl->EnumAudioEndpoints(enumerator, eRender,
    /// DEVICE_STATE_ACTIVE, &collection)`: the active render endpoints, or
    /// `None` when the call failed.
    fn enum_audio_endpoints(&mut self, enumerator: Self::Enumerator) -> Option<Self::Collection>;
    /// `collection->lpVtbl->GetCount(collection, &count)`: how many endpoints
    /// the walk visits, or `None` when the call failed.
    fn endpoint_count(&mut self, collection: Self::Collection) -> Option<u32>;
    /// `collection->lpVtbl->Item(collection, index, &device)`.
    fn item(&mut self, collection: Self::Collection, index: u32) -> Option<Self::Device>;
    /// `device->lpVtbl->GetId(device, &id)`: the endpoint id, or `None` when
    /// the call failed.
    fn device_id(&mut self, device: Self::Device) -> Option<Self::DeviceId>;
    /// `device->lpVtbl->OpenPropertyStore(device, STGM_READ, &store)`.
    fn open_property_store(&mut self, device: Self::Device) -> Option<Self::Store>;
    /// `GetValue(store, &PKEY_Device_FriendlyName, &name)`: the friendly
    /// name, or `None` when the call failed. On failure nothing is left
    /// allocated.
    fn friendly_name(&mut self, store: Self::Store) -> Option<Self::Name>;
    /// The callback the enumeration was called with:
    /// `cb(data, utf8_name, utf8_id)`, where both strings are the endpoints'
    /// values converted to UTF-8 in the C's 512-byte buffers. `true` keeps
    /// walking, `false` ends the walk.
    fn call_callback(&mut self, name: Self::Name, id: Self::DeviceId) -> bool;
    /// `PropVariantClear(name)` and the free of the variant the adapter
    /// allocated: called once the callback returned, whether it asked to
    /// continue or not.
    fn clear_name(&mut self, name: Self::Name);
    /// `store->lpVtbl->Release(store)`.
    fn release_store(&mut self, store: Self::Store);
    /// `device->lpVtbl->Release(device)`.
    fn release_device(&mut self, device: Self::Device);
    /// `CoTaskMemFree(id)`.
    fn free_id(&mut self, id: Self::DeviceId);
    /// `enumerator->lpVtbl->Release(enumerator)`.
    fn release_enumerator(&mut self, enumerator: Self::Enumerator);
    /// `collection->lpVtbl->Release(collection)`.
    fn release_collection(&mut self, collection: Self::Collection);
    /// `enumerator->lpVtbl->GetDefaultAudioEndpoint(enumerator, eRender,
    /// eConsole, &device)`: the default render endpoint `"default"` resolves
    /// to, or `None` when the call failed.
    fn default_endpoint(&mut self, enumerator: Self::Enumerator) -> Option<Self::Device>;
    /// `os_wcs_to_utf8_ptr(id, 0, &text)`: the endpoint id as UTF-8 bytes.
    fn id_text(&mut self, id: Self::DeviceId) -> Vec<u8>;
}

/// `obs_enum_audio_monitoring_devices()`: walk the active render endpoints in
/// index order, calling the callback for each, and release the enumerator
/// before the collection.
pub fn enumerate_devices<H: Host>(host: &mut H) {
    let enumerator = match host.create_enumerator() {
        Some(enumerator) => enumerator,
        None => return,
    };
    let collection = match host.enum_audio_endpoints(enumerator) {
        Some(collection) => collection,
        None => {
            host.release_enumerator(enumerator);
            return;
        }
    };
    let count = match host.endpoint_count(collection) {
        Some(count) => count,
        None => {
            host.release_enumerator(enumerator);
            host.release_collection(collection);
            return;
        }
    };

    for index in 0..count {
        if !device_info(host, collection, index) {
            break;
        }
    }

    host.release_enumerator(enumerator);
    host.release_collection(collection);
}

/// `get_device_info()`: one endpoint's id, friendly name and callback, then
/// the C's `fail:` label in its order -- the store, the device, the id -- for
/// whatever the scenario created. `true` keeps the walk going, which is also
/// what a failure returns: the C skips the device and continues.
fn device_info<H: Host>(host: &mut H, collection: H::Collection, index: u32) -> bool {
    let mut device = None;
    let mut id = None;
    let mut store = None;
    let mut cont = true;

    if let Some(item) = host.item(collection, index) {
        device = Some(item);
        if let Some(item_id) = host.device_id(item) {
            id = Some(item_id);
            if let Some(item_store) = host.open_property_store(item) {
                store = Some(item_store);
                if let Some(name) = host.friendly_name(item_store) {
                    cont = host.call_callback(name, item_id);
                    host.clear_name(name);
                }
            }
        }
    }

    if let Some(store) = store {
        host.release_store(store);
    }
    if let Some(device) = device {
        host.release_device(device);
    }
    if let Some(id) = id {
        host.free_id(id);
    }

    cont
}

/// `devices_match()`: whether two device ids name the same endpoint. `None`
/// is the C's NULL. `"default"` on either side resolves through
/// [`Host::default_endpoint`] at most once for the pair.
pub fn devices_match<H: Host>(host: &mut H, id1: Option<&[u8]>, id2: Option<&[u8]>) -> bool {
    let (Some(id1), Some(id2)) = (id1, id2) else {
        return false;
    };

    let mut default_id = None;
    let id1 = resolve_default(host, id1, &mut default_id);
    let id2 = resolve_default(host, id2, &mut default_id);

    id1 == id2
}

/// One side of `devices_match()`: the id itself, or the default endpoint's
/// when it is the `"default"` alias. The pair shares one cache, so the
/// endpoint is looked up once however many sides carry the alias.
fn resolve_default<H: Host>(host: &mut H, id: &[u8], default_id: &mut Option<Vec<u8>>) -> Vec<u8> {
    if id == b"default" {
        default_endpoint_id(host, default_id)
    } else {
        id.to_vec()
    }
}

/// `get_default_id()`: the default endpoint's UTF-8 id, or the empty string
/// when any of the three calls failed. The cache is `None` until the first
/// call and the empty string once a call failed, which is what the C's
/// `if (*p_id) return;` sees on the second side.
fn default_endpoint_id<H: Host>(host: &mut H, cache: &mut Option<Vec<u8>>) -> Vec<u8> {
    if let Some(id) = cache {
        return id.clone();
    }

    let id = query_default_endpoint_id(host);
    *cache = Some(id.clone());
    id
}

/// The lookup `get_default_id()` makes: the enumerator, the default render
/// endpoint, its id, then the enumerator, the device and the id released in
/// the C's fail-label order.
fn query_default_endpoint_id<H: Host>(host: &mut H) -> Vec<u8> {
    let Some(enumerator) = host.create_enumerator() else {
        return Vec::new();
    };
    let Some(device) = host.default_endpoint(enumerator) else {
        host.release_enumerator(enumerator);
        return Vec::new();
    };

    let id = host.device_id(device);
    let text = match id {
        Some(id) => host.id_text(id),
        None => Vec::new(),
    };

    host.release_enumerator(enumerator);
    host.release_device(device);
    if let Some(id) = id {
        host.free_id(id);
    }

    text
}

/// `obs_audio_monitoring_available()`: the Windows backend always has a
/// monitoring device to offer.
pub fn available() -> bool {
    true
}
