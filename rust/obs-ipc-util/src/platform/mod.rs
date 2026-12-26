//! The host boundary (obs-rust/obs-studio#323): the only place in this crate
//! that selects on the host or names a native API. Only Windows has the
//! named-pipe server; the other hosts build the platform-neutral
//! [`crate::message`] part alone (`shared/ipc-util`'s POSIX pipe is a stub).

cfg_select! {
    windows => {
        #[allow(unsafe_code)] // named pipes, events, overlapped reads and the C struct
        mod windows;
        pub use windows::{IpcPipeServer, ReadCallback, server_free, server_start};
    }
    _ => {}
}
