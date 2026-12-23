//! Per-process GPU utilization from DRM fdinfo (obs-rust/obs-studio#1023):
//! the `drm-*` keys the kernel adds to `/proc/<pid>/fdinfo/<fd>` of a DRM
//! file (docs.kernel.org/gpu/drm-usage-stats.html). Covers i915, xe and
//! amdgpu where the kernel exposes engine times.

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::path::Path;

use crate::Utilization;
use crate::backend::{EngineUtilization, ProcessGpuUsage};

/// One engine's counters in one fdinfo.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Engine {
    /// `drm-engine-<e>` in ns, or xe's `drm-cycles-<e>`.
    pub busy: u64,
    /// xe's `drm-total-cycles-<e>`: the clock `busy` counts against. `None`
    /// for ns engines, which count against wall time.
    pub total: Option<u64>,
    /// `drm-engine-capacity-<e>`: how many engines of the class; 1 if absent.
    pub capacity: u64,
}

/// The DRM keys of one fdinfo file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FdinfoClient {
    pub driver: String,
    /// `drm-pdev`: the PCI address of the device, if the driver gives one.
    pub pdev: Option<String>,
    /// `drm-client-id`: fds that share one (dup'ed or passed) are one client.
    pub client_id: u64,
    pub engines: BTreeMap<String, Engine>,
    /// Resident VRAM bytes (`drm-resident-vram` / `drm-memory-vram` / `drm-resident-local`).
    pub vram_resident_bytes: Option<u64>,
}

fn engine<'a>(engines: &'a mut BTreeMap<String, Engine>, name: &str) -> &'a mut Engine {
    engines.entry(name.to_owned()).or_insert(Engine {
        capacity: 1,
        ..Engine::default()
    })
}

fn parse_mem_bytes(value: &str) -> Option<u64> {
    let mut parts = value.split_whitespace();
    let num: u64 = parts.next()?.parse().ok()?;
    let mult: u64 = match parts.next() {
        None | Some("B") => 1,
        Some("KiB") => 1024,
        Some("MiB") => 1024 * 1024,
        Some("GiB") => 1024 * 1024 * 1024,
        _ => return None,
    };
    num.checked_mul(mult)
}

/// Parse one fdinfo text; `None` if it is not a DRM client with an id.
pub fn parse_fdinfo(text: &str) -> Option<FdinfoClient> {
    let mut driver = None;
    let mut pdev = None;
    let mut client_id = None;
    let mut engines: BTreeMap<String, Engine> = BTreeMap::new();
    let mut resident_vram: Option<u64> = None;
    let mut fallback_vram: Option<u64> = None;

    let mut times = BTreeMap::new();
    let mut cycles = BTreeMap::new();
    for line in text.lines() {
        let Some((key, value)) = line.split_once(':') else {
            continue;
        };
        let value = value.trim();
        let number = || {
            value
                .strip_suffix(" ns")
                .unwrap_or(value)
                .trim()
                .parse::<u64>()
                .ok()
        };
        if key == "drm-driver" {
            driver = Some(value.to_owned());
        } else if key == "drm-pdev" {
            pdev = Some(value.to_owned());
        } else if key == "drm-client-id" {
            client_id = number();
        } else if matches!(
            key,
            "drm-resident-vram" | "drm-resident-local" | "drm-resident-memory"
        ) {
            if let Some(bytes) = parse_mem_bytes(value) {
                resident_vram = Some(resident_vram.map_or(bytes, |cur| cur.max(bytes)));
            }
        } else if matches!(key, "drm-memory-vram" | "drm-memory-local") {
            if let Some(bytes) = parse_mem_bytes(value) {
                fallback_vram = Some(fallback_vram.map_or(bytes, |cur| cur.max(bytes)));
            }
        } else if let Some(name) = key.strip_prefix("drm-engine-capacity-") {
            if let Some(n) = number().filter(|&n| n > 0) {
                engine(&mut engines, name).capacity = n;
            }
        } else if let Some(name) = key.strip_prefix("drm-engine-") {
            // Only "<n> ns" values are engine times.
            if let Some(n) = value
                .strip_suffix(" ns")
                .and_then(|v| v.trim().parse().ok())
            {
                times.insert(name.to_owned(), n);
                engine(&mut engines, name);
            }
        } else if let Some(name) = key.strip_prefix("drm-total-cycles-") {
            if let Some(n) = number() {
                engine(&mut engines, name).total = Some(n);
            }
        } else if let Some(name) = key.strip_prefix("drm-cycles-")
            && let Some(n) = number()
        {
            cycles.insert(name.to_owned(), n);
            engine(&mut engines, name);
        }
    }

    // Keep units paired: prefer cycles only with their total-cycle clock.
    // Otherwise fall back to an engine's time counter, never cycles / ns.
    engines.retain(|name, e| {
        if let Some(&busy) = cycles.get(name)
            && e.total.is_some()
        {
            e.busy = busy;
            true
        } else if let Some(&busy) = times.get(name) {
            e.busy = busy;
            e.total = None;
            true
        } else {
            false
        }
    });

    Some(FdinfoClient {
        driver: driver?,
        pdev,
        client_id: client_id?,
        engines,
        vram_resident_bytes: resident_vram.or(fallback_vram),
    })
}

