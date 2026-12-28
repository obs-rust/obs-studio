//! Tier 1 tests for obs-rust/obs-studio#1023: DRM fdinfo parsers. New code
//! with no C original, so Tiers 2 and 3 do not apply. Fixture texts follow
//! docs.kernel.org/gpu/drm-usage-stats.html and each driver's own keys.

use std::fs;
use std::path::PathBuf;

use obs_gpu_status::Utilization;
use obs_gpu_status::fdinfo::{fdinfo_utilization, parse_fdinfo, read_fdinfo};

const I915_PDEV: &str = "0000:00:02.0";
const AMD_PDEV: &str = "0000:2b:00.0";

fn i915(client: u64, render_ns: u64, video_ns: u64) -> String {
    format!(
        "pos:\t0\nflags:\t02100002\nmnt_id:\t26\nino:\t1063\n\
         drm-driver:\ti915\ndrm-pdev:\t{I915_PDEV}\ndrm-client-id:\t{client}\n\
         drm-engine-render:\t{render_ns} ns\ndrm-engine-copy:\t0 ns\n\
         drm-engine-video:\t{video_ns} ns\ndrm-engine-capacity-video:\t2\n\
         drm-engine-video-enhance:\t0 ns\n"
    )
}

fn xe(client: u64, rcs: u64, rcs_total: u64) -> String {
    format!(
        "drm-driver:\txe\ndrm-pdev:\t0000:03:00.0\ndrm-client-id:\t{client}\n\
         drm-total-system:\t0\ndrm-cycles-rcs:\t{rcs}\ndrm-total-cycles-rcs:\t{rcs_total}\n\
         drm-cycles-bcs:\t0\ndrm-total-cycles-bcs:\t{rcs_total}\n"
    )
}

fn amdgpu(client: u64, gfx_ns: u64) -> String {
    format!(
        "pos:\t0\nflags:\t02100002\ndrm-driver:\tamdgpu\ndrm-pdev:\t{AMD_PDEV}\n\
         drm-client-id:\t{client}\ndrm-memory-vram:\t4096 KiB\n\
         drm-engine-gfx:\t{gfx_ns} ns\ndrm-engine-compute:\t0 ns\n"
    )
}

#[test]
fn parses_i915_keys() {
    let c = parse_fdinfo(&i915(7, 100, 50)).unwrap();
    assert_eq!(c.driver, "i915");
    assert_eq!(c.pdev.as_deref(), Some(I915_PDEV));
    assert_eq!(c.client_id, 7);
    assert_eq!(c.engines["render"].busy, 100);
    assert_eq!(c.engines["render"].capacity, 1);
    assert_eq!(c.engines["video"].capacity, 2);
    assert_eq!(c.engines["video"].total, None);
    assert!(c.engines.contains_key("video-enhance"));
}

#[test]
fn parses_xe_cycles() {
    let c = parse_fdinfo(&xe(3, 500, 1000)).unwrap();
    assert_eq!(c.driver, "xe");
    assert_eq!(c.engines["rcs"].busy, 500);
    assert_eq!(c.engines["rcs"].total, Some(1000));
}

#[test]
fn parses_amdgpu_and_ignores_memory_keys() {
    let c = parse_fdinfo(&amdgpu(9, 42)).unwrap();
    assert_eq!(c.driver, "amdgpu");
    assert_eq!(c.engines["gfx"].busy, 42);
    assert_eq!(c.engines.len(), 2);
}

#[test]
fn non_drm_or_idless_fdinfo_is_none() {
    assert_eq!(parse_fdinfo("pos:\t0\nflags:\t02\nmnt_id:\t26\n"), None);
    assert_eq!(
        parse_fdinfo("drm-driver:\ti915\ndrm-engine-render:\t1 ns\n"),
        None
    );
}

#[test]
fn busiest_engine_over_elapsed_time() {
    let before = [parse_fdinfo(&i915(7, 0, 0)).unwrap()];
    // render busy 250 ms of 1 s; video 1 s on a two-engine class: 50 %.
    let after = [parse_fdinfo(&i915(7, 250_000_000, 1_000_000_000)).unwrap()];
    assert_eq!(
        fdinfo_utilization(&before, &after, I915_PDEV, 1_000_000_000),
        Utilization::Percent(50)
    );
}

