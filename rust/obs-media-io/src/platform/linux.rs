//! Linux side of the [platform boundary](super): real-time priority for the
//! audio thread (obs-rust/obs-studio#5770), the counterpart of the MMCSS
//! "Audio" class on Windows, and high priority for the graphics thread
//! (#7802).
//!
//! [`crate::thread_priority::raise`] decides; this host does the side
//! effects: `RLIMIT_RTPRIO` and `RLIMIT_RTTIME`, `SCHED_RR`, the D-Bus calls
//! to the Realtime portal and rtkit (with the `gio` feature), and the
//! `SIGXCPU` guard.
//!
//! The services can take seconds to answer, and `audio_thread()` must not wait
//! for them: a source that delivers audio before the first tick makes libobs
//! add buffering that stays for the session (#7870). So a helper thread makes
//! the request for the audio thread's id. The audio thread starts at default
//! priority; the helper logs the answer. When the audio thread stops, it
//! cancels the request and joins the helper, so its id stays valid until
//! nothing can use it.
//!
//! The guard: the portal and rtkit grant real time only with a process-wide
//! `RLIMIT_RTTIME`. A real-time thread that runs longer than the soft limit
//! without blocking gets `SIGXCPU`, and is killed at the hard limit. The
//! audio thread can do that after a long stall, when it mixes the missed
//! ticks without sleeping. The handler puts every registered audio thread
//! back to `SCHED_OTHER` (one `sched_setscheduler` call each, which is
//! async-signal-safe, keeping `SCHED_RESET_ON_FORK`, which an unprivileged
//! thread may not clear), so OBS loses real-time priority but keeps running.
//! It then calls the handler that was installed before it, if any.

use core::ffi::{c_char, c_int, c_void};
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, Once};
use std::thread::JoinHandle;

use crate::thread_priority::{
    Limits, Outcome, Previous, RealtimeHost, Service, raise, raise_high_priority,
};

#[cfg(feature = "gio")]
use obs_util::ffi::dbus_realtime::Cancellable;

unsafe extern "C" {
    fn blog(level: c_int, format: *const c_char, ...);
}

const LOG_WARNING: i32 = 200;
const LOG_INFO: i32 = 300;

/// What the first audio thread of the process found; later threads reuse it
/// (no D-Bus round trip per thread when nothing applies).
static PREVIOUS: Mutex<Previous> = Mutex::new(Previous::Unknown);

/// What the first graphics thread of the process found (#7802); a graphics
/// thread started again by a video reset reuses it.
static GRAPHICS_PREVIOUS: Mutex<Previous> = Mutex::new(Previous::Unknown);

/// Audio threads the `SIGXCPU` guard demotes (0 = free slot).
const GUARD_SLOTS: usize = 16;
static GUARDED: [AtomicI32; GUARD_SLOTS] = [const { AtomicI32::new(0) }; GUARD_SLOTS];
/// Set by the handler; the audio thread logs it at its next tick.
static DEMOTED: AtomicBool = AtomicBool::new(false);
/// The handler installed before ours, and whether it takes `siginfo`.
static PREVIOUS_HANDLER: AtomicUsize = AtomicUsize::new(0);
static PREVIOUS_SIGINFO: AtomicBool = AtomicBool::new(false);
static INSTALL: Once = Once::new();
static INSTALLED: AtomicBool = AtomicBool::new(false);

extern "C" fn on_sigxcpu(signal: c_int, info: *mut libc::siginfo_t, context: *mut c_void) {
    let param = libc::sched_param { sched_priority: 0 };
    for slot in &GUARDED {
        let tid = slot.load(Ordering::Acquire);
        if tid != 0 {
            // Keep SCHED_RESET_ON_FORK: clearing it needs CAP_SYS_NICE, so
            // a plain SCHED_OTHER fails with EPERM and the thread stays
            // real-time until the kernel kills the process at the hard
            // limit (seen in the stall check on a real desktop).
            // SAFETY: a plain syscall wrapper, async-signal-safe; a thread
            // that has already exited only makes it fail with ESRCH.
            unsafe {
                libc::sched_setscheduler(tid, libc::SCHED_OTHER | libc::SCHED_RESET_ON_FORK, &param)
            };
        }
    }
    DEMOTED.store(true, Ordering::Release);
    let previous = PREVIOUS_HANDLER.load(Ordering::Acquire);
    if previous == libc::SIG_DFL || previous == libc::SIG_IGN {
        return;
    }
    if PREVIOUS_SIGINFO.load(Ordering::Acquire) {
        // SAFETY: the value came from `sa_sigaction` of a SA_SIGINFO handler.
        let handler: extern "C" fn(c_int, *mut libc::siginfo_t, *mut c_void) =
            unsafe { core::mem::transmute(previous) };
        handler(signal, info, context);
    } else {
        // SAFETY: the value came from `sa_sigaction` of a plain handler.
        let handler: extern "C" fn(c_int) = unsafe { core::mem::transmute(previous) };
        handler(signal);
    }
}