/// Every DRM client among the fdinfo files in `dir` (`/proc/self/fdinfo`).
pub fn read_fdinfo(dir: &Path) -> Vec<FdinfoClient> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    entries
        .flatten()
        .filter_map(|e| std::fs::read_to_string(e.path()).ok())
        .filter_map(|text| parse_fdinfo(&text))
        .collect()
}

/// Each client on `pdev` once, by client id: fds of one client carry the
/// same counters. Borrows engine names directly without cloning `FdinfoClient`.
fn clients_on<'a>(
    clients: impl IntoIterator<Item = &'a FdinfoClient>,
    pdev: &str,
) -> BTreeMap<u64, BTreeMap<&'a str, Engine>> {
    let mut by_id: BTreeMap<u64, BTreeMap<&'a str, Engine>> = BTreeMap::new();
    for c in clients
        .into_iter()
        .filter(|c| c.pdev.as_deref() == Some(pdev))
    {
        let engines = by_id.entry(c.client_id).or_default();
        for (name, e) in &c.engines {
            let previous = engines.entry(name.as_str()).or_insert(*e);
            // Duplicate descriptors are read at different instants. Keep
            // the furthest counter, with its matching clock-domain sample.
            if e.busy > previous.busy || (e.busy == previous.busy && e.total > previous.total) {
                *previous = *e;
            }
        }
    }
    by_id
}

/// The busiest engine's utilization on `pdev` between two samples taken
/// `elapsed_ns` apart, each client counted once.
pub fn fdinfo_utilization(
    before: &[FdinfoClient],
    after: &[FdinfoClient],
    pdev: &str,
    elapsed_ns: u64,
) -> Utilization {
    if elapsed_ns == 0 {
        return Utilization::Unavailable;
    }
    let before = clients_on(before.iter(), pdev);
    let after = clients_on(after.iter(), pdev);

    // Per engine name: busy delta summed over clients, and what it counts
    // against (wall time × capacity, or xe's total cycles).
    let mut busy: BTreeMap<&str, (u64, u64)> = BTreeMap::new();
    for (id, now) in &after {
        let was = before.get(id);
        for (&name, e) in now {
            let old = was.and_then(|c| c.get(name)).copied().unwrap_or_default();
            let delta = e.busy.saturating_sub(old.busy);
            let span = match e.total {
                Some(total) => total.saturating_sub(old.total.unwrap_or(0)),
                None => elapsed_ns.saturating_mul(e.capacity),
            };
            let slot = busy.entry(name).or_default();
            slot.0 = slot.0.saturating_add(delta);
            slot.1 = slot.1.max(span);
        }
    }

    busy.values()
        .filter(|&&(_, span)| span > 0)
        .map(|&(delta, span)| (u128::from(delta) * 100 / u128::from(span)).min(100) as u8)
        .max()
        .map_or(Utilization::Unavailable, Utilization::Percent)
}

/// One process's parsed DRM fdinfo clients (#6897).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FdinfoProcessSnapshot {
    pub pid: u32,
    pub name: String,
    pub clients: Vec<FdinfoClient>,
}

