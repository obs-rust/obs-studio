//! Incremental C compilation, content-preserving extracts, and archive reuse
//! for `rust/obs-c-oracle/build.rs` (#6580).
#![allow(
    dead_code,
    reason = "build.rs and unit tests exercise different subsets"
)]

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Component, Path, PathBuf};

const TU_STATE_HEADER: &str = "v1";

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
    lo: u64,
    hi: u64,
}

impl Hasher128 {
    pub fn new() -> Self {
        Self {
            lo: 0xcbf2_9ce4_8422_2325,
            hi: 0x8422_2325_cbf2_9ce4,
        }
    }

    pub fn mix_bytes(&mut self, bytes: &[u8]) {
        self.mix_raw(&(bytes.len() as u64).to_le_bytes());
        self.mix_raw(bytes);
    }

    pub fn mix_str(&mut self, text: &str) {
        self.mix_bytes(text.as_bytes());
    }

    pub fn finish_hex(&self) -> String {
        format!("{:016x}{:016x}", self.hi, self.lo)
    }

    fn mix_raw(&mut self, bytes: &[u8]) {
        let (chunks, remainder) = bytes.as_chunks::<8>();
        for chunk in chunks {
            let word = u64::from_le_bytes(*chunk);
            self.lo ^= word;
            self.lo = self.lo.wrapping_mul(0x0000_0100_0000_01b3);
            self.hi ^= word.rotate_left(19);
            self.hi = self.hi.wrapping_mul(0x0000_0100_0000_01b3);
        }
        for &b in remainder {
            self.lo ^= u64::from(b);
            self.lo = self.lo.wrapping_mul(0x0000_0100_0000_01b3);
            self.hi ^= u64::from(b.rotate_left(3));
            self.hi = self.hi.wrapping_mul(0x0000_0100_0000_01b3);
        }
    }
}

pub fn write_if_changed(path: &Path, content: &[u8]) -> std::io::Result<bool> {
    if std::fs::read(path).ok().as_deref() == Some(content) {
        return Ok(false);
    }
    std::fs::write(path, content)?;
    Ok(true)
}

pub fn hash_file_contents(path: &Path) -> Option<String> {
    let bytes = std::fs::read(path).ok()?;
    let mut hasher = Hasher128::new();
    hasher.mix_bytes(&bytes);
    Some(hasher.finish_hex())
}

pub fn hash_sources_list(sources: &[PathBuf]) -> String {
    let mut hasher = Hasher128::new();
    for src in sources {
        hasher.mix_str(&src.to_string_lossy());
    }
    hasher.finish_hex()
}

pub fn hash_include_layout(roots: &[PathBuf]) -> String {
    let mut headers = Vec::new();
    for root in roots {
        collect_by_ext(root, &["h", "inc"], &mut headers);
    }
    headers.sort();
    let mut hasher = Hasher128::new();
    for header in &headers {
        hasher.mix_str(&header.to_string_lossy());
    }
    hasher.finish_hex()
}

pub fn hash_tree_files(roots: &[PathBuf], extensions: &[&str]) -> String {
    let mut files = Vec::new();
    for root in roots {
        if root.is_file() {
            files.push(root.clone());
        } else {
            collect_by_ext(root, extensions, &mut files);
        }
    }
    files.sort();
    let mut hasher = Hasher128::new();
    for file in &files {
        hasher.mix_str(&file.to_string_lossy());
        let bytes = std::fs::read(file).unwrap_or_else(|e| panic!("read {}: {e}", file.display()));
        hasher.mix_bytes(&bytes);
    }
    hasher.finish_hex()
}

fn normalize_lexical(path: &Path) -> PathBuf {
    let mut stack: Vec<Component<'_>> = Vec::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                if matches!(stack.last(), Some(Component::Normal(_))) {
                    stack.pop();
                } else if matches!(stack.last(), None | Some(Component::ParentDir)) {
                    stack.push(Component::ParentDir);
                }
            }
            other => stack.push(other),
        }
    }
    stack.into_iter().collect()
}

pub fn normalize_repo_relative_path(repo_root: &Path, path: &Path) -> String {
    let norm_root = normalize_lexical(repo_root);
    let norm_path = normalize_lexical(path);
    let rel = norm_path.strip_prefix(&norm_root).unwrap_or_else(|_| {
        panic!(
            "oracle input {} is outside repo root {}",
            norm_path.display(),
            norm_root.display()
        )
    });
    rel.components()
        .map(|component| component.as_os_str().to_string_lossy())
        .collect::<Vec<_>>()
        .join("/")
}

