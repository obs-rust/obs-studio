//! Cross-platform OBS frontend module host managing IPC + opt-in HTTP MCP workers (#7036).
use crate::platform::{self, HostLibrary};
#[cfg(not(feature = "libobs"))]
use obs_mcp::server::Server;
#[cfg(feature = "libobs")]
use obs_mcp::{
    backend::{AttachedFrontend, FrontendOutputName, FrontendOutputRequest, ObsBackend},
    server::ToolError,
    tools::{
        EmptyInput,
        outputs::{ActiveOutput, OutputKind, OutputRequest},
        scenes::{NameInput, SceneOutput},
    },
};
use obs_mcp::{
    config::{
        ClientSnippetContext, McpSettings, claude_code_config, cursor_config,
        opencode_local_config, opencode_remote_config, vscode_config,
    },
    http::{HttpConfig, HttpServer, generate_token},
    platform::{EndpointOptions, SocketServer, endpoint},
};
use serde_json::json;
#[cfg(feature = "libobs")]
use std::{ffi::CString, rc::Rc};
use std::{
    ffi::{CStr, c_char, c_void},
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    thread::JoinHandle,
    time::Duration,
};

pub type Callback = unsafe extern "C" fn(i32, *mut c_void);
pub type Registration = unsafe extern "C" fn(Callback, *mut c_void);
pub type GetSource = unsafe extern "C" fn() -> *mut c_void;
pub type GetName = unsafe extern "C" fn(*mut c_void) -> *const c_char;
pub type Release = unsafe extern "C" fn(*mut c_void);
pub type ModuleConfigPath = unsafe extern "C" fn(*mut c_void, *const c_char) -> *mut c_char;

#[derive(Clone, Copy)]
#[cfg_attr(
    not(feature = "libobs"),
    allow(
        dead_code,
        reason = "frontend/libobs symbol fields are invoked when the libobs feature is enabled"
    )
)]
pub struct HostSymbols {
    pub add_event: Registration,
    pub remove_event: Registration,
    pub current: GetSource,
    pub set: unsafe extern "C" fn(*mut c_void),
    pub source: unsafe extern "C" fn(*const c_char) -> *mut c_void,
    pub name: GetName,
    pub release: Release,
    pub record: GetSource,
    pub stream: GetSource,
    pub output_name: GetName,
    pub record_start: unsafe extern "C" fn(),
    pub record_stop: unsafe extern "C" fn(),
    pub record_active: unsafe extern "C" fn() -> bool,
    pub stream_start: unsafe extern "C" fn(),
    pub stream_stop: unsafe extern "C" fn(),
    pub stream_active: unsafe extern "C" fn() -> bool,
    pub output_release: Release,
    pub queue: unsafe extern "C" fn(i32, unsafe extern "C" fn(*mut c_void), *mut c_void, bool),
    pub module_config_path: Option<ModuleConfigPath>,
    pub bfree: Option<Release>,
}

struct Worker {
    stop: Arc<AtomicBool>,
    thread: JoinHandle<()>,
}

impl Worker {
    fn shutdown(self) {
        self.stop.store(true, Ordering::Release);
        let _ = self.thread.join();
    }
}

struct State {
    ipc_worker: Option<Worker>,
    ipc_endpoint: Option<String>,
    http_worker: Option<Worker>,
    http_url: Option<String>,
    settings: McpSettings,
    settings_path: Option<PathBuf>,
    symbols: HostSymbols,
    _library: HostLibrary,
}

static MODULE_PTR: AtomicUsize = AtomicUsize::new(0);
static STATE: Mutex<Option<State>> = Mutex::new(None);

pub fn set_module_pointer(ptr: *mut c_void) {
    MODULE_PTR.store(ptr as usize, Ordering::Release);
}

pub fn version() -> u32 {
    platform::obs_version()
}

fn stop_workers(state: &mut State) {
    if let Some(worker) = state.ipc_worker.take() {
        worker.shutdown();
    }
    state.ipc_endpoint = None;
    if let Some(worker) = state.http_worker.take() {
        worker.shutdown();
    }
    state.http_url = None;
}

unsafe extern "C" fn event(event_id: i32, _: *mut c_void) {
    // obs-frontend-api.h: stop before ClearSceneData(), with EXIT as fallback.
    if matches!(event_id, 36 | 17)
        && let Ok(mut state) = STATE.lock()
        && let Some(state) = state.as_mut()
    {
        stop_workers(state);
    }
}