fn normalize_fdinfo_engine(name: &str, out: &mut EngineUtilization, pct: u8) {
    let slot = if name.eq_ignore_ascii_case("render")
        || name.eq_ignore_ascii_case("gfx")
        || name.eq_ignore_ascii_case("rcs")
        || name.eq_ignore_ascii_case("3d")
    {
        &mut out.render_3d
    } else if name.eq_ignore_ascii_case("compute") || name.eq_ignore_ascii_case("ccs") {
        &mut out.compute
    } else if name.eq_ignore_ascii_case("copy")
        || name.eq_ignore_ascii_case("dma")
        || name.eq_ignore_ascii_case("bcs")
        || name.eq_ignore_ascii_case("sdma")
    {
        &mut out.copy
    } else if name.eq_ignore_ascii_case("enc")
        || name.eq_ignore_ascii_case("vcn_enc")
        || name.eq_ignore_ascii_case("uvd_enc")
        || name.eq_ignore_ascii_case("enc_ll")
    {
        &mut out.video_encode
    } else if name.eq_ignore_ascii_case("dec")
        || name.eq_ignore_ascii_case("vcn_dec")
        || name.eq_ignore_ascii_case("uvd")
        || name.eq_ignore_ascii_case("jpeg")
    {
        &mut out.video_decode
    } else if name.eq_ignore_ascii_case("vcn_unified")
        || name.eq_ignore_ascii_case("vcn")
        || name.eq_ignore_ascii_case("video")
        || name.eq_ignore_ascii_case("vcs")
        || name.eq_ignore_ascii_case("video-enhance")
        || name.eq_ignore_ascii_case("vecs")
    {
        &mut out.video_unified
    } else {
        return;
    };
    *slot = Some(slot.map_or(pct, |cur| cur.max(pct)));
}

fn fdinfo_engine_breakdown_iter<'a>(
    before: impl IntoIterator<Item = &'a FdinfoClient>,
    after: impl IntoIterator<Item = &'a FdinfoClient>,
    pdev: &str,
    elapsed_ns: u64,
) -> (Utilization, EngineUtilization) {
    if elapsed_ns == 0 {
        return (Utilization::Unavailable, EngineUtilization::default());
    }
    let before = clients_on(before, pdev);
    let after = clients_on(after, pdev);

    let mut busy: BTreeMap<&str, (u64, u64)> = BTreeMap::new();
    for (id, now) in &after {
        let was = before.get(id);
        for (&name, e) in now {
            let old = was.and_then(|c| c.get(name)).copied().unwrap_or_default();
            let delta = e.busy.saturating_sub(old.busy);
            let span = match e.total {
                Some(total) => total.saturating_sub(old.total.unwrap_or(0)),
                None => elapsed_ns.saturating_mul(e.capacity),
            };
            let slot = busy.entry(name).or_default();
            slot.0 = slot.0.saturating_add(delta);
            slot.1 = slot.1.max(span);
        }
    }

    let mut engines = EngineUtilization::default();
    let mut max_pct: Option<u8> = None;
    for (name, &(delta, span)) in &busy {
        if span == 0 {
            continue;
        }
        let pct = (u128::from(delta) * 100 / u128::from(span)).min(100) as u8;
        max_pct = Some(max_pct.map_or(pct, |cur| cur.max(pct)));
        normalize_fdinfo_engine(name, &mut engines, pct);
    }
    (
        max_pct.map_or(Utilization::Unavailable, Utilization::Percent),
        engines,
    )
}

/// Per-engine normalized utilization breakdown from two DRM fdinfo snapshots.
pub fn fdinfo_engine_breakdown(
    before: &[FdinfoClient],
    after: &[FdinfoClient],
    pdev: &str,
    elapsed_ns: u64,
) -> (Utilization, EngineUtilization) {
    fdinfo_engine_breakdown_iter(before.iter(), after.iter(), pdev, elapsed_ns)
}

/// Deduplicated resident VRAM bytes for `clients` on `pdev`.
pub fn fdinfo_resident_vram(clients: &[FdinfoClient], pdev: &str) -> Option<u64> {
    let mut by_id: BTreeMap<u64, u64> = BTreeMap::new();
    for c in clients.iter().filter(|c| c.pdev.as_deref() == Some(pdev)) {
        if let Some(bytes) = c.vram_resident_bytes {
            let slot = by_id.entry(c.client_id).or_insert(0);
            *slot = (*slot).max(bytes);
        }
    }
    if by_id.is_empty() {
        None
    } else {
        Some(
            by_id
                .values()
                .copied()
                .fold(0u64, |acc, v| acc.saturating_add(v)),
        )
    }
}

