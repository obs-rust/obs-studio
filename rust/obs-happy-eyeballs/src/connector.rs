//! The connector state machine: the C's dispatch ladder, non-blocking
//! connects and completion/error coalescing, without its blocking worker
//! threads. A caller-visible pending attempt is one non-blocking socket; this
//! crate polls it, so destroying the context closes the sockets at once
//! instead of leaving a `connect()` thread to join.

use crate::platform::{self, EAGAIN, EINVAL, ETIMEDOUT, INVALID_SOCKET, RawSocket, Socket};
use crate::policy::{
    CONNECTION_TIMEOUT, DELAY, coalesce_errors, dispatch_plan, interleave_addresses,
};
use std::ffi::{CStr, CString};
use std::net::SocketAddr;
use std::time::{Duration, Instant};

/// The C `STATUS_SUCCESS`.
pub const SUCCESS: i32 = 0;
/// The C `STATUS_FAILURE`.
pub const FAILURE: i32 = -1;

struct Candidate {
    socket: Option<Socket>,
    address: SocketAddr,
    error: i32,
    completed: bool,
}

/// One happy-eyeballs session. It is used and mutated on one thread, exactly
/// like the C context.
pub struct HappyEyeballs {
    winner: Option<Socket>,
    winner_addr: Option<SocketAddr>,
    error: i32,
    error_message: Option<CString>,
    bind_addr: Option<SocketAddr>,
    candidates: Vec<Candidate>,
    name_resolution_time_ns: u64,
    connection_time_start: Option<Instant>,
    connection_time_end: Option<Instant>,
    is_starting: bool,
    race_completed: bool,
}

impl Default for HappyEyeballs {
    fn default() -> Self {
        Self::new()
    }
}

impl HappyEyeballs {
    /// An empty session, like `happy_eyeballs_create()`.
    pub fn new() -> Self {
        Self {
            winner: None,
            winner_addr: None,
            error: 0,
            error_message: None,
            bind_addr: None,
            candidates: Vec::new(),
            name_resolution_time_ns: 0,
            connection_time_start: None,
            connection_time_end: None,
            is_starting: false,
            race_completed: false,
        }
    }

    /// `happy_eyeballs_set_bind_addr()`: the family of this address also
    /// narrows `getaddrinfo`.
    pub fn set_bind_addr(&mut self, address: Option<SocketAddr>) {
        self.bind_addr = address;
    }

    /// `happy_eyeballs_connect()`: resolve, interleave and start the ladder.
    pub fn connect(&mut self, hostname: &str, port: u16) -> i32 {
        if port == 0 {
            return EINVAL;
        }

        if let Some((code, message)) = platform::dns_blocked() {
            self.set_error(code, &message);
            return FAILURE;
        }

        let started = Instant::now();
        let resolved = platform::resolve_for(hostname, port, self.bind_addr.as_ref());
        self.name_resolution_time_ns =
            u64::try_from(started.elapsed().as_nanos()).unwrap_or(u64::MAX);
        match resolved {
            Ok(addresses) => self.connect_addresses(addresses),
            Err(error) => {
                self.set_error(error.code, &error.message);
                FAILURE
            }
        }
    }

    /// The part of `happy_eyeballs_connect()` after name resolution. Kept
    /// public so tests and the differential fixtures can race chosen
    /// addresses without depending on a host's resolver.
    pub fn connect_addresses(&mut self, addresses: Vec<SocketAddr>) -> i32 {
        let addresses = interleave_addresses(addresses);
        let plan = dispatch_plan(&addresses);
        self.connection_time_start = Some(Instant::now());
        self.is_starting = true;

        for address in plan {
            if self.launch(address).is_none() {
                // The C returns immediately when a socket or its setup
                // cannot be created; the recorded context error is what
                // `happy_eyeballs_try()` reports.
                return FAILURE;
            }
            if self.race_completed {
                break;
            }

            if let Err(error) = self.wait_dispatch_window(DELAY) {
                let code = error.raw_os_error().unwrap_or(0);
                self.set_error(code, &error.to_string());
                return FAILURE;
            }
            if self.race_completed {
                break;
            }
        }

        self.is_starting = false;
        let status = self.try_complete();
        if status == EAGAIN
            && !self.has_active_candidate()
            && self.connection_time_start.is_some()
            && self.coalesce()
        {
            self.signal_end();
        }
        self.try_complete()
    }