fn resolve_settings_path(symbols: &HostSymbols) -> Option<PathBuf> {
    let module_ptr = MODULE_PTR.load(Ordering::Acquire) as *mut c_void;
    let get_path = symbols.module_config_path?;
    let bfree = symbols.bfree?;
    if module_ptr.is_null() {
        return None;
    }
    // SAFETY: `module_ptr` was provided by OBS via `obs_module_set_pointer`; returned string is freed with `bfree`.
    unsafe {
        let raw = get_path(module_ptr, c"settings.json".as_ptr());
        if raw.is_null() {
            return None;
        }
        let path = PathBuf::from(CStr::from_ptr(raw).to_string_lossy().into_owned());
        bfree(raw.cast());
        Some(path)
    }
}

#[cfg(feature = "libobs")]
fn serve_ipc(
    server: SocketServer,
    symbols: HostSymbols,
    stop: &Arc<AtomicBool>,
) -> std::io::Result<()> {
    let backend =
        Rc::new(ObsBackend::attached(Rc::new(Frontend(symbols))).with_cancellation(stop.clone()));
    server.run(stop, || ObsBackend::server(&backend))
}

#[cfg(not(feature = "libobs"))]
fn serve_ipc(
    server: SocketServer,
    _symbols: HostSymbols,
    stop: &Arc<AtomicBool>,
) -> std::io::Result<()> {
    server.run(stop, Server::new)
}

#[cfg(feature = "libobs")]
fn serve_http(
    server: HttpServer,
    symbols: HostSymbols,
    stop: &Arc<AtomicBool>,
) -> std::io::Result<()> {
    let backend =
        Rc::new(ObsBackend::attached(Rc::new(Frontend(symbols))).with_cancellation(stop.clone()));
    server.run(stop, || ObsBackend::server(&backend))
}

#[cfg(not(feature = "libobs"))]
fn serve_http(
    server: HttpServer,
    _symbols: HostSymbols,
    stop: &Arc<AtomicBool>,
) -> std::io::Result<()> {
    server.run(stop, Server::new)
}

fn spawn_ipc(symbols: HostSymbols) -> Result<(Worker, String), String> {
    let stop_flag = Arc::new(AtomicBool::new(false));
    let thread_stop = stop_flag.clone();
    let (tx, rx) = std::sync::mpsc::sync_channel::<Result<String, String>>(1);
    let thread = std::thread::spawn(move || {
        let server = match SocketServer::bind(&EndpointOptions::default()) {
            Ok(s) => s,
            Err(e) => {
                let _ = tx.send(Err(e.to_string()));
                return;
            }
        };
        let resolved = endpoint(&EndpointOptions::default())
            .map(|p| p.display().to_string())
            .unwrap_or_default();
        if tx.send(Ok(resolved)).is_ok()
            && let Err(e) = serve_ipc(server, symbols, &thread_stop)
        {
            eprintln!("OBS control socket: {e}");
        }
    });
    match rx.recv_timeout(Duration::from_secs(5)) {
        Ok(Ok(ep)) => Ok((
            Worker {
                stop: stop_flag,
                thread,
            },
            ep,
        )),
        other => {
            stop_flag.store(true, Ordering::Release);
            let _ = thread.join();
            Err(format!("control socket startup: {other:?}"))
        }
    }
}

fn spawn_http(symbols: HostSymbols, config: HttpConfig) -> Result<(Worker, String), String> {
    let stop_flag = Arc::new(AtomicBool::new(false));
    let thread_stop = stop_flag.clone();
    let (tx, rx) = std::sync::mpsc::sync_channel::<Result<String, String>>(1);
    let thread = std::thread::spawn(move || {
        let server = match HttpServer::bind(&config) {
            Ok(s) => s,
            Err(e) => {
                let _ = tx.send(Err(e.to_string()));
                return;
            }
        };
        let url = server.url();
        if tx.send(Ok(url)).is_ok()
            && let Err(e) = serve_http(server, symbols, &thread_stop)
        {
            eprintln!("OBS control HTTP: {e}");
        }
    });
    match rx.recv_timeout(Duration::from_secs(5)) {
        Ok(Ok(url)) => Ok((
            Worker {
                stop: stop_flag,
                thread,
            },
            url,
        )),
        other => {
            stop_flag.store(true, Ordering::Release);
            let _ = thread.join();
            Err(format!("control HTTP startup: {other:?}"))
        }
    }
}

pub fn load() -> bool {
    match start() {
        Ok(()) => true,
        Err(e) => {
            eprintln!("OBS control module: {e}");
            false
        }
    }
}