fn install_guard() -> Result<(), String> {
    INSTALL.call_once(|| {
        // SAFETY: a zeroed sigaction with our SA_SIGINFO handler and an
        // empty mask; `old` receives the handler it replaces.
        unsafe {
            let mut action: libc::sigaction = core::mem::zeroed();
            let handler: extern "C" fn(c_int, *mut libc::siginfo_t, *mut c_void) = on_sigxcpu;
            action.sa_sigaction = handler as usize;
            action.sa_flags = libc::SA_SIGINFO | libc::SA_RESTART;
            libc::sigemptyset(&mut action.sa_mask);
            let mut old: libc::sigaction = core::mem::zeroed();
            if libc::sigaction(libc::SIGXCPU, &action, &mut old) == 0 {
                PREVIOUS_HANDLER.store(old.sa_sigaction, Ordering::Release);
                PREVIOUS_SIGINFO.store(old.sa_flags & libc::SA_SIGINFO != 0, Ordering::Release);
                INSTALLED.store(true, Ordering::Release);
            }
        }
    });
    if INSTALLED.load(Ordering::Acquire) {
        Ok(())
    } else {
        Err(std::io::Error::last_os_error().to_string())
    }
}

fn register(tid: i32) -> Result<(), String> {
    for slot in &GUARDED {
        if slot
            .compare_exchange(0, tid, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
        {
            return Ok(());
        }
    }
    Err("too many audio threads".into())
}

fn unregister(tid: i32) {
    for slot in &GUARDED {
        let _ = slot.compare_exchange(tid, 0, Ordering::AcqRel, Ordering::Acquire);
    }
}

/// Without D-Bus nothing waits, so there is nothing to end.
#[cfg(not(feature = "gio"))]
#[derive(Default)]
struct Cancellable(AtomicBool);

#[cfg(not(feature = "gio"))]
impl Cancellable {
    fn cancel(&self) {
        self.0.store(true, Ordering::Release);
    }

    fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::Acquire)
    }
}

/// The host for the thread `tid` (audio or graphics), from a helper thread.
struct LinuxHost<'a> {
    #[cfg_attr(not(feature = "gio"), allow(dead_code))] // only the D-Bus calls use it
    cancellable: &'a Cancellable,
    #[cfg_attr(not(feature = "gio"), allow(dead_code))] // only the D-Bus calls name the process
    pid: i32,
    tid: i32,
    armed: bool,
}

#[cfg(feature = "gio")]
fn target(service: Service) -> &'static obs_util::ffi::dbus_realtime::Target {
    use obs_util::ffi::dbus_realtime::{PORTAL, RTKIT};
    match service {
        Service::Portal => &PORTAL,
        Service::Rtkit => &RTKIT,
    }
}

