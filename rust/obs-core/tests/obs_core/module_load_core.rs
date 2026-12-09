//! Tier 1: `obs_load_core_modules` and `find_core_module` orchestration over
//! recording hosts (#6356).

use obs_core::module_load_core::{
    CoreFinder, CoreLoader, ModuleInfo, find_core_module, load_core_modules,
};

/// `enum obs_runtime_module_type` (`obs.h`).
const UNDEFINED: u32 = 0;
const CORE: u32 = 1;
const PLUGIN: u32 = 2;
const LEGACY_PLUGIN: u32 = 3;

#[derive(Default)]
struct Loader {
    loaded: bool,
    fail_counts: Vec<usize>,
    trace: Vec<String>,
}

impl CoreLoader for Loader {
    fn loaded(&mut self) -> bool {
        self.trace.push(format!("loaded?{}", self.loaded));
        self.loaded
    }
    fn load_all(&mut self) -> usize {
        let count = self.fail_counts.remove(0);
        self.trace.push(format!("load_all={count}"));
        count
    }
    fn set_loaded(&mut self, loaded: bool) {
        self.trace.push(format!("set={loaded}"));
        self.loaded = loaded;
    }
}

#[test]
fn cached_success_returns_without_loading() {
    let mut loader = Loader {
        loaded: true,
        ..Loader::default()
    };
    assert!(load_core_modules(&mut loader));
    assert_eq!(loader.trace, ["loaded?true"]);
}

#[test]
fn every_core_module_loaded_is_cached() {
    let mut loader = Loader {
        fail_counts: vec![0],
        ..Loader::default()
    };
    assert!(load_core_modules(&mut loader));
    assert!(load_core_modules(&mut loader));
    assert_eq!(
        loader.trace,
        ["loaded?false", "load_all=0", "set=true", "loaded?true"]
    );
}

#[test]
fn a_failure_is_stored_and_the_next_call_retries() {
    let mut loader = Loader {
        fail_counts: vec![1, 3, 0],
        ..Loader::default()
    };
    assert!(!load_core_modules(&mut loader));
    assert!(!load_core_modules(&mut loader));
    assert!(load_core_modules(&mut loader));
    assert_eq!(
        loader.trace,
        [
            "loaded?false",
            "load_all=1",
            "set=false",
            "loaded?false",
            "load_all=3",
            "set=false",
            "loaded?false",
            "load_all=0",
            "set=true",
        ]
    );
}

#[derive(Default)]
struct Finder {
    found: bool,
    name: Option<&'static str>,
    trace: Vec<String>,
}

impl CoreFinder for Finder {
    type Text = &'static str;
    fn file_name(&mut self, binary: &'static str) -> &'static str {
        self.trace.push(format!("file_name({binary})"));
        binary.rsplit('/').next().unwrap_or(binary)
    }
    fn set_name(&mut self, name: &'static str) {
        self.trace.push(format!("set_name({name})"));
        self.name = Some(name);
    }
    fn warn_not_core(&mut self, name: &'static str) {
        self.trace.push(format!("warn({name})"));
    }
    fn extension(&mut self) -> &'static str {
        self.trace.push("ext".into());
        ".so"
    }
    fn find(
        &mut self,
        binary: &'static str,
        name: &'static str,
        data: &'static str,
        module_type: u32,
        ext: &'static str,
    ) -> bool {
        self.trace
            .push(format!("find({binary},{name},{data},{module_type},{ext})"));
        self.found
    }
}

fn info(module_type: u32) -> ModuleInfo<&'static str> {
    ModuleInfo {
        binary: "/core/bin/obs-ffmpeg",
        data: "/core/data/obs-ffmpeg",
        module_type,
    }
}

#[test]
fn a_core_type_is_named_then_found_with_the_host_extension() {
    for found in [false, true] {
        let mut finder = Finder {
            found,
            ..Finder::default()
        };
        assert_eq!(find_core_module(&mut finder, info(CORE)), found);
        assert_eq!(finder.name, Some("obs-ffmpeg"));
        assert_eq!(
            finder.trace,
            [
                "file_name(/core/bin/obs-ffmpeg)",
                "set_name(obs-ffmpeg)",
                "ext",
                "find(/core/bin/obs-ffmpeg,obs-ffmpeg,/core/data/obs-ffmpeg,1,.so)",
            ]
        );
    }
}

#[test]
fn a_type_that_is_not_core_is_named_warned_and_refused() {
    for module_type in [UNDEFINED, PLUGIN, LEGACY_PLUGIN, 4, u32::MAX] {
        let mut finder = Finder {
            found: true,
            ..Finder::default()
        };
        assert!(!find_core_module(&mut finder, info(module_type)));
        assert_eq!(finder.name, Some("obs-ffmpeg"), "type {module_type}");
        assert_eq!(
            finder.trace,
            [
                "file_name(/core/bin/obs-ffmpeg)",
                "set_name(obs-ffmpeg)",
                "warn(obs-ffmpeg)",
            ],
            "type {module_type}"
        );
    }
}