fn start() -> Result<(), String> {
    let mut slot = STATE.lock().map_err(|e| e.to_string())?;
    if slot.is_some() {
        return Ok(());
    }
    let (library, symbols) = platform::load_host_symbols()?;
    let settings_path = resolve_settings_path(&symbols);
    let mut settings = settings_path
        .as_deref()
        .map_or_else(McpSettings::default, McpSettings::load);
    if settings.http_enabled && settings.http_token.trim().is_empty() {
        let _ = settings.ensure_token();
        if let Some(path) = settings_path.as_deref() {
            let _ = settings.save(path);
        }
    }

    let (ipc_worker, ipc_endpoint) = if settings.ipc_enabled {
        let (worker, ep) = spawn_ipc(symbols)?;
        (Some(worker), Some(ep))
    } else {
        (None, None)
    };

    let (http_worker, http_url) = if settings.http_enabled {
        let cfg = HttpConfig {
            enabled: true,
            port: settings.http_port,
            token: settings.http_token.clone(),
        };
        match spawn_http(symbols, cfg) {
            Ok((worker, url)) => (Some(worker), Some(url)),
            Err(e) => {
                eprintln!("OBS control HTTP startup failed: {e}");
                (None, None)
            }
        }
    } else {
        (None, None)
    };

    // SAFETY: callback is static, userdata null and callback lifetime ends on unload.
    unsafe {
        (symbols.add_event)(event, std::ptr::null_mut());
    }
    *slot = Some(State {
        ipc_worker,
        ipc_endpoint,
        http_worker,
        http_url,
        settings,
        settings_path,
        symbols,
        _library: library,
    });
    Ok(())
}

pub fn unload() {
    if let Ok(mut slot) = STATE.lock()
        && let Some(mut state) = slot.take()
    {
        // SAFETY: unregister the exact static callback before dropping the library.
        unsafe {
            (state.symbols.remove_event)(event, std::ptr::null_mut());
        }
        stop_workers(&mut state);
    }
}

pub fn status_json() -> String {
    let default_ep = endpoint(&EndpointOptions::default())
        .map(|p| p.display().to_string())
        .unwrap_or_default();
    let Ok(slot) = STATE.lock() else {
        return json!({ "loaded": false }).to_string();
    };
    let Some(state) = slot.as_ref() else {
        return json!({
            "loaded": false,
            "ipc_enabled": false,
            "ipc_running": false,
            "ipc_endpoint": default_ep,
            "http_enabled": false,
            "http_running": false,
            "http_port": McpSettings::default().http_port,
            "http_url": "",
            "http_token": ""
        })
        .to_string();
    };
    let http_url = state
        .http_url
        .clone()
        .unwrap_or_else(|| format!("http://127.0.0.1:{}/mcp", state.settings.http_port));
    json!({
        "loaded": true,
        "ipc_enabled": state.settings.ipc_enabled,
        "ipc_running": state.ipc_worker.is_some(),
        "ipc_endpoint": state.ipc_endpoint.clone().unwrap_or(default_ep),
        "http_enabled": state.settings.http_enabled,
        "http_running": state.http_worker.is_some(),
        "http_port": state.settings.http_port,
        "http_url": http_url,
        "http_token": state.settings.http_token
    })
    .to_string()
}

pub fn apply_settings(ipc_enabled: bool, http_enabled: bool, http_port: u16) -> Result<(), String> {
    let mut slot = STATE.lock().map_err(|e| e.to_string())?;
    let Some(state) = slot.as_mut() else {
        return Err("obs-mcp-module is not loaded".to_owned());
    };
    let mut next = state.settings.clone();
    next.ipc_enabled = ipc_enabled;
    next.http_enabled = http_enabled;
    if http_port > 0 {
        next.http_port = http_port;
    }
    if next.http_enabled {
        next.ensure_token().map_err(|e| e.to_string())?;
    }

    stop_workers(state);

    if next.ipc_enabled {
        let (worker, ep) = spawn_ipc(state.symbols)?;
        state.ipc_worker = Some(worker);
        state.ipc_endpoint = Some(ep);
    }
    if next.http_enabled {
        let cfg = HttpConfig {
            enabled: true,
            port: next.http_port,
            token: next.http_token.clone(),
        };
        let (worker, url) = spawn_http(state.symbols, cfg)?;
        state.http_worker = Some(worker);
        state.http_url = Some(url);
    }
    state.settings = next;
    if let Some(path) = state.settings_path.as_deref() {
        let _ = state.settings.save(path);
    }
    Ok(())
}

pub fn regenerate_token() -> Result<String, String> {
    let mut slot = STATE.lock().map_err(|e| e.to_string())?;
    let Some(state) = slot.as_mut() else {
        return Err("obs-mcp-module is not loaded".to_owned());
    };
    let token = generate_token().map_err(|e| e.to_string())?;
    state.settings.http_token = token.clone();
    if let Some(worker) = state.http_worker.take() {
        worker.shutdown();
    }
    state.http_url = None;
    if state.settings.http_enabled {
        let cfg = HttpConfig {
            enabled: true,
            port: state.settings.http_port,
            token: token.clone(),
        };
        let (worker, url) = spawn_http(state.symbols, cfg)?;
        state.http_worker = Some(worker);
        state.http_url = Some(url);
    }
    if let Some(path) = state.settings_path.as_deref() {
        let _ = state.settings.save(path);
    }
    Ok(token)
}

