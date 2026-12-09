//! Platform boundary (`#323`) for mirrored virtual-memory ring buffers and
//! physical memory pinning (`#6353`).
//!
//! All `#[cfg(target_os = ...)]` selection is confined to this single `cfg_select!`.

cfg_select! {
    target_os = "linux" => {
        mod linux;
        pub(crate) use linux::MirroredMapping;
    }
    target_os = "macos" => {
        mod macos;
        pub(crate) use macos::MirroredMapping;
    }
    target_os = "windows" => {
        mod windows;
        pub(crate) use windows::MirroredMapping;
    }
    _ => {
        mod fallback;
        pub(crate) use fallback::MirroredMapping;
    }
}
