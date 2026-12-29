//! The host boundary (obs-rust/obs-studio#323): the only place in this crate
//! that selects on the host or names a native API. Only Windows has the
//! named-pipe server and the inject helper's process start; the other hosts build the platform-neutral
//! [`crate::message`] and [`crate::inject`] parts alone (`shared/ipc-util`'s POSIX pipe is a stub).

cfg_select! {
    windows => {
        #[allow(unsafe_code)] // named pipes, events, overlapped reads and the C struct
        mod windows;
        pub use windows::{IpcPipeServer, ReadCallback, server_free, server_start};
        #[allow(unsafe_code)] // CreateProcessW
        mod windows_inject;
        pub use windows_inject::start_process;
    }
    _ => {}
}
