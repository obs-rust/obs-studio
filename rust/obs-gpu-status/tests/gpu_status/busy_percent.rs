//! Tier 1 tests for obs-rust/obs-studio#1024: amdgpu's `gpu_busy_percent`.
//! New code with no C original, so Tiers 2 and 3 do not apply.

#![cfg(unix)]

use std::fs;
use std::path::{Path, PathBuf};

use obs_gpu_status::{Utilization, amdgpu_busy_percent};

struct Tree(PathBuf);

impl Drop for Tree {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn tree(name: &str) -> Tree {
    let p = std::env::temp_dir().join(format!("obs-gpu-busy-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&p);
    fs::create_dir_all(&p).unwrap();
    Tree(p)
}

/// A card at `pci` laid out as sysfs does; `busy` is its `gpu_busy_percent`
/// contents, or `None` for a driver without the file.
fn card(root: &Path, pci: &str, card: &str, busy: Option<&str>) {
    let dev = root.join("sys/devices/pci0000:00").join(pci);
    let dir = dev.join("drm").join(card);
    fs::create_dir_all(&dir).unwrap();
    if let Some(busy) = busy {
        fs::write(dev.join("gpu_busy_percent"), busy).unwrap();
    }
    std::os::unix::fs::symlink(format!("../../../{pci}"), dir.join("device")).unwrap();
    let class = root.join("sys/class/drm");
    fs::create_dir_all(&class).unwrap();
    std::os::unix::fs::symlink(
        format!("../../devices/pci0000:00/{pci}/drm/{card}"),
        class.join(card),
    )
    .unwrap();
}

#[test]
fn reads_the_render_adapters_card() {
    let t = tree("pick");
    card(&t.0, "0000:2b:00.0", "card0", Some("87\n"));
    card(&t.0, "0000:2c:00.0", "card1", Some("12\n"));
    assert_eq!(
        amdgpu_busy_percent(&t.0, "0000:2c:00.0"),
        Utilization::Percent(12)
    );
    assert_eq!(
        amdgpu_busy_percent(&t.0, "0000:2b:00.0"),
        Utilization::Percent(87)
    );
}

#[test]
fn missing_file_is_unavailable() {
    let t = tree("missing");
    card(&t.0, "0000:2b:00.0", "card0", None);
    assert_eq!(
        amdgpu_busy_percent(&t.0, "0000:2b:00.0"),
        Utilization::Unavailable
    );
}

#[test]
fn unknown_adapter_is_unavailable() {
    let t = tree("unknown");
    card(&t.0, "0000:2b:00.0", "card0", Some("50\n"));
    assert_eq!(
        amdgpu_busy_percent(&t.0, "0000:99:00.0"),
        Utilization::Unavailable
    );
}

#[test]
fn garbage_or_out_of_range_is_unavailable() {
    let t = tree("garbage");
    card(&t.0, "0000:2b:00.0", "card0", Some("busy\n"));
    card(&t.0, "0000:2c:00.0", "card1", Some("101\n"));
    assert_eq!(
        amdgpu_busy_percent(&t.0, "0000:2b:00.0"),
        Utilization::Unavailable
    );
    assert_eq!(
        amdgpu_busy_percent(&t.0, "0000:2c:00.0"),
        Utilization::Unavailable
    );
}

#[test]
fn suspended_amdgpu_reports_zero_without_waking_d3cold() {
    let t = tree("suspended");
    card(&t.0, "0000:01:00.0", "card0", Some("99\n"));
    let power = t.0.join("sys/devices/pci0000:00/0000:01:00.0/power");
    fs::create_dir_all(&power).unwrap();
    fs::write(power.join("runtime_status"), "suspended\n").unwrap();
    // Must honor runtime_status == "suspended" and report 0% instead of reading 99.
    assert_eq!(
        obs_gpu_status::amdgpu_busy_percent(&t.0, "0000:01:00.0"),
        Utilization::Percent(0)
    );
    assert_eq!(
        obs_gpu_status::read_amdgpu_metrics(&t.0, "0000:01:00.0"),
        None
    );
}

#[test]
fn parses_amdgpu_metrics_v1_v2_v3_headers() {
    // v1.3 dGPU table: gfx@16, umc@18, mm@20.
    let mut v1 = vec![0u8; 32];
    v1[0..2].copy_from_slice(&32u16.to_le_bytes());
    v1[2] = 1; // format_revision
    v1[3] = 3; // content_revision
    v1[16..18].copy_from_slice(&73u16.to_le_bytes()); // gfx
    v1[18..20].copy_from_slice(&41u16.to_le_bytes()); // umc
    v1[20..22].copy_from_slice(&28u16.to_le_bytes()); // mm/vcn
    let m1 = obs_gpu_status::parse_amdgpu_metrics(&v1).expect("v1 metrics");
    assert_eq!(m1.format_revision, 1);
    assert_eq!(m1.gfx_activity, Some(73));
    assert_eq!(m1.umc_activity, Some(41));
    assert_eq!(m1.mm_activity, Some(28));

    // v2.2 APU table: gfx@28, mm@30 (centi-percent 5500 -> 55%).
    let mut v2 = vec![0u8; 40];
    v2[0..2].copy_from_slice(&40u16.to_le_bytes());
    v2[2] = 2;
    v2[3] = 2;
    v2[28..30].copy_from_slice(&5500u16.to_le_bytes());
    v2[30..32].copy_from_slice(&0xFFFFu16.to_le_bytes()); // N/A
    let m2 = obs_gpu_status::parse_amdgpu_metrics(&v2).expect("v2 metrics");
    assert_eq!(m2.format_revision, 2);
    assert_eq!(m2.gfx_activity, Some(55));
    assert_eq!(m2.mm_activity, None);

    // v3.0 APU table: gfx@42, mm@44.
    let mut v3 = vec![0u8; 48];
    v3[0..2].copy_from_slice(&48u16.to_le_bytes());
    v3[2] = 3;
    v3[3] = 0;
    v3[42..44].copy_from_slice(&64u16.to_le_bytes());
    v3[44..46].copy_from_slice(&19u16.to_le_bytes());
    let m3 = obs_gpu_status::parse_amdgpu_metrics(&v3).expect("v3 metrics");
    assert_eq!(m3.format_revision, 3);
    assert_eq!(m3.gfx_activity, Some(64));
    assert_eq!(m3.mm_activity, Some(19));
}
