//! Tier 1: `obs_open_module` (#6365) over a recording host: the argument and
//! skip checks, the open, export and version failures (library left open),
//! the success order, and the optional locale.

use obs_core::module_load_rules::{
    MODULE_ERROR, MODULE_FAILED_TO_OPEN, MODULE_HARDCODED_SKIP, MODULE_INCOMPATIBLE_VER,
    MODULE_MISSING_EXPORTS, MODULE_SUCCESS,
};
use obs_core::module_open::{Export, Log, ModuleOpenEnv, open_module};

const API: u32 = (32 << 24) | (1 << 16) | 2;

struct Host {
    output: bool,
    path: bool,
    core: bool,
    skip: bool,
    opens: bool,
    exports: Vec<Export>,
    ver: u32,
    file: bool,
    events: Vec<String>,
    drafts: usize,
}

impl Default for Host {
    fn default() -> Self {
        Self {
            output: true,
            path: true,
            core: true,
            skip: false,
            opens: true,
            exports: Export::REQUIRED.to_vec(),
            ver: API,
            file: true,
            events: Vec::new(),
            drafts: 0,
        }
    }
}

impl ModuleOpenEnv for Host {
    type Draft = usize;
    type Module = &'static str;

    fn has_output(&mut self) -> bool {
        self.events.push("output?".into());
        self.output
    }
    fn has_path(&mut self) -> bool {
        self.events.push("path?".into());
        self.path
    }
    fn core_live(&mut self) -> bool {
        self.events.push("core?".into());
        self.core
    }
    fn skip(&mut self) -> bool {
        self.events.push("skip?".into());
        self.skip
    }
    fn with_draft(&mut self, body: &mut dyn FnMut(&mut Self, usize)) {
        self.drafts += 1;
        let draft = self.drafts;
        self.events.push(format!("draft{draft}"));
        body(self, draft);
        self.events.push(format!("/draft{draft}"));
    }
    fn log(&mut self, draft: usize, line: Log) {
        assert_eq!(draft, self.drafts);
        self.events.push(format!("log {line:?}"));
    }
    fn open(&mut self, _: usize) -> bool {
        self.events.push("open".into());
        self.opens
    }
    fn load_export(&mut self, _: usize, export: Export) -> bool {
        self.events.push(format!("sym {export:?}"));
        self.exports.contains(&export)
    }
    fn call_ver(&mut self, _: usize) -> u32 {
        self.events.push("ver()".into());
        self.ver
    }
    fn api_ver(&mut self) -> u32 {
        API
    }
    fn set_paths(&mut self, _: usize) {
        self.events.push("paths".into());
    }
    fn link(&mut self, _: usize) {
        self.events.push("link".into());
    }
    fn has_file(&mut self, _: usize) -> bool {
        self.file
    }
    fn load_metadata(&mut self, _: usize) {
        self.events.push("metadata".into());
    }
    fn store(&mut self, _: usize) -> &'static str {
        self.events.push("store".into());
        "heap"
    }
    fn set_first(&mut self, module: &'static str) {
        self.events.push(format!("first={module}"));
    }
    fn set_pointer(&mut self, _: usize, module: &'static str) {
        self.events.push(format!("set_pointer({module})"));
    }
    fn has_set_locale(&mut self, _: usize) -> bool {
        self.exports.contains(&Export::SetLocale)
    }
    fn set_locale(&mut self, _: usize) {
        self.events.push("set_locale".into());
    }
}

fn run(host: &mut Host) -> i32 {
    open_module(host)
}

fn syms(exports: &[Export]) -> Vec<String> {
    exports.iter().map(|e| format!("sym {e:?}")).collect()
}

#[test]
fn missing_argument_or_core_is_an_error_before_anything_else() {
    for (output, path, core, asked) in [
        (false, true, true, &["output?"][..]),
        (true, false, true, &["output?", "path?"][..]),
        (true, true, false, &["output?", "path?", "core?"][..]),
    ] {
        let mut host = Host {
            output,
            path,
            core,
            ..Host::default()
        };
        assert_eq!(run(&mut host), MODULE_ERROR);
        assert_eq!(host.events, asked);
        assert_eq!(host.drafts, 0);
    }
}

#[test]
fn a_skipped_path_opens_nothing() {
    let mut host = Host {
        skip: true,
        ..Host::default()
    };
    assert_eq!(run(&mut host), MODULE_HARDCODED_SKIP);
    assert_eq!(host.events, ["output?", "path?", "core?", "skip?"]);
}

