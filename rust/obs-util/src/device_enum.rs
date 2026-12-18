//! Safe core of `libobs/util/windows/device-enum.c.h`
//! ([`enum_graphics_device_luids`]): the graphics device enumeration.
//!
//! The C creates a DXGI factory, walks its adapters and hands each adapter's
//! index and 64-bit LUID to the caller's callback, stopping as soon as the
//! callback returns `false`; a failed factory creation returns at once, and an
//! adapter whose description cannot be read is released and skipped without
//! being offered. Every COM call stays in the adapter
//! `libobs/util/windows/device-enum-adapter.c.h`: the safe core takes a
//! [`Host`] of the adapter's three steps, so the decision to skip or to stop
//! is testable without a GPU.
//!
//! [`Adapter`] mirrors the adapter's `enum device_enum_adapter`: the walk asks
//! for one index at a time and is told whether that index held an adapter, an
//! adapter whose description could not be read, or a described adapter with
//! its LUID. The C loop's `i` only stops counting up when the walk ends or the
//! callback refuses an adapter, and the factory is released on every path that
//! created it.

#![deny(
    clippy::arithmetic_side_effects,
    clippy::as_conversions,
    clippy::indexing_slicing,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::unimplemented,
    clippy::unreachable
)]

/// What the adapter found at one index, the C's `enum device_enum_adapter`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Adapter {
    /// `DEVICE_ENUM_ADAPTER_NONE`: `EnumAdapters1()` found no adapter there,
    /// so the walk is over.
    None,
    /// `DEVICE_ENUM_ADAPTER_UNDESCRIBED`: the adapter exists but its
    /// `GetDesc()` failed; the C released it and skips it.
    Undescribed,
    /// `DEVICE_ENUM_ADAPTER_DESCRIBED`: the adapter's description was read,
    /// and this is `DXGI_ADAPTER_DESC::AdapterLuid` as the C reads it, one
    /// 64-bit value.
    Described(u64),
}

/// The DXGI walk the enumeration needs, one step per function of
/// `libobs/util/windows/device-enum-adapter.c.h`.
pub trait Host {
    /// `device_enum_factory_create()`: `CreateDXGIFactory1()` succeeded, so
    /// the walk may run.
    fn create_factory(&mut self) -> bool;

    /// `device_enum_adapter_at(factory, index, &luid)`: what the factory's
    /// enumeration holds at `index`. The adapter releases the adapter object
    /// on every path, so nothing is left for the core to free.
    fn adapter_at(&mut self, index: u32) -> Adapter;

    /// `device_enum_factory_release()`: the factory's `Release()`.
    fn release_factory(&mut self);
}

/// `enum_graphics_device_luids()`: offers every described adapter to
/// `device_luid` as `(index, luid)` until it returns `false`.
///
/// Returns `true` when the factory was created and the walk ran (whatever the
/// callback answered), `false` when the factory could not be created.
pub fn enum_graphics_device_luids<H: Host>(
    host: &mut H,
    mut device_luid: impl FnMut(u32, u64) -> bool,
) -> bool {
    if !host.create_factory() {
        return false;
    }

    let mut index: u32 = 0;
    loop {
        match host.adapter_at(index) {
            Adapter::None => break,
            // The adapter released it and the C moves on to the next index.
            Adapter::Undescribed => {}
            Adapter::Described(luid) => {
                if !device_luid(index, luid) {
                    break;
                }
            }
        }
        index = index.wrapping_add(1);
    }

    host.release_factory();
    true
}