pub fn compute_oracle_input_hash(
    repo_root: &Path,
    explicit_files: &[PathBuf],
    roots: &[PathBuf],
    flags: &[&str],
) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    let mut mix_raw = |bytes: &[u8]| {
        let (chunks, remainder) = bytes.as_chunks::<8>();
        for chunk in chunks {
            let word = u64::from_le_bytes(*chunk);
            h ^= word;
            h = h.wrapping_mul(0x100_0000_01b3);
        }
        for &b in remainder {
            h ^= u64::from(b);
            h = h.wrapping_mul(0x100_0000_01b3);
        }
    };
    let mut mix = |bytes: &[u8]| {
        mix_raw(&(bytes.len() as u64).to_le_bytes());
        mix_raw(bytes);
    };

    let mut raw_paths: Vec<PathBuf> = explicit_files.to_vec();
    for root in roots {
        if root.is_file() {
            raw_paths.push(root.clone());
        } else {
            collect_by_ext(root, &["c", "h", "m"], &mut raw_paths);
        }
    }

    let mut normalized: Vec<(String, PathBuf)> = raw_paths
        .into_iter()
        .map(|path| (normalize_repo_relative_path(repo_root, &path), path))
        .collect();
    normalized.sort_by(|a, b| a.0.cmp(&b.0));
    normalized.dedup_by(|a, b| a.0 == b.0);

    for (rel_posix, path) in &normalized {
        mix(rel_posix.as_bytes());
        let bytes = std::fs::read(path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()));
        mix(&bytes);
    }
    for flag in flags {
        mix(flag.as_bytes());
    }
    h
}

fn collect_by_ext(dir: &Path, extensions: &[&str], out: &mut Vec<PathBuf>) {
    if !dir.is_dir() {
        return;
    }
    for entry in std::fs::read_dir(dir).unwrap_or_else(|e| panic!("read {}: {e}", dir.display())) {
        let path = entry.expect("dir entry").path();
        if path.is_dir() {
            collect_by_ext(&path, extensions, out);
        } else if path
            .extension()
            .and_then(|ext| ext.to_str())
            .is_some_and(|ext| extensions.contains(&ext))
        {
            out.push(path);
        }
    }
}

pub fn depfile_path_for_object(obj_path: &Path) -> PathBuf {
    obj_path.with_extension("d")
}

pub fn parse_depfile(content: &str, base_dir: &Path) -> Option<Vec<PathBuf>> {
    let joined = join_make_continuations(content);
    let first_rule = joined.lines().find(|line| !line.trim().is_empty())?;
    let sep_idx = find_rule_colon(first_rule)?;
    let prereqs = &first_rule[sep_idx + 1..];

    let mut seen = HashSet::new();
    let mut deps = Vec::new();
    for token in split_make_tokens(prereqs) {
        let resolved = if is_absolute_dep_path(&token) {
            PathBuf::from(token)
        } else {
            base_dir.join(token)
        };
        if seen.insert(resolved.clone()) {
            deps.push(resolved);
        }
    }
    (!deps.is_empty()).then_some(deps)
}

fn join_make_continuations(content: &str) -> String {
    let mut out = String::with_capacity(content.len());
    let mut chars = content.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '\\' {
            match chars.peek() {
                Some('\n') => {
                    chars.next();
                    out.push(' ');
                    continue;
                }
                Some('\r') => {
                    let mut lookahead = chars.clone();
                    lookahead.next();
                    if lookahead.peek() == Some(&'\n') {
                        chars.next();
                        chars.next();
                        out.push(' ');
                        continue;
                    }
                }
                _ => {}
            }
        }
        out.push(ch);
    }
    out
}

fn find_rule_colon(line: &str) -> Option<usize> {
    let bytes = line.as_bytes();
    for (idx, &b) in bytes.iter().enumerate() {
        if b != b':' {
            continue;
        }
        let next = bytes.get(idx + 1).copied();
        if next.is_none() || matches!(next, Some(b' ' | b'\t' | b'\r' | b'\n')) {
            return Some(idx);
        }
    }
    None
}

fn split_make_tokens(prereqs: &str) -> Vec<String> {
    let chars: Vec<char> = prereqs.chars().collect();
    let mut tokens = Vec::new();
    let mut current = String::new();
    let mut i = 0;

    while i < chars.len() {
        match chars[i] {
            ' ' | '\t' => {
                if !current.is_empty() {
                    tokens.push(std::mem::take(&mut current));
                }
                i += 1;
            }
            '\\' => {
                let start = i;
                while i < chars.len() && chars[i] == '\\' {
                    i += 1;
                }
                let count = i - start;
                if i < chars.len() && matches!(chars[i], ' ' | '#' | ':') {
                    for _ in 0..(count / 2) {
                        current.push('\\');
                    }
                    if count % 2 == 1 {
                        current.push(chars[i]);
                        i += 1;
                    } else if chars[i] == ' ' && !current.is_empty() {
                        tokens.push(std::mem::take(&mut current));
                        i += 1;
                    }
                } else {
                    for _ in 0..count {
                        current.push('\\');
                    }
                }
            }
            '$' if i + 1 < chars.len() && chars[i + 1] == '$' => {
                current.push('$');
                i += 2;
            }
            ch => {
                current.push(ch);
                i += 1;
            }
        }
    }
    if !current.is_empty() {
        tokens.push(current);
    }
    tokens
}