#[test]
fn two_fds_of_one_client_count_once() {
    let before = [
        parse_fdinfo(&amdgpu(9, 0)).unwrap(),
        parse_fdinfo(&amdgpu(9, 0)).unwrap(),
    ];
    let after = [
        parse_fdinfo(&amdgpu(9, 300_000_000)).unwrap(),
        parse_fdinfo(&amdgpu(9, 300_000_000)).unwrap(),
    ];
    assert_eq!(
        fdinfo_utilization(&before, &after, AMD_PDEV, 1_000_000_000),
        Utilization::Percent(30)
    );
}

#[test]
fn clients_add_up_and_cap_at_100() {
    let before = [
        parse_fdinfo(&amdgpu(1, 0)).unwrap(),
        parse_fdinfo(&amdgpu(2, 0)).unwrap(),
    ];
    let after = [
        parse_fdinfo(&amdgpu(1, 200_000_000)).unwrap(),
        parse_fdinfo(&amdgpu(2, 100_000_000)).unwrap(),
    ];
    assert_eq!(
        fdinfo_utilization(&before, &after, AMD_PDEV, 1_000_000_000),
        Utilization::Percent(30)
    );
    let after = [parse_fdinfo(&amdgpu(1, 2_000_000_000)).unwrap()];
    assert_eq!(
        fdinfo_utilization(&before[..1], &after, AMD_PDEV, 1_000_000_000),
        Utilization::Percent(100)
    );
}

#[test]
fn xe_uses_cycles_against_total_cycles() {
    let before = [parse_fdinfo(&xe(3, 1000, 10_000)).unwrap()];
    let after = [parse_fdinfo(&xe(3, 1750, 11_000)).unwrap()];
    assert_eq!(
        fdinfo_utilization(&before, &after, "0000:03:00.0", 1_000_000_000),
        Utilization::Percent(75)
    );
}

#[test]
fn other_device_or_no_clients_is_unavailable() {
    let before = [parse_fdinfo(&amdgpu(9, 0)).unwrap()];
    let after = [parse_fdinfo(&amdgpu(9, 500_000_000)).unwrap()];
    assert_eq!(
        fdinfo_utilization(&before, &after, I915_PDEV, 1_000_000_000),
        Utilization::Unavailable
    );
    assert_eq!(
        fdinfo_utilization(&[], &[], AMD_PDEV, 1_000_000_000),
        Utilization::Unavailable
    );
}

#[test]
fn new_client_counts_from_zero_and_zero_elapsed_is_unavailable() {
    let after = [parse_fdinfo(&amdgpu(4, 100_000_000)).unwrap()];
    assert_eq!(
        fdinfo_utilization(&[], &after, AMD_PDEV, 1_000_000_000),
        Utilization::Percent(10)
    );
    assert_eq!(
        fdinfo_utilization(&after, &after, AMD_PDEV, 0),
        Utilization::Unavailable
    );
}

