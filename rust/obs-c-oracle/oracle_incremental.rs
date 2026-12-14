//! Incremental C compilation, content-preserving extracts, and archive reuse
//! for `rust/obs-c-oracle/build.rs` (#6580).
#![allow(
    dead_code,
    unused_variables,
    reason = "build.rs and unit tests exercise different subsets"
)]

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TuEntry {
    pub obj_path: PathBuf,
    pub deps: Vec<(PathBuf, String)>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TuState {
    pub config_fingerprint: String,
    pub archived_sources_hash: String,
    pub entries: BTreeMap<PathBuf, TuEntry>,
}

#[derive(Debug, PartialEq, Eq)]
pub struct IncrementalPlan {
    pub reusable: BTreeMap<PathBuf, PathBuf>,
    pub dirty: Vec<PathBuf>,
    pub archive_reuse_valid: bool,
}

#[derive(Debug, Clone)]
pub struct Hasher128 {
    _state: [u64; 2],
}

impl Hasher128 {
    pub fn new() -> Self {
        todo!("RED stub: initialize 128-bit FNV-1a hasher")
    }

    pub fn mix_bytes(&mut self, bytes: &[u8]) {
        todo!("RED stub: mix length-prefixed bytes")
    }

    pub fn mix_str(&mut self, text: &str) {
        self.mix_bytes(text.as_bytes());
    }

    pub fn finish_hex(&self) -> String {
        todo!("RED stub: format 32-char lowercase hex digest")
    }
}

pub fn write_if_changed(path: &Path, content: &[u8]) -> std::io::Result<bool> {
    todo!("RED stub: preserve file mtime when bytes match")
}

pub fn hash_file_contents(path: &Path) -> Option<String> {
    todo!("RED stub: hash file contents")
}

pub fn hash_sources_list(sources: &[PathBuf]) -> String {
    todo!("RED stub: hash sorted source list")
}

pub fn hash_include_layout(roots: &[PathBuf]) -> String {
    todo!("RED stub: hash sorted .h/.inc header layout")
}

pub fn hash_tree_files(roots: &[PathBuf], extensions: &[&str]) -> String {
    todo!("RED stub: hash tree files for secondary static archives")
}

pub fn depfile_path_for_object(obj_path: &Path) -> PathBuf {
    todo!("RED stub: derive .d path next to .o")
}

pub fn parse_depfile(content: &str, base_dir: &Path) -> Option<Vec<PathBuf>> {
    todo!("RED stub: parse GNU Make -MMD depfile")
}

pub fn archive_outputs_exist(out_dir: &Path, lib_name: &str, is_msvc_env: bool) -> bool {
    todo!("RED stub: check lib<name>.a and optional <name>.lib")
}

pub fn whole_archive_is_fresh(
    out_dir: &Path,
    lib_name: &str,
    expected_key: &str,
    is_msvc_env: bool,
) -> bool {
    todo!("RED stub: validate archive outputs and stamp")
}

pub fn clear_archive_stamp(out_dir: &Path, lib_name: &str) {
    todo!("RED stub: remove stale archive stamp before rebuild")
}

pub fn write_archive_stamp(out_dir: &Path, lib_name: &str, key: &str) -> std::io::Result<()> {
    todo!("RED stub: write archive stamp after rebuild")
}

pub fn serialize_tu_state(state: &TuState) -> String {
    todo!("RED stub: serialize per-TU dependency state")
}

pub fn parse_tu_state(text: &str) -> Option<TuState> {
    todo!("RED stub: parse per-TU dependency state")
}

pub fn plan_incremental_compile(
    sources: &[PathBuf],
    config_fingerprint: &str,
    state: Option<&TuState>,
    out_dir: &Path,
    lib_name: &str,
    is_msvc_env: bool,
    file_hash_cache: &mut HashMap<PathBuf, Option<String>>,
) -> IncrementalPlan {
    todo!("RED stub: classify reusable vs dirty translation units")
}

pub fn build_updated_tu_state(
    sources: &[PathBuf],
    config_fingerprint: &str,
    previous_state: Option<&TuState>,
    reusable: &BTreeMap<PathBuf, PathBuf>,
    compiled: &[(PathBuf, PathBuf)],
    base_dir: &Path,
    file_hash_cache: &mut HashMap<PathBuf, Option<String>>,
) -> TuState {
    todo!("RED stub: record updated depfile state after incremental compile")
}
