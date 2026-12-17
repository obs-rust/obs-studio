//! Rust ports of `libobs/obs-hotkey-name-map.c`,
//! `libobs/obs-hotkey-bindings.c.h`, `libobs/obs-hotkey-translations.c.h`,
//! `libobs/obs-hotkey-owned-translations.c.h`,
//! `libobs/obs-hotkey-press.c.h`, `libobs/obs-hotkey-pair.c.h`,
//! `libobs/obs-hotkey-save-load.c.h`,
//! `libobs/obs-hotkey-binding-press.c.h`, `libobs/obs-hotkey-dispatch.c.h`,
//! `libobs/obs-nix-hotkey-state.c.h`,
//! `libobs/obs-nix-portal-shortcut-ids.c.h`,
//! `libobs/obs-nix-portal-shortcut-sets.c.h`,
//! `libobs/obs-nix-portal-shortcut-status.c.h`,
//! `libobs/obs-nix-wayland-key-names.c.h`,
//! `libobs/obs-nix-wayland-keys.c.h`, `libobs/obs-nix-wayland-seats.c.h`,
//! `libobs/obs-nix-x11-hotkeys.c.h`, `libobs/obs-nix-x11-input.c.h`,
//! `libobs/obs-nix-x11-keys.c.h`, `libobs/obs-cocoa-keys.c.h`,
//! `libobs/obs-key-combination-host-posix.c.h`,
//! `libobs/obs-hotkey-key-translation.c.h`,
//! `libobs/obs-windows-hotkeys.c.h` and `libobs/obs-windows-keys.c.h`.
//!
//! The safe cores are [`name_map`], [`bindings`], [`translations`],
//! [`owned_translations`], [`background_enum`],
//! [`press`], [`pair`], [`save_load`], [`binding_press`], [`dispatch`],
//! [`nix_hotkey_state`],
//! [`portal_shortcut_ids`], [`portal_shortcut_sets`],
//! [`portal_shortcut_status`], [`nix_wayland_key_names`],
//! [`nix_wayland_keys`], [`nix_wayland_seats`],
//! [`nix_x11_hotkeys`], [`nix_x11_input`], [`nix_x11_keys`], [`cocoa_keys`],
//! [`key_combination`], [`key_translation`], [`windows_hotkeys`] and
//! [`windows_keys`].
//! The X11 and Wayland key names share one crate-private table,
//! `key_route`. The C ABI shims live in [`ffi`].

#![deny(unsafe_code)]

// The lib test harness has no tests of its own, but it still links the
// `no_mangle` shims. Windows rust-lld keeps those shims, so the symbols
// they call have to come from a crate the harness actually references.
#[cfg(test)]
use obs_c_oracle as _; // blog
#[cfg(test)]
use obs_util as _; // base log handler

pub mod background_app_id;
pub mod background_clear_shortcuts;
pub mod background_control;
pub mod background_enum;
pub mod background_error;
pub mod background_press;
pub mod background_query;
pub mod background_state;
pub mod background_trigger;
pub mod binding_getters;
pub mod binding_press;
pub mod bindings;
pub mod cocoa_keys;
pub mod combination_background_id;
pub mod context_release;
pub mod dispatch;
pub mod enumeration;
pub mod hotkeys_free;
pub mod identity_getters;
pub mod identity_setters;
pub mod inject_entry;
pub mod key_combination;
mod key_route;
pub mod key_translation;
pub mod name_map;
pub mod nix_hotkey_state;
pub mod nix_wayland_key_names;
pub mod nix_wayland_keys;
pub mod nix_wayland_seats;
pub mod nix_x11_hotkeys;
pub mod nix_x11_input;
pub mod nix_x11_keys;
pub mod object_getters;
pub mod owned_translations;
pub mod pair;
pub mod pair_meta;
pub mod pair_register;
pub mod portal_shortcut_ids;
pub mod portal_shortcut_sets;
pub mod portal_shortcut_status;
pub mod press;
pub mod register;
pub mod remove_bindings;
pub mod routed_callback;
pub mod routing_controls;
pub mod save_load;
pub mod translations;
pub mod unregister;
pub mod unregister_entry;
pub mod update_atomic;
pub mod windows_hotkeys;
pub mod windows_keys;

#[allow(unsafe_code)]
pub mod ffi;