impl RealtimeHost for LinuxHost<'_> {
    fn rtprio_limit(&mut self) -> u64 {
        let mut limit = libc::rlimit {
            rlim_cur: 0,
            rlim_max: 0,
        };
        // SAFETY: `limit` is a live rlimit.
        if unsafe { libc::getrlimit(libc::RLIMIT_RTPRIO, &mut limit) } != 0 {
            return 0;
        }
        limit.rlim_cur
    }

    fn set_direct_realtime(&mut self, priority: u32) -> Result<(), String> {
        let param = libc::sched_param {
            sched_priority: priority as c_int,
        };
        // SCHED_RESET_ON_FORK: a process the thread starts does not inherit
        // real time.
        // SAFETY: the audio thread's id, which it keeps until it has joined
        // this thread, and a live sched_param.
        let result = unsafe {
            libc::sched_setscheduler(self.tid, libc::SCHED_RR | libc::SCHED_RESET_ON_FORK, &param)
        };
        if result == 0 {
            Ok(())
        } else {
            Err(std::io::Error::last_os_error().to_string())
        }
    }

    #[cfg(feature = "gio")]
    fn limits(&mut self, service: Service) -> Result<Limits, String> {
        use obs_util::ffi::dbus_realtime::property;
        let target = target(service);
        let int = |name| {
            property(target, name, self.cancellable)
                .and_then(|value| i32::try_from(value).map_err(|_| format!("{value} out of range")))
        };
        Ok(Limits {
            max_realtime_priority: int(c"MaxRealtimePriority")?,
            min_nice_level: int(c"MinNiceLevel")?,
            rttime_usec_max: property(target, c"RTTimeUSecMax", self.cancellable)?,
        })
    }

    #[cfg(not(feature = "gio"))]
    fn limits(&mut self, _service: Service) -> Result<Limits, String> {
        Err("built without D-Bus".into())
    }

    fn set_rttime_limit(&mut self, soft_usec: u64, hard_usec: u64) -> Result<(), String> {
        let limit = libc::rlimit {
            rlim_cur: soft_usec,
            rlim_max: hard_usec,
        };
        // SAFETY: a live rlimit; the soft limit is below the hard limit.
        if unsafe { libc::setrlimit(libc::RLIMIT_RTTIME, &limit) } == 0 {
            Ok(())
        } else {
            Err(std::io::Error::last_os_error().to_string())
        }
    }

    fn arm_demotion(&mut self) -> Result<(), String> {
        if self.armed {
            return Ok(());
        }
        install_guard()?;
        register(self.tid)?;
        self.armed = true;
        Ok(())
    }

    #[cfg(feature = "gio")]
    fn make_realtime(&mut self, service: Service, priority: u32) -> Result<(), String> {
        obs_util::ffi::dbus_realtime::make_thread_realtime(
            target(service),
            self.pid as u64,
            self.tid as u64,
            priority,
            self.cancellable,
        )
    }

    #[cfg(not(feature = "gio"))]
    fn make_realtime(&mut self, _service: Service, _priority: u32) -> Result<(), String> {
        Err("built without D-Bus".into())
    }

    #[cfg(feature = "gio")]
    fn make_high_priority(&mut self, service: Service, nice: i32) -> Result<(), String> {
        obs_util::ffi::dbus_realtime::make_thread_high_priority(
            target(service),
            self.pid as u64,
            self.tid as u64,
            nice,
            self.cancellable,
        )
    }

    #[cfg(not(feature = "gio"))]
    fn make_high_priority(&mut self, _service: Service, _nice: i32) -> Result<(), String> {
        Err("built without D-Bus".into())
    }
}

#[derive(Default)]
struct Request {
    cancellable: Cancellable,
    /// The guard covers the audio thread: it has a raised priority to lose.
    armed: AtomicBool,
}

impl Request {
    /// The helper thread: asks for the audio thread `tid`.
    fn run(&self, pid: i32, tid: i32) {
        let mut host = LinuxHost {
            cancellable: &self.cancellable,
            pid,
            tid,
            armed: false,
        };
        // Not held while asking: another output's request must not wait here,
        // where nothing can cancel it.
        let previous = *PREVIOUS.lock().unwrap_or_else(|e| e.into_inner());
        let outcome: Outcome = raise(&mut host, previous);
        let armed = host.armed && outcome.method.is_some();
        if host.armed && !armed {
            unregister(tid);
        }
        self.armed.store(armed, Ordering::Release);
        // A cancelled request says nothing about the services.
        if !self.cancellable.is_cancelled() {
            *PREVIOUS.lock().unwrap_or_else(|e| e.into_inner()) = outcome.previous();
            log(LOG_INFO, outcome.log_line());
        }
    }
}

fn log(level: i32, line: String) {
    let line = std::ffi::CString::new(line).unwrap_or_default();
    // SAFETY: one `%s` with one NUL-terminated string.
    unsafe { blog(level, c"%s".as_ptr(), line.as_ptr()) };
}

/// Real-time (or high) priority for the audio thread's lifetime, with the
/// `SIGXCPU` guard registered while it runs.
pub(crate) struct AudioThreadClass {
    tid: i32,
    request: Arc<Request>,
    helper: Option<JoinHandle<()>>,
    demotion_logged: bool,
}

/// The process id and the calling thread's id.
fn current_ids() -> (i32, i32) {
    // The raw syscall, not libc::gettid: that wrapper is glibc 2.30, above
    // the AppImage's glibc 2.28 floor (#5790). A thread id fits in pid_t.
    // SAFETY: getpid and SYS_gettid have no preconditions.
    unsafe {
        (
            libc::getpid(),
            libc::syscall(libc::SYS_gettid) as libc::pid_t,
        )
    }
}

/// Set by the graphics helper once it no longer uses the graphics thread's
/// id; [`end_graphics_thread_priority`] waits for it.
#[derive(Default)]
struct Done {
    done: Mutex<bool>,
    signal: Condvar,
}

impl Done {
    fn set(&self) {
        *self.done.lock().unwrap_or_else(|e| e.into_inner()) = true;
        self.signal.notify_all();
    }

    fn wait(&self) {
        let mut done = self.done.lock().unwrap_or_else(|e| e.into_inner());
        while !*done {
            done = self.signal.wait(done).unwrap_or_else(|e| e.into_inner());
        }
    }
}

