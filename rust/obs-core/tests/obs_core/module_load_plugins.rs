//! Tier 1 unit tests for `obs_core::module_load_plugins` (`obs_load_plugins`),
//! mirroring the `obs_load_plugins` cases in `test/cmocka/test_core_module_load.c`
//! (`module_path_type`, `load_plugins_data_path`, `safe_and_disabled_modules`)
//! plus failure accumulation, semicolon splitting, and cleanup-order edges.

use obs_core::module_load_plugins::{
    FAILURE_DELIMITER, INCLUDE_EMPTY_FAILURES, Loader, SearchSpec, load_plugins,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ModuleType {
    Undefined,
    Core,
    Plugin,
    LegacyPlugin,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Event {
    EnterFailure(usize),
    ReadInfo,
    Extension,
    FindAndLoad {
        binary: String,
        data: String,
        module_type: ModuleType,
        ext: String,
        failure_id: usize,
    },
    ReadFailureCount(usize),
    SetErrorCount(usize),
    ReadFailureText(usize),
    Split {
        text: Option<String>,
        delimiter: u8,
        include_empty: bool,
    },
    SetErrorFailedModules(Option<Vec<String>>),
    FreeFailure(usize),
    ExitFailure(usize),
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct ErrorOut {
    count: usize,
    failed_modules: Option<Vec<String>>,
}

#[derive(Clone, Debug, Default)]
struct FailureSlot {
    count: usize,
    modules: Option<String>,
    freed: bool,
}

#[derive(Clone, Debug)]
struct FakeInfo {
    binary: String,
    data: String,
    module_type: ModuleType,
}

struct FakeLoader {
    info: FakeInfo,
    extension: String,
    /// Simulated failures recorded by `load_all_callback`: `(fail_count_delta, text_append)`.
    /// Each entry models one callback invocation; `None` text models a module that succeeded
    /// or was skipped without counting as a failure.
    script: Vec<(usize, Option<String>)>,
    failures: Vec<FailureSlot>,
    error: ErrorOut,
    events: Vec<Event>,
}

impl FakeLoader {
    fn new(
        binary: &str,
        data: &str,
        module_type: ModuleType,
        script: Vec<(usize, Option<String>)>,
    ) -> Self {
        Self {
            info: FakeInfo {
                binary: binary.to_owned(),
                data: data.to_owned(),
                module_type,
            },
            extension: ".so".to_owned(),
            script,
            failures: Vec::new(),
            error: ErrorOut {
                count: 99,
                failed_modules: Some(vec!["stale".to_owned()]),
            },
            events: Vec::new(),
        }
    }
}

impl Loader for FakeLoader {
    type Info = usize;
    type Error = usize;
    type Path = usize;
    type Type = ModuleType;
    type Extension = usize;
    type Failure = usize;
    type FailedText = usize;
    type FailedList = usize;

    fn with_failure<F: FnOnce(&mut Self, Self::Failure)>(&mut self, body: F) {
        let id = self.failures.len();
        self.failures.push(FailureSlot::default());
        self.events.push(Event::EnterFailure(id));
        body(self, id);
        self.events.push(Event::ExitFailure(id));
    }

    fn read_info(&mut self, info: Self::Info) -> SearchSpec<Self::Path, Self::Type> {
        assert_eq!(info, 1);
        self.events.push(Event::ReadInfo);
        SearchSpec {
            binary: 10,
            data: 20,
            module_type: self.info.module_type,
        }
    }

    fn module_extension(&mut self) -> Self::Extension {
        self.events.push(Event::Extension);
        30
    }

    fn find_and_load(
        &mut self,
        spec: SearchSpec<Self::Path, Self::Type>,
        ext: Self::Extension,
        failure: Self::Failure,
    ) {
        assert_eq!(spec.binary, 10);
        assert_eq!(spec.data, 20);
        assert_eq!(ext, 30);
        self.events.push(Event::FindAndLoad {
            binary: self.info.binary.clone(),
            data: self.info.data.clone(),
            module_type: spec.module_type,
            ext: self.extension.clone(),
            failure_id: failure,
        });
        let slot = &mut self.failures[failure];
        assert!(!slot.freed);
        assert_eq!(slot.count, 0);
        assert!(slot.modules.is_none());
        for (delta, append) in &self.script {
            slot.count += *delta;
            if let Some(chunk) = append {
                slot.modules.get_or_insert_with(String::new).push_str(chunk);
            }
        }
    }

    fn failure_count(&mut self, failure: Self::Failure) -> usize {
        self.events.push(Event::ReadFailureCount(failure));
        self.failures[failure].count
    }

    fn set_error_count(&mut self, error: Self::Error, count: usize) {
        assert_eq!(error, 2);
        self.events.push(Event::SetErrorCount(count));
        self.error.count = count;
    }

    fn failure_modules_text(&mut self, failure: Self::Failure) -> Self::FailedText {
        self.events.push(Event::ReadFailureText(failure));
        // Must still be live (not freed yet).
        assert!(
            !self.failures[failure].freed,
            "fail_modules read after dstr_free"
        );
        failure
    }

    fn split_failed_modules(
        &mut self,
        text: Self::FailedText,
        delimiter: u8,
        include_empty: bool,
    ) -> Self::FailedList {
        let slot = &self.failures[text];
        assert!(
            !slot.freed,
            "strlist_split called after dstr_free on accumulator {text}"
        );
        self.events.push(Event::Split {
            text: slot.modules.clone(),
            delimiter,
            include_empty,
        });
        text
    }

    fn set_error_failed_modules(&mut self, error: Self::Error, list: Self::FailedList) {
        assert_eq!(error, 2);
        let slot = &self.failures[list];
        let parsed = slot.modules.as_deref().map(|raw| {
            obs_util::dstr::strlist_split(raw.as_bytes(), FAILURE_DELIMITER, INCLUDE_EMPTY_FAILURES)
                .into_iter()
                .map(|part| String::from_utf8(part.to_vec()).unwrap())
                .collect::<Vec<_>>()
        });
        self.events
            .push(Event::SetErrorFailedModules(parsed.clone()));
        self.error.failed_modules = parsed;
    }

    fn free_failure_modules(&mut self, failure: Self::Failure) {
        self.events.push(Event::FreeFailure(failure));
        let slot = &mut self.failures[failure];
        slot.freed = true;
        slot.modules = None;
    }
}

/// Mirrors `load_plugins_data_path` in `test/cmocka/test_core_module_load.c`:
/// searches `%module%` paths as `OBS_MODULE_TYPE_PLUGIN` and reports zero
/// failures when all plugins load.
#[test]
fn load_plugins_data_path_zero_failures() {
    let mut loader = FakeLoader::new(
        "/plugs/%module%/bin/64bit",
        "/plugs/%module%/data",
        ModuleType::Plugin,
        vec![(0, None), (0, None)],
    );
    load_plugins(&mut loader, 1, 2);

    assert_eq!(loader.error.count, 0);
    assert_eq!(loader.error.failed_modules, None);
    assert!(loader.failures[0].freed);
    assert_eq!(
        loader.events,
        vec![
            Event::EnterFailure(0),
            Event::ReadInfo,
            Event::Extension,
            Event::FindAndLoad {
                binary: "/plugs/%module%/bin/64bit".to_owned(),
                data: "/plugs/%module%/data".to_owned(),
                module_type: ModuleType::Plugin,
                ext: ".so".to_owned(),
                failure_id: 0,
            },
            Event::ReadFailureCount(0),
            Event::SetErrorCount(0),
            Event::ReadFailureText(0),
            Event::Split {
                text: None,
                delimiter: b';',
                include_empty: false,
            },
            Event::SetErrorFailedModules(None),
            Event::FreeFailure(0),
            Event::ExitFailure(0),
        ]
    );
}

/// Mirrors `module_path_type` and `safe_and_disabled_modules` in
/// `test/cmocka/test_core_module_load.c`: forwards each runtime module type
/// (`UNDEFINED`, `CORE`, `PLUGIN`, `LEGACY_PLUGIN`) unchanged.
#[test]
fn forwards_every_module_type_unchanged() {
    for module_type in [
        ModuleType::Undefined,
        ModuleType::Core,
        ModuleType::Plugin,
        ModuleType::LegacyPlugin,
    ] {
        let mut loader = FakeLoader::new("/pl", "/pd/%module%", module_type, Vec::new());
        load_plugins(&mut loader, 1, 2);
        assert_eq!(loader.error.count, 0);
        assert_eq!(loader.error.failed_modules, None);
        assert!(loader.events.iter().any(|event| matches!(
            event,
            Event::FindAndLoad {
                module_type: seen,
                ..
            } if *seen == module_type
        )));
    }
}

/// Single and multiple failing plugins: `fail_count` and `;`-delimited names
/// are split with `include_empty = false` before `dstr_free`.
#[test]
fn single_and_multiple_failures_split_before_free() {
    let mut single = FakeLoader::new(
        "/plugins",
        "/data/%module%",
        ModuleType::Plugin,
        vec![(1, Some("broken;".to_owned()))],
    );
    load_plugins(&mut single, 1, 2);
    assert_eq!(single.error.count, 1);
    assert_eq!(single.error.failed_modules, Some(vec!["broken".to_owned()]));
    assert!(single.failures[0].freed);

    let mut multi = FakeLoader::new(
        "/plugins",
        "/data/%module%",
        ModuleType::Plugin,
        vec![
            (1, Some("alpha;".to_owned())),
            (0, None),
            (1, Some("beta;".to_owned())),
            (1, Some("gamma;".to_owned())),
        ],
    );
    load_plugins(&mut multi, 1, 2);
    assert_eq!(multi.error.count, 3);
    assert_eq!(
        multi.error.failed_modules,
        Some(vec![
            "alpha".to_owned(),
            "beta".to_owned(),
            "gamma".to_owned(),
        ])
    );
    let split_pos = multi
        .events
        .iter()
        .position(|e| matches!(e, Event::Split { .. }))
        .unwrap();
    let free_pos = multi
        .events
        .iter()
        .position(|e| matches!(e, Event::FreeFailure(0)))
        .unwrap();
    assert!(split_pos < free_pos);
}

/// Consecutive/leading/trailing semicolons omit empty entries because
/// `strlist_split(..., ';', false)` is used.
#[test]
fn semicolon_splitting_omits_empty_entries() {
    let mut loader = FakeLoader::new(
        "/plugins",
        "/data/%module%",
        ModuleType::LegacyPlugin,
        vec![(2, Some(";;first;;;second;;".to_owned()))],
    );
    load_plugins(&mut loader, 1, 2);
    assert_eq!(loader.error.count, 2);
    assert_eq!(
        loader.error.failed_modules,
        Some(vec!["first".to_owned(), "second".to_owned()])
    );
}

/// Repeated calls each use a fresh zeroed accumulator and free their own buffer.
#[test]
fn consecutive_calls_use_fresh_accumulators() {
    let mut loader = FakeLoader::new(
        "/plugins",
        "/data/%module%",
        ModuleType::Plugin,
        vec![(1, Some("one;".to_owned()))],
    );
    load_plugins(&mut loader, 1, 2);
    assert_eq!(loader.error.count, 1);
    assert_eq!(loader.error.failed_modules, Some(vec!["one".to_owned()]));

    loader.script.clear();
    load_plugins(&mut loader, 1, 2);
    assert_eq!(loader.error.count, 0);
    assert_eq!(loader.error.failed_modules, None);
    assert_eq!(loader.failures.len(), 2);
    assert!(loader.failures.iter().all(|slot| slot.freed));
}
