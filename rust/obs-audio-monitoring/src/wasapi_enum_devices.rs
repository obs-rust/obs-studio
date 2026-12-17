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
    todo!()
}

/// `devices_match()`: whether two device ids name the same endpoint. `None`
/// is the C's NULL. `"default"` on either side resolves through
/// [`Host::default_endpoint`] at most once for the pair.
pub fn devices_match<H: Host>(host: &mut H, id1: Option<&[u8]>, id2: Option<&[u8]>) -> bool {
    todo!()
}

/// `obs_audio_monitoring_available()`: the Windows backend always has a
/// monitoring device to offer.
pub fn available() -> bool {
    todo!()
}