/// Sets [`Done`] when the helper's work ends, also on a panic.
struct SetOnDrop(Arc<Done>);

impl Drop for SetOnDrop {
    fn drop(&mut self) {
        self.0.set();
    }
}

/// The graphics thread's request, from [`begin_graphics_thread_priority`]
/// until [`end_graphics_thread_priority`].
struct GraphicsRequest {
    cancellable: Arc<Cancellable>,
    done: Arc<Done>,
}

static GRAPHICS_REQUEST: Mutex<Option<GraphicsRequest>> = Mutex::new(None);

/// High priority for the calling thread, the graphics thread (#7802). Never
/// real time, so no `SIGXCPU` guard is armed. A helper thread asks and logs
/// what it got, so a slow or silent bus never holds up the first frame.
///
/// The helper is detached at once, not joined when the graphics thread ends:
/// the graphics thread runs for the whole session, and a finished helper kept
/// for a join until then is a thread left unjoined to anyone who counts them
/// (test_output_end_capture_thread_join). [`end_graphics_thread_priority`]
/// waits for [`Done`] instead, which the helper sets after its last use of
/// the graphics thread's id.
pub(crate) fn begin_graphics_thread_priority() {
    let (pid, tid) = current_ids();
    let cancellable = Arc::new(Cancellable::default());
    let done = Arc::new(Done::default());
    let helper = std::thread::Builder::new()
        .name("gfx-priority".into())
        .spawn({
            let cancellable = cancellable.clone();
            let done = SetOnDrop(done.clone());
            move || {
                let _done = done;
                let mut host = LinuxHost {
                    cancellable: &cancellable,
                    pid,
                    tid,
                    armed: false,
                };
                // Not held while asking, as for the audio thread.
                let previous = *GRAPHICS_PREVIOUS.lock().unwrap_or_else(|e| e.into_inner());
                let outcome = raise_high_priority(&mut host, previous);
                // A cancelled request says nothing about the services.
                if !cancellable.is_cancelled() {
                    *GRAPHICS_PREVIOUS.lock().unwrap_or_else(|e| e.into_inner()) =
                        outcome.previous();
                    log(LOG_INFO, outcome.log_line_for("graphics thread"));
                }
            }
        });
    match helper {
        Ok(helper) => {
            // Dropping the handle detaches the helper.
            drop(helper);
            let earlier = GRAPHICS_REQUEST
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .replace(GraphicsRequest { cancellable, done });
            if let Some(earlier) = earlier {
                earlier.finish();
            }
        }
        Err(error) => log(
            LOG_INFO,
            format!("graphics thread: default priority (no helper thread: {error})"),
        ),
    }
}

/// The graphics thread is ending: a request still waiting is cancelled, and
/// this waits until the helper is done with the request, so it never names a
/// thread id that may be reused.
pub(crate) fn end_graphics_thread_priority() {
    let request = GRAPHICS_REQUEST
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .take();
    if let Some(request) = request {
        request.finish();
    }
}

impl GraphicsRequest {
    fn finish(self) {
        self.cancellable.cancel();
        self.done.wait();
    }
}

impl AudioThreadClass {
    /// Starts the request and returns at once.
    pub(crate) fn enter(_samples_per_sec: u32) -> Self {
        let (pid, tid) = current_ids();
        let request = Arc::new(Request::default());
        let helper = std::thread::Builder::new()
            .name("audio-priority".into())
            .spawn({
                let request = request.clone();
                move || request.run(pid, tid)
            });
        let helper = match helper {
            Ok(helper) => Some(helper),
            Err(error) => {
                log(
                    LOG_INFO,
                    format!("audio thread: default priority (no helper thread: {error})"),
                );
                None
            }
        };
        Self {
            tid,
            request,
            helper,
            demotion_logged: false,
        }
    }

    /// A line for the log, once after a demotion.
    pub(crate) fn notice(&mut self) -> Option<(i32, String)> {
        if self.request.armed.load(Ordering::Acquire)
            && !self.demotion_logged
            && DEMOTED.load(Ordering::Acquire)
        {
            self.demotion_logged = true;
            return Some((
                LOG_WARNING,
                "audio thread: real-time priority removed after SIGXCPU (RLIMIT_RTTIME), \
                 the thread continues at default priority"
                    .into(),
            ));
        }
        None
    }
}

impl Drop for AudioThreadClass {
    fn drop(&mut self) {
        self.request.cancellable.cancel();
        if let Some(helper) = self.helper.take() {
            let _ = helper.join();
        }
        if self.request.armed.load(Ordering::Acquire) {
            unregister(self.tid);
        }
    }
}