    /// `happy_eyeballs_try()`: 0 when completed, `EAGAIN` while pending, and
    /// -1 on failure (the recorded `error` and message say why).
    pub fn try_complete(&mut self) -> i32 {
        if self.error != 0 {
            return FAILURE;
        }
        if self.race_completed {
            return SUCCESS;
        }

        if let Err(error) = self.wait_for_ready(Duration::ZERO) {
            let code = error.raw_os_error().unwrap_or(0);
            self.set_error(code, &error.to_string());
            return FAILURE;
        }
        if self.error != 0 {
            return FAILURE;
        }
        if self.race_completed {
            return SUCCESS;
        }

        if !self.is_starting
            && !self.has_active_candidate()
            && self.connection_time_start.is_some()
            && self.coalesce()
        {
            self.signal_end();
        }
        if self.error != 0 {
            return FAILURE;
        }
        if self.race_completed { SUCCESS } else { EAGAIN }
    }

    /// `happy_eyeballs_timedwait()`.
    pub fn timedwait(&mut self, timeout: Duration) -> i32 {
        if self.error != 0 {
            return FAILURE;
        }
        if self.race_completed {
            return SUCCESS;
        }

        if let Err(error) = self.wait_for_ready(timeout) {
            let code = error.raw_os_error().unwrap_or(0);
            self.set_error(code, &error.to_string());
            return FAILURE;
        }
        if self.error != 0 {
            return FAILURE;
        }
        if self.race_completed {
            return SUCCESS;
        }

        if !self.is_starting
            && !self.has_active_candidate()
            && self.connection_time_start.is_some()
            && self.coalesce()
        {
            self.signal_end();
        }
        if self.error != 0 {
            return FAILURE;
        }
        if self.race_completed {
            SUCCESS
        } else {
            ETIMEDOUT
        }
    }

    /// `happy_eyeballs_timedwait_default()`.
    pub fn timedwait_default(&mut self) -> i32 {
        self.timedwait(CONNECTION_TIMEOUT)
    }

    /// `happy_eyeballs_get_socket_fd()`: the winner, or `INVALID_SOCKET`.
    pub fn socket_fd(&self) -> RawSocket {
        self.winner.as_ref().map_or(INVALID_SOCKET, Socket::raw)
    }

    /// The winning address, like `happy_eyeballs_get_remote_addr()`.
    pub fn remote_addr(&self) -> Option<SocketAddr> {
        self.winner_addr
    }

    /// `happy_eyeballs_get_error_code()`.
    pub fn error_code(&self) -> i32 {
        self.error
    }

    /// `happy_eyeballs_get_error_message()` (always NUL-terminated).
    pub fn error_message(&self) -> Option<&CStr> {
        self.error_message.as_deref()
    }

    /// `happy_eyeballs_get_name_resolution_time_ns()`.
    pub fn name_resolution_time_ns(&self) -> u64 {
        self.name_resolution_time_ns
    }

    /// `happy_eyeballs_get_connection_time_ns()`: 0 until completion.
    pub fn connection_time_ns(&self) -> u64 {
        match (self.connection_time_start, self.connection_time_end) {
            (Some(start), Some(end)) if end >= start => {
                u64::try_from(end.duration_since(start).as_nanos()).unwrap_or(u64::MAX)
            }
            _ => 0,
        }
    }