#[test]
fn a_library_that_does_not_open_is_logged() {
    let mut host = Host {
        opens: false,
        ..Host::default()
    };
    assert_eq!(run(&mut host), MODULE_FAILED_TO_OPEN);
    assert_eq!(
        host.events[4..],
        [
            "draft1",
            "log Separator",
            "open",
            "log NotLoaded",
            "/draft1"
        ]
    );
}

#[test]
fn the_first_missing_required_export_is_logged_and_stops_the_lookup() {
    for (i, missing) in Export::REQUIRED.into_iter().enumerate() {
        let mut host = Host {
            exports: Export::REQUIRED
                .into_iter()
                .filter(|&e| e != missing)
                .chain(Export::OPTIONAL)
                .collect(),
            ..Host::default()
        };
        assert_eq!(run(&mut host), MODULE_MISSING_EXPORTS);
        let mut expected = vec!["draft1".to_owned(), "log Separator".into(), "open".into()];
        expected.extend(syms(&Export::REQUIRED[..=i]));
        expected.push(format!("log MissingExport({missing:?})"));
        expected.push("/draft1".into());
        assert_eq!(host.events[4..], expected, "{missing:?}");
    }
}

#[test]
fn a_newer_major_or_minor_is_refused_and_the_patch_ignored() {
    for (ver, ok) in [
        (API, true),
        (API | 0xffff, true),
        (API & !0xffff, true),
        (0, true),
        (API + (1 << 16), false),
        (API + (1 << 24), false),
        (u32::MAX, false),
    ] {
        let mut host = Host {
            ver,
            ..Host::default()
        };
        let code = run(&mut host);
        if ok {
            assert_eq!(code, MODULE_SUCCESS, "{ver:#x}");
        } else {
            assert_eq!(code, MODULE_INCOMPATIBLE_VER, "{ver:#x}");
            let word = ver & 0xffff_0000;
            assert_eq!(
                host.events[host.events.len() - 3..],
                [
                    "ver()".to_owned(),
                    format!("log Newer({word})"),
                    "/draft1".into()
                ]
            );
            assert!(!host.events.iter().any(|e| e == "paths" || e == "store"));
        }
    }
}

#[test]
fn success_builds_the_draft_then_stores_and_links_it() {
    let mut host = Host::default();
    assert_eq!(run(&mut host), MODULE_SUCCESS);
    let mut expected: Vec<String> = [
        "output?",
        "path?",
        "core?",
        "skip?",
        "draft1",
        "log Separator",
        "open",
    ]
    .map(String::from)
    .to_vec();
    expected.extend(syms(&Export::REQUIRED));
    expected.extend(syms(&Export::OPTIONAL));
    expected.extend(
        [
            "ver()",
            "paths",
            "link",
            "log Loading",
            "metadata",
            "store",
            "first=heap",
            "set_pointer(heap)",
            "/draft1",
        ]
        .map(String::from),
    );
    assert_eq!(host.events, expected);
}

#[test]
fn no_file_skips_the_loading_line_and_set_locale_runs_when_exported() {
    let mut host = Host {
        file: false,
        exports: Export::REQUIRED
            .into_iter()
            .chain([Export::SetLocale])
            .collect(),
        ..Host::default()
    };
    assert_eq!(run(&mut host), MODULE_SUCCESS);
    assert!(!host.events.iter().any(|e| e == "log Loading"));
    assert_eq!(
        host.events[host.events.len() - 3..],
        ["set_pointer(heap)", "set_locale", "/draft1"]
    );
}

#[test]
fn export_names_match_the_c() {
    let names: Vec<_> = Export::REQUIRED
        .into_iter()
        .chain(Export::OPTIONAL)
        .map(|e| (e as i32, e.symbol().to_str().unwrap()))
        .collect();
    assert_eq!(
        names,
        [
            (0, "obs_module_load"),
            (1, "obs_module_set_pointer"),
            (2, "obs_module_ver"),
            (3, "obs_module_unload"),
            (4, "obs_module_post_load"),
            (5, "obs_module_set_locale"),
            (6, "obs_module_free_locale"),
            (7, "obs_module_name"),
            (8, "obs_module_description"),
            (9, "obs_module_author"),
            (10, "obs_module_get_string"),
        ]
    );
}
