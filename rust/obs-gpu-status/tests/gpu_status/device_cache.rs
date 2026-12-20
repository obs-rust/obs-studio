//! The GPU list is probed once, and a prefetch at launch takes the probe
//! (`nvidia-smi`, tens of milliseconds) off the first report's path.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use obs_gpu_status::{DeviceCache, GpuDevice, Vendor};

fn one_gpu() -> Vec<GpuDevice> {
    vec![GpuDevice {
        vendor: Vendor::Nvidia,
        device_id: Some("2504".into()),
        name: Some("NVIDIA GeForce RTX 3060".into()),
        render_node: true,
    }]
}

#[test]
fn devices_are_probed_once() {
    let cache = DeviceCache::new();
    let calls = AtomicUsize::new(0);
    for _ in 0..3 {
        let devices = cache.get(|| {
            calls.fetch_add(1, Ordering::SeqCst);
            one_gpu()
        });
        assert_eq!(devices.len(), 1);
    }
    assert_eq!(calls.load(Ordering::SeqCst), 1);
}

static PREFETCHED: DeviceCache = DeviceCache::new();
static SLOW_PROBES: AtomicUsize = AtomicUsize::new(0);

fn slow_probe() -> Vec<GpuDevice> {
    SLOW_PROBES.fetch_add(1, Ordering::SeqCst);
    std::thread::sleep(Duration::from_millis(100));
    one_gpu()
}

#[test]
fn a_report_during_the_prefetch_waits_for_it_instead_of_probing_again() {
    PREFETCHED.prefetch(slow_probe);
    let devices = PREFETCHED.get(|| panic!("the prefetch is already probing"));
    assert_eq!(devices.len(), 1);
    assert_eq!(devices[0].name.as_deref(), Some("NVIDIA GeForce RTX 3060"));
    assert_eq!(SLOW_PROBES.load(Ordering::SeqCst), 1);
}

/// Set in the child copy of this binary that
/// [`nvidia_smi_runs_once_per_process`] starts: the directory with the fake
/// `nvidia-smi` and its call log.
#[cfg(target_os = "linux")]
const PROBE_CHILD_ENV: &str = "OBS_GPU_STATUS_NVIDIA_SMI_PROBE_DIR";

/// `nvidia-smi` runs once per process, not once more on the sampling
/// thread (obs-rust/obs-studio#7381: a fork from `obs-gpu-usage` hung OBS
/// under valgrind). A fake `nvidia-smi` on `PATH` logs each call; the
/// startup prefetch, a report and the sampling thread's backend (run
/// synchronously, so no wait) run in a child copy of this binary, so `PATH`
/// and the process-wide caches are its own.
#[cfg(target_os = "linux")]
#[test]
fn nvidia_smi_runs_once_per_process() {
    use std::ffi::CStr;
    use std::path::PathBuf;

    use obs_gpu_status::RenderHint;
    use obs_gpu_status::ffi::{
        obs_gpu_status_free, obs_gpu_status_prefetch, obs_gpu_status_report,
    };
    use obs_gpu_status::platform::telemetry_backend;

    fn calls(dir: &std::path::Path) -> usize {
        std::fs::read_to_string(dir.join("calls"))
            .map(|s| s.lines().count())
            .unwrap_or(0)
    }

    if let Some(dir) = std::env::var_os(PROBE_CHILD_ENV).map(PathBuf::from) {
        // The child: what the frontend does at start, then sampling.
        obs_gpu_status_prefetch();
        let mut state = -1;
        // SAFETY: a C string and a local int.
        let json =
            unsafe { obs_gpu_status_report(c"NVIDIA GeForce RTX 3060".as_ptr(), 0, &mut state) };
        // SAFETY: NUL-terminated and still ours.
        let text = unsafe { CStr::from_ptr(json) }
            .to_string_lossy()
            .into_owned();
        // SAFETY: from obs_gpu_status_report, freed once.
        unsafe { obs_gpu_status_free(json) };
        assert!(
            text.contains("\"name\":\"NVIDIA Fake Probe GPU\""),
            "the report lists the device nvidia-smi found: {text}"
        );
        // The sampling thread's work, run here so the test knows it ran:
        // the host backend that `obs-gpu-usage` builds, its adapter
        // resolution, and several samples (each reads the NVIDIA names).
        let mut backend = telemetry_backend();
        let adapter = backend.resolve_active_adapter(RenderHint {
            render_node: None,
            adapter_index: None,
            renderer_name: None,
        });
        let mut sampled = 0;
        for _ in 0..3 {
            let _frame = backend.sample(&adapter);
            sampled += 1;
        }
        assert_eq!(sampled, 3, "the sampler ran");
        assert!(
            backend
                .enumerate_gpus()
                .iter()
                .any(|d| d.name.as_deref() == Some("NVIDIA Fake Probe GPU")),
            "the sampler sees the device the startup probe found"
        );
        assert_eq!(
            calls(&dir),
            1,
            "nvidia-smi ran again after the startup probe"
        );
        return;
    }

    let dir = std::env::temp_dir().join(format!("obs-gpu-status-smi-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let fake = dir.join("nvidia-smi");
    std::fs::write(
        &fake,
        "#!/bin/sh\necho call >> \"$(dirname \"$0\")/calls\"\necho 'NVIDIA Fake Probe GPU, 0x250410DE'\n",
    )
    .unwrap();
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    let path = std::env::var_os("PATH").unwrap_or_default();
    let mut paths = vec![dir.clone()];
    paths.extend(std::env::split_paths(&path));
    let out = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "device_cache::nvidia_smi_runs_once_per_process",
            "--nocapture",
            "--test-threads=1",
        ])
        .env(PROBE_CHILD_ENV, &dir)
        .env("PATH", std::env::join_paths(paths).unwrap())
        .output()
        .unwrap();
    let probes = calls(&dir);
    let _ = std::fs::remove_dir_all(&dir);
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains("1 passed"),
        "child did not run the case: {stdout}{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(
        out.status.success(),
        "{probes} nvidia-smi runs:\n{stdout}{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(probes, 1);
}