#[test]
fn reads_drm_clients_from_a_directory() {
    let dir = std::env::temp_dir().join(format!("obs-gpu-fdinfo-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("0"), "pos:\t0\nflags:\t02\n").unwrap();
    fs::write(dir.join("5"), i915(7, 1, 0)).unwrap();
    fs::write(dir.join("6"), i915(7, 1, 0)).unwrap();
    fs::write(dir.join("9"), amdgpu(2, 1)).unwrap();
    let mut ids: Vec<u64> = read_fdinfo(&dir).iter().map(|c| c.client_id).collect();
    ids.sort_unstable();
    let _ = fs::remove_dir_all(PathBuf::from(&dir));
    assert_eq!(ids, [2, 7, 7]);
}

#[test]
fn cycle_and_time_counters_do_not_mix_units_or_depend_on_line_order() {
    let header = "drm-driver: xe\ndrm-client-id: 7\ndrm-pdev: 0000:03:00.0\n";
    let time = "drm-engine-rcs: 900000000 ns\n";
    let cycles = "drm-cycles-rcs: 250\ndrm-total-cycles-rcs: 1000\n";
    let first = parse_fdinfo(&format!("{header}{time}{cycles}")).unwrap();
    let last = parse_fdinfo(&format!("{header}{cycles}{time}")).unwrap();
    assert_eq!(first, last);
    assert_eq!(first.engines["rcs"].busy, 250);
    assert_eq!(first.engines["rcs"].total, Some(1000));
}

#[test]
fn cycles_without_total_do_not_count_as_nanoseconds() {
    let header = "drm-driver: test\ndrm-client-id: 7\ndrm-pdev: 0000:03:00.0\n";
    let parsed = parse_fdinfo(&format!("{header}drm-cycles-rcs: 900000000\n")).unwrap();
    assert_eq!(
        fdinfo_utilization(&[], &[parsed], "0000:03:00.0", 1_000_000_000),
        Utilization::Unavailable
    );
    let parsed = parse_fdinfo(&format!(
        "{header}drm-engine-rcs: 200000000 ns\ndrm-cycles-rcs: 900000000\n"
    ))
    .unwrap();
    assert_eq!(
        fdinfo_utilization(&[], &[parsed], "0000:03:00.0", 1_000_000_000),
        Utilization::Percent(20)
    );
}

#[test]
fn duplicated_fds_use_the_latest_counter_snapshot() {
    // /proc fdinfo is read one file at a time. Two dup'ed descriptors can
    // show different points of the same client's advancing counters.
    let before = [
        parse_fdinfo(&amdgpu(9, 0)).unwrap(),
        parse_fdinfo(&amdgpu(9, 100_000_000)).unwrap(),
    ];
    let after = [
        parse_fdinfo(&amdgpu(9, 300_000_000)).unwrap(),
        parse_fdinfo(&amdgpu(9, 500_000_000)).unwrap(),
    ];
    let expected = Utilization::Percent(40);
    assert_eq!(
        fdinfo_utilization(&before, &after, AMD_PDEV, 1_000_000_000),
        expected
    );
    let mut reversed = after.clone();
    reversed.reverse();
    assert_eq!(
        fdinfo_utilization(&before, &reversed, AMD_PDEV, 1_000_000_000),
        expected
    );
}

#[test]
fn normalizes_amdgpu_i915_xe_engines_and_vcn_unified_plus_vram() {
    use obs_gpu_status::backend::EngineUtilization;
    use obs_gpu_status::fdinfo::{fdinfo_engine_breakdown, fdinfo_resident_vram};

    let amd_before = parse_fdinfo(&format!(
        "drm-driver:\tamdgpu\ndrm-pdev:\t{AMD_PDEV}\ndrm-client-id:\t11\n\
         drm-resident-vram:\t512 MiB\n\
         drm-engine-gfx:\t0 ns\ndrm-engine-vcn_unified:\t0 ns\ndrm-engine-dma:\t0 ns\n"
    ))
    .unwrap();
    let amd_after = parse_fdinfo(&format!(
        "drm-driver:\tamdgpu\ndrm-pdev:\t{AMD_PDEV}\ndrm-client-id:\t11\n\
         drm-resident-vram:\t512 MiB\n\
         drm-engine-gfx:\t700000000 ns\ndrm-engine-vcn_unified:\t350000000 ns\ndrm-engine-dma:\t100000000 ns\n"
    ))
    .unwrap();
    let (whole, engines) = fdinfo_engine_breakdown(
        &[amd_before],
        std::slice::from_ref(&amd_after),
        AMD_PDEV,
        1_000_000_000,
    );
    assert_eq!(whole, Utilization::Percent(70));
    assert_eq!(
        engines,
        EngineUtilization {
            render_3d: Some(70),
            compute: None,
            video_encode: None,
            video_decode: None,
            video_unified: Some(35),
            copy: Some(10),
            tiler: None,
        }
    );
    // Duplicate fds for client 11 deduplicate VRAM instead of doubling.
    assert_eq!(
        fdinfo_resident_vram(&[amd_after.clone(), amd_after], AMD_PDEV),
        Some(512 * 1024 * 1024)
    );

    // Intel xe cycles + video class.
    let xe_before = parse_fdinfo(
        "drm-driver:\txe\ndrm-pdev:\t0000:03:00.0\ndrm-client-id:\t5\n\
         drm-cycles-rcs:\t100\ndrm-total-cycles-rcs:\t1000\n\
         drm-cycles-vcs:\t0\ndrm-total-cycles-vcs:\t1000\n",
    )
    .unwrap();
    let xe_after = parse_fdinfo(
        "drm-driver:\txe\ndrm-pdev:\t0000:03:00.0\ndrm-client-id:\t5\n\
         drm-cycles-rcs:\t500\ndrm-total-cycles-rcs:\t2000\n\
         drm-cycles-vcs:\t250\ndrm-total-cycles-vcs:\t2000\n",
    )
    .unwrap();
    let (xe_whole, xe_eng) =
        fdinfo_engine_breakdown(&[xe_before], &[xe_after], "0000:03:00.0", 1_000_000_000);
    assert_eq!(xe_whole, Utilization::Percent(40));
    assert_eq!(xe_eng.render_3d, Some(40));
    assert_eq!(xe_eng.video_unified, Some(25));
}

#[test]
fn aggregates_multi_process_fdinfo_with_dedup_and_top_consumers() {
    use obs_gpu_status::fdinfo::{FdinfoProcessSnapshot, aggregate_fdinfo_processes};

    let before = vec![
        FdinfoProcessSnapshot {
            pid: 100,
            name: "obs".into(),
            clients: vec![
                parse_fdinfo(&amdgpu(1, 0)).unwrap(),
                parse_fdinfo(&amdgpu(1, 0)).unwrap(),
            ],
        },
        FdinfoProcessSnapshot {
            pid: 200,
            name: "Hyprland".into(),
            clients: vec![parse_fdinfo(&amdgpu(2, 0)).unwrap()],
        },
    ];
    let after = vec![
        FdinfoProcessSnapshot {
            pid: 100,
            name: "obs".into(),
            clients: vec![
                parse_fdinfo(&amdgpu(1, 550_000_000)).unwrap(),
                parse_fdinfo(&amdgpu(1, 550_000_000)).unwrap(),
            ],
        },
        FdinfoProcessSnapshot {
            pid: 200,
            name: "Hyprland".into(),
            clients: vec![parse_fdinfo(&amdgpu(2, 200_000_000)).unwrap()],
        },
    ];
    let summary = aggregate_fdinfo_processes(&before, &after, AMD_PDEV, 1_000_000_000, 100, 5);
    assert_eq!(summary.total, Utilization::Percent(75));
    assert_eq!(summary.obs_percent, Some(55));
    assert_eq!(summary.obs_vram_bytes, Some(4096 * 1024));
    assert_eq!(summary.top_processes.len(), 2);
    assert_eq!(summary.top_processes[0].pid, 100);
    assert!(summary.top_processes[0].is_self);
    assert_eq!(summary.top_processes[1].pid, 200);
    assert_eq!(summary.top_processes[1].percent, Some(20));
}

#[test]
fn parse_proc_stat_starttime_handles_spaces_and_parens_in_comm() {
    use obs_gpu_status::fdinfo::parse_proc_stat_starttime;

    let stat = "1234 (Web Content (1)) S 100 100 100 0 -1 4194304 10 0 0 0 1 2 0 0 20 0 4 0 98765432 1000 50";
    assert_eq!(parse_proc_stat_starttime(stat), Some(98_765_432));
    assert_eq!(parse_proc_stat_starttime("malformed"), None);
}

#[cfg(unix)]
#[test]
fn proc_fdinfo_scanner_prefilters_and_caches_across_200_pids_100_fds() {
    use std::os::unix::fs::symlink;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use obs_gpu_status::fdinfo::ProcFdinfoScanner;

    static NEXT_TMP: AtomicUsize = AtomicUsize::new(0);
    let root: PathBuf = std::env::temp_dir().join(format!(
        "obs_gpu_status_proc_fixture_{}_{}",
        std::process::id(),
        NEXT_TMP.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();

    let make_stat = |pid: u32, comm: &str, start: u64| {
        format!("{pid} ({comm}) S 1 1 1 0 -1 0 0 0 0 0 0 0 0 0 20 0 1 0 {start} 0 0")
    };
    let drm_fdinfo = |cid: u64, busy_ns: u64| {
        format!(
            "pos:\t0\ndrm-driver:\tamdgpu\ndrm-pdev:\t{AMD_PDEV}\ndrm-client-id:\t{cid}\ndrm-engine-gfx:\t{busy_ns} ns\n"
        )
    };

    // Populate 200 PIDs x 100 non-DRM fds (20,000 non-DRM fds), plus 2 DRM fds
    // (PID 100 = self, PID 200 = external compositor).
    for pid in 100u32..300 {
        let pdir = root.join(pid.to_string());
        let fd_dir = pdir.join("fd");
        let fdinfo_dir = pdir.join("fdinfo");
        std::fs::create_dir_all(&fd_dir).unwrap();
        std::fs::create_dir_all(&fdinfo_dir).unwrap();
        std::fs::write(pdir.join("comm"), format!("proc-{pid}\n")).unwrap();
        std::fs::write(
            pdir.join("stat"),
            make_stat(pid, "proc", u64::from(pid) * 10),
        )
        .unwrap();
        for fd in 0u32..100 {
            symlink(format!("socket:[{pid}{fd}]"), fd_dir.join(fd.to_string())).unwrap();
        }
        if pid == 100 || pid == 200 {
            symlink("/dev/dri/renderD128", fd_dir.join("100")).unwrap();
            std::fs::write(fdinfo_dir.join("100"), drm_fdinfo(u64::from(pid), 100_000)).unwrap();
        }
    }

    let mut scanner = ProcFdinfoScanner::new(8);
    let mut uid_checks = 0usize;
    let mut stat_checks = 0usize;

    // Tick 0 (discovery): 20,000 non-DRM fds are rejected by readlink prefix
    // without calling stat (is_drm_fd); only the 2 DRM fds reach is_drm_fd.
    let (snaps0, scanned0) = scanner.scan(
        &root,
        100,
        true,
        |_| {
            uid_checks += 1;
            true
        },
        |_| {
            stat_checks += 1;
            true
        },
    );
    assert!(scanned0);
    assert_eq!(snaps0.len(), 2);
    assert_eq!(scanner.cached_pid_count(), 2);
    assert_eq!(
        stat_checks, 2,
        "readlink /dev/dri/ pre-filter must skip stat() on all 20,000 non-DRM fds"
    );

    // Steady-state ticks 1..7: zero /proc enumeration, zero uid checks, zero fd stat()s!
    uid_checks = 0;
    stat_checks = 0;
    std::fs::write(root.join("200/fdinfo/100"), drm_fdinfo(200, 600_000_000)).unwrap();
    let (snaps1, scanned1) = scanner.scan(
        &root,
        100,
        true,
        |_| {
            uid_checks += 1;
            true
        },
        |_| {
            stat_checks += 1;
            true
        },
    );
    assert!(scanned1);
    assert_eq!(snaps1.len(), 2);
    assert_eq!(uid_checks, 0, "steady tick must not walk /proc");
    assert_eq!(stat_checks, 0, "steady tick must not stat() any fd");
    let pid200 = snaps1.iter().find(|s| s.pid == 200).unwrap();
    assert_eq!(pid200.clients[0].engines["gfx"].busy, 600_000_000);

    // PID reuse: changing starttime on PID 200 invalidates its cached entry immediately.
    std::fs::write(root.join("200/stat"), make_stat(200, "reused", 999_999)).unwrap();
    let (snaps2, _) = scanner.scan(&root, 100, true, |_| true, |_| true);
    assert_eq!(snaps2.len(), 1);
    assert_eq!(snaps2[0].pid, 100);
    assert_eq!(scanner.cached_pid_count(), 1);

    let _ = std::fs::remove_dir_all(&root);
}