    fn launch(&mut self, address: SocketAddr) -> Option<usize> {
        let socket = match Socket::new(platform::family_of(&address)) {
            Ok(socket) => socket,
            Err(error) => {
                let code = error.raw_os_error().unwrap_or(0);
                self.set_error(code, &error.to_string());
                return None;
            }
        };
        socket.set_nosigpipe();

        if let Some(bind_addr) = self.bind_addr
            && let Err(error) = socket.bind(&bind_addr)
        {
            let code = error.raw_os_error().unwrap_or(0);
            self.set_error(code, &error.to_string());
            return None;
        }

        let index = self.candidates.len();
        match socket.connect(&address) {
            Ok(true) => {
                if let Err(error) = socket.set_blocking() {
                    let code = error.raw_os_error().unwrap_or(0);
                    self.set_error(code, &error.to_string());
                    return None;
                }
                self.winner = Some(socket);
                self.winner_addr = Some(address);
                self.candidates.push(Candidate {
                    socket: None,
                    address,
                    error: 0,
                    completed: true,
                });
                self.signal_end();
            }
            Ok(false) => self.candidates.push(Candidate {
                socket: Some(socket),
                address,
                error: 0,
                completed: false,
            }),
            Err(error) => {
                let code = error.raw_os_error().unwrap_or(0);
                self.candidates.push(Candidate {
                    socket: Some(socket),
                    address,
                    error: code,
                    completed: true,
                });
            }
        }

        Some(index)
    }

    /// The C dispatch loop's `os_event_timedwait(race_completed, 200)`:
    /// process completions as they arrive, but do not start the next
    /// candidate before the full window elapses unless the race is won.
    fn wait_dispatch_window(&mut self, timeout: Duration) -> std::io::Result<()> {
        let deadline = Instant::now() + timeout;
        loop {
            let now = Instant::now();
            if now >= deadline || self.race_completed {
                return Ok(());
            }
            self.wait_for_ready(deadline - now)?;
        }
    }

    /// Poll every pending candidate for up to `timeout`, then record the
    /// completed ones. A successful one becomes the winner.
    fn wait_for_ready(&mut self, timeout: Duration) -> std::io::Result<()> {
        let active: Vec<usize> = self
            .candidates
            .iter()
            .enumerate()
            .filter_map(|(index, candidate)| (!candidate.completed).then_some(index))
            .collect();

        if active.is_empty() {
            if !timeout.is_zero() {
                std::thread::sleep(timeout);
            }
            return Ok(());
        }

        let sockets: Vec<&Socket> = active
            .iter()
            .filter_map(|&index| self.candidates[index].socket.as_ref())
            .collect();
        let ready = platform::wait_for_connect(&sockets, timeout)?;

        for position in ready {
            let index = active[position];
            let candidate = &mut self.candidates[index];
            let Some(socket) = candidate.socket.as_ref() else {
                continue;
            };

            match socket.finish_connect() {
                Ok(()) => {
                    if !self.race_completed {
                        if let Err(error) = socket.set_blocking() {
                            candidate.error = error.raw_os_error().unwrap_or(0);
                            candidate.completed = true;
                            continue;
                        }
                        candidate.completed = true;
                        self.winner = candidate.socket.take();
                        self.winner_addr = Some(candidate.address);
                        self.signal_end();
                    }
                }
                Err(error) => {
                    candidate.error = error.raw_os_error().unwrap_or(0);
                    candidate.completed = true;
                }
            }
        }

        Ok(())
    }

    fn has_active_candidate(&self) -> bool {
        self.candidates.iter().any(|candidate| !candidate.completed)
    }

    fn coalesce(&mut self) -> bool {
        if self.is_starting || self.race_completed {
            return false;
        }

        let errors: Vec<i32> = self
            .candidates
            .iter()
            .map(|candidate| candidate.error)
            .collect();
        let error = coalesce_errors(&errors);
        let message = std::io::Error::from_raw_os_error(error).to_string();
        self.set_error(error, &message);
        true
    }

    fn signal_end(&mut self) {
        if !self.race_completed {
            self.connection_time_end = Some(Instant::now());
            self.race_completed = true;
        }
    }

    fn set_error(&mut self, code: i32, message: &str) {
        self.error = code;
        self.error_message = CString::new(message.replace('\0', "")).ok();
    }
}

impl Drop for HappyEyeballs {
    fn drop(&mut self) {
        // The C header says destroy() never closes the winner: the caller
        // owns the descriptor from happy_eyeballs_get_socket_fd().
        if let Some(winner) = self.winner.take() {
            winner.leak();
        }
    }
}