pub fn client_config_json(client: &str, bridge_command: &str) -> String {
    let (http_url, http_token) = STATE
        .lock()
        .ok()
        .and_then(|slot| {
            slot.as_ref().map(|state| {
                let url = state.http_url.clone().unwrap_or_else(|| {
                    format!("http://127.0.0.1:{}/mcp", state.settings.http_port)
                });
                (url, state.settings.http_token.clone())
            })
        })
        .unwrap_or_else(|| {
            (
                format!("http://127.0.0.1:{}/mcp", McpSettings::default().http_port),
                String::new(),
            )
        });
    // Inside a Flatpak the bridge is only reachable through `flatpak run`.
    let flatpak_id = std::env::var("FLATPAK_ID").ok();
    let ctx = ClientSnippetContext::for_host(
        bridge_command,
        flatpak_id.as_deref(),
        &http_url,
        &http_token,
    );
    match client {
        "opencode-local" => opencode_local_config(&ctx),
        "opencode-remote" => opencode_remote_config(&ctx),
        "claude-code" => claude_code_config(&ctx),
        "cursor" => cursor_config(&ctx),
        "vscode" => vscode_config(&ctx),
        _ => opencode_local_config(&ctx),
    }
}

#[cfg(feature = "libobs")]
#[derive(Clone, Copy)]
struct Frontend(HostSymbols);

#[cfg(feature = "libobs")]
impl Frontend {
    fn name_of(&self, get: GetSource, name: GetName, release: Release) -> Option<String> {
        // SAFETY: getter returns an owned OBS reference; copied name is used before release.
        unsafe {
            let source = get();
            if source.is_null() {
                return None;
            }
            let text = name(source);
            let result =
                (!text.is_null()).then(|| CStr::from_ptr(text).to_string_lossy().into_owned());
            release(source);
            result
        }
    }
}

#[cfg(feature = "libobs")]
struct SceneChange {
    symbols: HostSymbols,
    name: CString,
}

#[cfg(feature = "libobs")]
unsafe extern "C" fn change_scene(data: *mut c_void) {
    // SAFETY: synchronous graphics queue borrows the stack request until this returns.
    let request = unsafe { &*data.cast::<SceneChange>() };
    // SAFETY: source is retained across the frontend call, which itself retains queued UI data.
    unsafe {
        let source = (request.symbols.source)(request.name.as_ptr());
        if !source.is_null() {
            (request.symbols.set)(source);
            (request.symbols.release)(source);
        }
    }
}

#[cfg(feature = "libobs")]
impl AttachedFrontend for Frontend {
    fn set_output(&self, request: FrontendOutputRequest) -> Result<ActiveOutput, ToolError> {
        let (active, command) = match (request.kind, request.active) {
            (OutputKind::Record, true) => (self.0.record_active, self.0.record_start),
            (OutputKind::Record, false) => (self.0.record_active, self.0.record_stop),
            (OutputKind::Stream, true) => (self.0.stream_active, self.0.stream_start),
            (OutputKind::Stream, false) => (self.0.stream_active, self.0.stream_stop),
        };
        // SAFETY: frontend start/stop use queued Qt invocations from this worker;
        // active getters read atomics. State/library outlive all worker calls.
        unsafe {
            command();
            Ok(ActiveOutput { active: active() })
        }
    }

    fn current_scene(&self, _: EmptyInput) -> SceneOutput {
        SceneOutput {
            name: self.name_of(self.0.current, self.0.name, self.0.release),
        }
    }

    fn set_scene(&self, request: NameInput) -> Result<SceneOutput, ToolError> {
        let mut change = SceneChange {
            symbols: self.0,
            name: CString::new(request.name.as_str())
                .map_err(|e| ToolError::wrong_state(e.to_string()))?,
        };
        // SAFETY: OBS_TASK_GRAPHICS (1) forces the frontend setter's nonblocking UI path.
        // The synchronous graphics task completes before this stack request drops.
        unsafe {
            (self.0.queue)(1, change_scene, (&raw mut change).cast(), true);
        }
        Ok(SceneOutput {
            name: Some(request.name),
        })
    }

    fn output_name(&self, request: OutputRequest) -> FrontendOutputName {
        let get = match request.kind {
            OutputKind::Record => self.0.record,
            OutputKind::Stream => self.0.stream,
        };
        FrontendOutputName {
            name: self.name_of(get, self.0.output_name, self.0.output_release),
        }
    }
}