/// Aggregated multi-process DRM fdinfo summary for one PCI device.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FdinfoDeviceSummary {
    pub total: Utilization,
    pub obs_percent: Option<u8>,
    pub engines: EngineUtilization,
    pub obs_vram_bytes: Option<u64>,
    pub top_processes: Vec<ProcessGpuUsage>,
}

/// Aggregate multi-process DRM fdinfo samples on `pdev` with `(pdev, client_id)`
/// deduplication per process and top-N process ranking.
pub fn aggregate_fdinfo_processes(
    before: &[FdinfoProcessSnapshot],
    after: &[FdinfoProcessSnapshot],
    pdev: &str,
    elapsed_ns: u64,
    self_pid: u32,
    max_top_processes: usize,
) -> FdinfoDeviceSummary {
    let (total, engines) = fdinfo_engine_breakdown_iter(
        before.iter().flat_map(|p| p.clients.iter()),
        after.iter().flat_map(|p| p.clients.iter()),
        pdev,
        elapsed_ns,
    );

    let before_by_pid: BTreeMap<u32, &[FdinfoClient]> = before
        .iter()
        .map(|p| (p.pid, p.clients.as_slice()))
        .collect();

    let mut obs_percent = None;
    let mut obs_vram_bytes = None;
    let mut top_processes = Vec::new();

    for proc_after in after {
        let proc_before = before_by_pid.get(&proc_after.pid).copied().unwrap_or(&[]);
        let (util, _) = fdinfo_engine_breakdown(proc_before, &proc_after.clients, pdev, elapsed_ns);
        let pct = match util {
            Utilization::Percent(p) => Some(p),
            Utilization::Unavailable => None,
        };
        let vram = fdinfo_resident_vram(&proc_after.clients, pdev);
        if pct.is_none() && vram.is_none() {
            continue;
        }
        let is_self = proc_after.pid == self_pid;
        if is_self {
            obs_percent = pct;
            obs_vram_bytes = vram;
        }
        top_processes.push(ProcessGpuUsage {
            pid: proc_after.pid,
            name: proc_after.name.clone(),
            percent: pct,
            vram_bytes: vram,
            is_self,
        });
    }

    top_processes.sort_by(|a, b| {
        b.percent
            .unwrap_or(0)
            .cmp(&a.percent.unwrap_or(0))
            .then_with(|| b.vram_bytes.unwrap_or(0).cmp(&a.vram_bytes.unwrap_or(0)))
            .then_with(|| b.is_self.cmp(&a.is_self))
            .then_with(|| a.pid.cmp(&b.pid))
    });
    top_processes.truncate(max_top_processes);

    FdinfoDeviceSummary {
        total,
        obs_percent,
        engines,
        obs_vram_bytes,
        top_processes,
    }
}

/// Extract field 22 (`starttime`) from `/proc/<pid>/stat`, safely handling
/// process names (`comm`) containing spaces or parentheses.
pub fn parse_proc_stat_starttime(stat_contents: &str) -> Option<u64> {
    let (_, after_comm) = stat_contents.rsplit_once(')')?;
    after_comm.split_whitespace().nth(19)?.parse().ok()
}

/// Fast symlink-target pre-filter for `/proc/<pid>/fd/<n>`: DRM char devices
/// always resolve under `/dev/dri/` (including `(deleted)` suffixes), avoiding
/// `stat()` syscalls on sockets, pipes, eventfds, and regular files.
pub fn is_drm_fd_link_target(target: &Path) -> bool {
    target.to_str().is_some_and(|s| s.starts_with("/dev/dri/"))
}

fn read_proc_comm_from(proc_pid_dir: &Path) -> Option<String> {
    let raw = std::fs::read_to_string(proc_pid_dir.join("comm")).ok()?;
    let trimmed = raw.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_owned())
}

