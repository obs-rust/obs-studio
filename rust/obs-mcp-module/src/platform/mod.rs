//! Host symbol loader boundary; Unix uses `libloading` and Windows uses `kernel32`.

std::cfg_select! {
    unix => {
        mod unix;
        pub use unix::{HostLibrary, load_host_symbols, obs_version};
    }
    windows => {
        mod windows;
        pub use windows::{HostLibrary, load_host_symbols, obs_version};
    }
    _ => {
        use crate::host::HostSymbols;
        pub struct HostLibrary;
        pub fn obs_version() -> u32 {
            0
        }
        pub fn load_host_symbols() -> Result<(HostLibrary, HostSymbols), String> {
            Err("obs-mcp-module is unsupported on this platform".to_owned())
        }
    }
}