fn is_absolute_dep_path(token: &str) -> bool {
    let bytes = token.as_bytes();
    let has_win_drive = bytes.len() >= 3
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && matches!(bytes[2], b'/' | b'\\');
    has_win_drive || Path::new(token).is_absolute()
}

pub fn archive_outputs_exist(out_dir: &Path, lib_name: &str, is_msvc_env: bool) -> bool {
    let gnu_archive = out_dir.join(format!("lib{lib_name}.a")).is_file();
    if !gnu_archive {
        return false;
    }
    if is_msvc_env {
        out_dir.join(format!("{lib_name}.lib")).is_file()
    } else {
        true
    }
}

fn archive_stamp_path(out_dir: &Path, lib_name: &str) -> PathBuf {
    out_dir.join(format!("{lib_name}.stamp"))
}

pub fn whole_archive_is_fresh(
    out_dir: &Path,
    lib_name: &str,
    expected_key: &str,
    is_msvc_env: bool,
) -> bool {
    if !archive_outputs_exist(out_dir, lib_name, is_msvc_env) {
        return false;
    }
    std::fs::read_to_string(archive_stamp_path(out_dir, lib_name))
        .ok()
        .as_deref()
        == Some(expected_key)
}

pub fn clear_archive_stamp(out_dir: &Path, lib_name: &str) {
    let _ = std::fs::remove_file(archive_stamp_path(out_dir, lib_name));
}

pub fn write_archive_stamp(out_dir: &Path, lib_name: &str, key: &str) -> std::io::Result<()> {
    write_if_changed(&archive_stamp_path(out_dir, lib_name), key.as_bytes()).map(|_| ())
}

fn escape_field(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '\t' => out.push_str("\\t"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            other => out.push(other),
        }
    }
    out
}

fn unescape_field(text: &str) -> Option<String> {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars();
    while let Some(ch) = chars.next() {
        if ch == '\\' {
            match chars.next()? {
                '\\' => out.push('\\'),
                't' => out.push('\t'),
                'n' => out.push('\n'),
                'r' => out.push('\r'),
                _ => return None,
            }
        } else {
            out.push(ch);
        }
    }
    Some(out)
}

pub fn serialize_tu_state(state: &TuState) -> String {
    let mut out = format!(
        "{TU_STATE_HEADER}\t{}\t{}\n",
        escape_field(&state.config_fingerprint),
        escape_field(&state.archived_sources_hash)
    );
    let mut dep_ids: HashMap<(&str, &str), usize> = HashMap::new();
    let mut dep_table: Vec<(&str, &str)> = Vec::new();
    let mut tu_rows: Vec<(&str, &str, Vec<usize>)> = Vec::new();

    for (src, entry) in &state.entries {
        let Some(src_str) = src.to_str() else {
            continue;
        };
        let Some(obj_str) = entry.obj_path.to_str() else {
            continue;
        };
        if entry.deps.iter().any(|(dep, _)| dep.to_str().is_none()) {
            continue;
        }
        let mut ids = Vec::with_capacity(entry.deps.len());
        for (dep, hash) in &entry.deps {
            let dep_str = dep.to_str().expect("checked UTF-8 dep path");
            let key = (hash.as_str(), dep_str);
            let id = match dep_ids.get(&key) {
                Some(&existing) => existing,
                None => {
                    let next_id = dep_table.len();
                    dep_table.push(key);
                    dep_ids.insert(key, next_id);
                    next_id
                }
            };
            ids.push(id);
        }
        tu_rows.push((src_str, obj_str, ids));
    }

    for (hash, dep_str) in dep_table {
        out.push_str(&format!("D\t{hash}\t{}\n", escape_field(dep_str)));
    }
    for (src_str, obj_str, ids) in tu_rows {
        let id_list = ids
            .iter()
            .map(usize::to_string)
            .collect::<Vec<_>>()
            .join(",");
        out.push_str(&format!(
            "T\t{}\t{}\t{id_list}\n",
            escape_field(src_str),
            escape_field(obj_str)
        ));
    }
    out
}