fn read_proc_starttime(proc_pid_dir: &Path) -> Option<u64> {
    let raw = std::fs::read_to_string(proc_pid_dir.join("stat")).ok()?;
    parse_proc_stat_starttime(&raw)
}

#[derive(Debug, Clone)]
struct CachedPidEntry {
    starttime: Option<u64>,
    name: String,
    drm_fds: Vec<OsString>,
}

/// Stateful `/proc` DRM fdinfo scanner (#7445) that caches `(starttime, comm,
/// drm_fds)` per PID across 1 Hz ticks so steady-state ticks read only known
/// DRM `fdinfo` files, refreshing full `/proc` discovery every `rescan_interval`
/// ticks with `/dev/dri/` symlink pre-filtering before `stat()`.
pub struct ProcFdinfoScanner {
    rescan_interval: u64,
    tick: u64,
    external_readable: bool,
    cache: BTreeMap<u32, CachedPidEntry>,
}

impl Default for ProcFdinfoScanner {
    fn default() -> Self {
        Self::new(8)
    }
}

impl ProcFdinfoScanner {
    pub fn new(rescan_interval: u64) -> Self {
        Self {
            rescan_interval: rescan_interval.max(1),
            tick: 0,
            external_readable: false,
            cache: BTreeMap::new(),
        }
    }

    /// Number of PIDs currently tracked in the DRM fd cache.
    pub fn cached_pid_count(&self) -> usize {
        self.cache.len()
    }

    fn discover_pid(
        proc_dir: &Path,
        fallback_name: &str,
        prev_entry: Option<&CachedPidEntry>,
        is_drm_fd: &mut impl FnMut(&Path) -> bool,
    ) -> Option<(CachedPidEntry, Vec<FdinfoClient>)> {
        let fd_dir = proc_dir.join("fd");
        let entries = std::fs::read_dir(&fd_dir).ok()?;
        let fdinfo_dir = proc_dir.join("fdinfo");
        let mut drm_fds = Vec::new();
        let mut clients = Vec::new();
        for entry in entries.flatten() {
            let fd_path = entry.path();
            let Ok(target) = std::fs::read_link(&fd_path) else {
                continue;
            };
            if !is_drm_fd_link_target(&target) || !is_drm_fd(&fd_path) {
                continue;
            }
            let fd_name = entry.file_name();
            if let Ok(text) = std::fs::read_to_string(fdinfo_dir.join(&fd_name))
                && let Some(client) = parse_fdinfo(&text)
            {
                drm_fds.push(fd_name);
                clients.push(client);
            }
        }
        if drm_fds.is_empty() {
            return None;
        }
        let starttime = read_proc_starttime(proc_dir);
        let name = prev_entry
            .filter(|e| e.starttime == starttime && starttime.is_some())
            .map(|e| e.name.clone())
            .or_else(|| read_proc_comm_from(proc_dir))
            .unwrap_or_else(|| fallback_name.to_owned());
        Some((
            CachedPidEntry {
                starttime,
                name,
                drm_fds,
            },
            clients,
        ))
    }

    fn resolve_pid_dir(proc_root: &Path, pid: u32, self_pid: u32) -> std::path::PathBuf {
        if pid == self_pid {
            let self_dir = proc_root.join("self");
            if self_dir.exists() {
                return self_dir;
            }
        }
        proc_root.join(pid.to_string())
    }

    fn scan_discovery(
        &mut self,
        proc_root: &Path,
        self_pid: u32,
        scan_external: bool,
        is_same_uid: &mut impl FnMut(&Path) -> bool,
        is_drm_fd: &mut impl FnMut(&Path) -> bool,
    ) -> (Vec<FdinfoProcessSnapshot>, bool) {
        let mut new_cache = BTreeMap::new();
        let mut out = Vec::new();

        let self_dir = Self::resolve_pid_dir(proc_root, self_pid, self_pid);
        if let Some((entry, clients)) =
            Self::discover_pid(&self_dir, "obs", self.cache.get(&self_pid), is_drm_fd)
        {
            out.push(FdinfoProcessSnapshot {
                pid: self_pid,
                name: entry.name.clone(),
                clients,
            });
            new_cache.insert(self_pid, entry);
        }

        let mut scanned_external = false;
        if scan_external && let Ok(entries) = std::fs::read_dir(proc_root) {
            scanned_external = true;
            for entry in entries.flatten() {
                let name_os = entry.file_name();
                let Some(name_str) = name_os.to_str() else {
                    continue;
                };
                let Ok(pid) = name_str.parse::<u32>() else {
                    continue;
                };
                if pid == self_pid {
                    continue;
                }
                let proc_dir = entry.path();
                if !is_same_uid(&proc_dir) {
                    continue;
                }
                let fallback = format!("PID {pid}");
                if let Some((cached, clients)) =
                    Self::discover_pid(&proc_dir, &fallback, self.cache.get(&pid), is_drm_fd)
                {
                    out.push(FdinfoProcessSnapshot {
                        pid,
                        name: cached.name.clone(),
                        clients,
                    });
                    new_cache.insert(pid, cached);
                }
            }
        }
        self.external_readable = scanned_external;
        self.cache = new_cache;
        (out, scanned_external)
    }

    fn scan_steady(
        &mut self,
        proc_root: &Path,
        self_pid: u32,
        scan_external: bool,
        is_drm_fd: &mut impl FnMut(&Path) -> bool,
    ) -> (Vec<FdinfoProcessSnapshot>, bool) {
        let mut out = Vec::with_capacity(self.cache.len());
        let mut stale_pids = Vec::new();

        // If OBS itself had not opened its DRM fd yet on discovery tick, probe
        // only `/proc/self` so self telemetry starts promptly without rescanning
        // external PIDs.
        if let std::collections::btree_map::Entry::Vacant(vacant) = self.cache.entry(self_pid) {
            let self_dir = Self::resolve_pid_dir(proc_root, self_pid, self_pid);
            if let Some((entry, clients)) = Self::discover_pid(&self_dir, "obs", None, is_drm_fd) {
                out.push(FdinfoProcessSnapshot {
                    pid: self_pid,
                    name: entry.name.clone(),
                    clients,
                });
                vacant.insert(entry);
            }
        }

        for (&pid, entry) in &mut self.cache {
            if pid == self_pid && out.iter().any(|s| s.pid == self_pid) {
                continue;
            }
            if pid != self_pid && !scan_external {
                continue;
            }
            let proc_dir = Self::resolve_pid_dir(proc_root, pid, self_pid);
            if let Some(expected_start) = entry.starttime
                && read_proc_starttime(&proc_dir) != Some(expected_start)
            {
                stale_pids.push(pid);
                continue;
            }
            let fdinfo_dir = proc_dir.join("fdinfo");
            let mut clients = Vec::with_capacity(entry.drm_fds.len());
            entry.drm_fds.retain(|fd_name| {
                if let Ok(text) = std::fs::read_to_string(fdinfo_dir.join(fd_name))
                    && let Some(client) = parse_fdinfo(&text)
                {
                    clients.push(client);
                    true
                } else {
                    false
                }
            });
            if clients.is_empty() {
                stale_pids.push(pid);
            } else {
                out.push(FdinfoProcessSnapshot {
                    pid,
                    name: entry.name.clone(),
                    clients,
                });
            }
        }

        for pid in stale_pids {
            self.cache.remove(&pid);
        }
        (out, scan_external && self.external_readable)
    }

    /// Scan `<proc_root>` for DRM fdinfo clients, using cached `(starttime,
    /// comm, drm_fds)` on steady ticks and refreshing full discovery every
    /// `rescan_interval` ticks.
    pub fn scan(
        &mut self,
        proc_root: &Path,
        self_pid: u32,
        scan_external: bool,
        mut is_same_uid: impl FnMut(&Path) -> bool,
        mut is_drm_fd: impl FnMut(&Path) -> bool,
    ) -> (Vec<FdinfoProcessSnapshot>, bool) {
        let do_discovery = self.tick == 0 || self.tick.is_multiple_of(self.rescan_interval);
        self.tick = self.tick.wrapping_add(1);
        if do_discovery {
            self.scan_discovery(
                proc_root,
                self_pid,
                scan_external,
                &mut is_same_uid,
                &mut is_drm_fd,
            )
        } else {
            self.scan_steady(proc_root, self_pid, scan_external, &mut is_drm_fd)
        }
    }
}