pub fn parse_tu_state(text: &str) -> Option<TuState> {
    let mut lines = text.lines();
    let header = lines.next()?;
    let mut header_parts = header.split('\t');
    if header_parts.next()? != TU_STATE_HEADER {
        return None;
    }
    let config_fingerprint = unescape_field(header_parts.next()?)?;
    let archived_sources_hash = unescape_field(header_parts.next()?)?;
    if header_parts.next().is_some() {
        return None;
    }

    let mut dep_table: Vec<(PathBuf, String)> = Vec::new();
    let mut entries = BTreeMap::new();
    for line in lines {
        if line.is_empty() {
            continue;
        }
        let mut parts = line.split('\t');
        match parts.next()? {
            "D" => {
                let hash = parts.next()?.to_owned();
                let dep = PathBuf::from(unescape_field(parts.next()?)?);
                if parts.next().is_some() {
                    return None;
                }
                dep_table.push((dep, hash));
            }
            "T" => {
                let src = PathBuf::from(unescape_field(parts.next()?)?);
                let obj = PathBuf::from(unescape_field(parts.next()?)?);
                let id_list = parts.next()?;
                if parts.next().is_some() {
                    return None;
                }
                let mut deps = Vec::new();
                if !id_list.is_empty() {
                    for raw_id in id_list.split(',') {
                        let id: usize = raw_id.parse().ok()?;
                        deps.push(dep_table.get(id)?.clone());
                    }
                }
                entries.insert(
                    src,
                    TuEntry {
                        obj_path: obj,
                        deps,
                    },
                );
            }
            _ => return None,
        }
    }
    Some(TuState {
        config_fingerprint,
        archived_sources_hash,
        entries,
    })
}

fn cached_file_hash(
    path: &Path,
    file_hash_cache: &mut HashMap<PathBuf, Option<String>>,
) -> Option<String> {
    if let Some(cached) = file_hash_cache.get(path) {
        return cached.clone();
    }
    let computed = hash_file_contents(path);
    file_hash_cache.insert(path.to_path_buf(), computed.clone());
    computed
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
    let Some(state) = state.filter(|s| s.config_fingerprint == config_fingerprint) else {
        return IncrementalPlan {
            reusable: BTreeMap::new(),
            dirty: sources.to_vec(),
            archive_reuse_valid: false,
        };
    };

    let mut reusable = BTreeMap::new();
    let mut dirty = Vec::new();
    for src in sources {
        let up_to_date = state.entries.get(src).is_some_and(|entry| {
            entry.obj_path.is_file()
                && !entry.deps.is_empty()
                && entry.deps.iter().all(|(dep_path, recorded)| {
                    cached_file_hash(dep_path, file_hash_cache).as_deref()
                        == Some(recorded.as_str())
                })
        });
        if up_to_date {
            reusable.insert(src.clone(), state.entries[src].obj_path.clone());
        } else {
            dirty.push(src.clone());
        }
    }

    let current_sources_hash = hash_sources_list(sources);
    let archive_reuse_valid = dirty.is_empty()
        && state.archived_sources_hash == current_sources_hash
        && archive_outputs_exist(out_dir, lib_name, is_msvc_env);

    IncrementalPlan {
        reusable,
        dirty,
        archive_reuse_valid,
    }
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
    let compiled_map: HashMap<&Path, &Path> = compiled
        .iter()
        .map(|(src, obj)| (src.as_path(), obj.as_path()))
        .collect();
    let mut entries = BTreeMap::new();

    for src in sources {
        if let Some(obj_path) = compiled_map.get(src.as_path()) {
            let dep_path = depfile_path_for_object(obj_path);
            let Some(dep_text) = std::fs::read_to_string(&dep_path).ok() else {
                continue;
            };
            let Some(dep_paths) = parse_depfile(&dep_text, base_dir) else {
                continue;
            };
            let mut hashed_deps = Vec::with_capacity(dep_paths.len());
            let mut all_hashed = true;
            for dep in dep_paths {
                if let Some(hash) = cached_file_hash(&dep, file_hash_cache) {
                    hashed_deps.push((dep, hash));
                } else {
                    all_hashed = false;
                    break;
                }
            }
            if all_hashed && !hashed_deps.is_empty() {
                entries.insert(
                    src.clone(),
                    TuEntry {
                        obj_path: (*obj_path).to_path_buf(),
                        deps: hashed_deps,
                    },
                );
            }
        } else if reusable.contains_key(src)
            && let Some(prev_entry) = previous_state.and_then(|s| s.entries.get(src))
        {
            entries.insert(src.clone(), prev_entry.clone());
        }
    }

    TuState {
        config_fingerprint: config_fingerprint.to_owned(),
        archived_sources_hash: hash_sources_list(sources),
        entries,
    }
}
