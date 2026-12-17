//! Tier 1: the Windows core module loader over a recording host (#7073).
//!
//! The host records every call the walk makes, in order, and the observable
//! steps the oracle also sees (`abs_path`, `find` and `log`), so the same
//! fake serves the differential test in `module_load_core_win_parity.rs`.

use self::fake::Fake;

pub mod fake {
    use obs_core::module_load_core_win::{Host, load_core_modules};

    /// One `find_core_module` call: the name and the two paths it received.
    #[derive(Debug, PartialEq, Eq)]
    pub struct FindCall {
        pub name: &'static str,
        pub binary: String,
        pub data: String,
    }

    /// A host that resolves `C:\obs\` paths and records every step.
    #[derive(Default)]
    pub struct Fake {
        pub modules: Vec<&'static str>,
        /// The zero-based `find` call that fails, if any.
        pub fail_at: Option<usize>,
        /// Every host call, in order.
        pub steps: Vec<String>,
        /// The calls the C oracle can also see, in order.
        pub trace: Vec<String>,
        pub finds: Vec<FindCall>,
        pub logs: Vec<&'static str>,
        paths: Vec<String>,
        abs_paths: Vec<String>,
    }

    impl Fake {
        pub fn with_modules(modules: &[&'static str], fail_at: Option<usize>) -> Self {
            Self {
                modules: modules.to_vec(),
                fail_at,
                ..Self::default()
            }
        }

        /// Runs the walk over `modules` and returns the recording host.
        pub fn run(modules: &[&'static str], fail_at: Option<usize>) -> Self {
            let mut fake = Self::with_modules(modules, fail_at);
            load_core_modules(&mut fake);
            fake
        }
    }

    impl Host for Fake {
        type Template = &'static str;
        type AbsPath = usize;
        type Path = usize;
        type Name = &'static str;

        fn bin_template(&self) -> &'static str {
            "../../core/%module%/%module%"
        }

        fn data_template(&self) -> &'static str {
            "../../core/%module%/data"
        }

        fn abs_path(&mut self, template: &'static str) -> usize {
            self.steps.push(format!("abs_path|{template}"));
            self.trace.push(format!("abs_path|{template}"));
            let tail = template
                .strip_prefix("../../")
                .unwrap_or(template)
                .replace('/', "\\");
            self.abs_paths.push(format!("C:\\obs\\{tail}"));
            self.abs_paths.len() - 1
        }

        fn init_copy(&mut self, source: usize) -> usize {
            let source = self.abs_paths[source].clone();
            self.steps.push(format!("init_copy|{source}"));
            self.paths.push(source);
            self.paths.len() - 1
        }

        fn replace_module(&mut self, path: usize, name: &'static str) {
            let before = self.paths[path].clone();
            self.steps.push(format!("replace_module|{before}|{name}"));
            self.paths[path] = before.replace("%module%", name);
        }

        fn forward_slashes(&mut self, path: usize) {
            let before = self.paths[path].clone();
            self.steps.push(format!("forward_slashes|{before}"));
            self.paths[path] = before.replace('\\', "/");
        }

        fn free_path(&mut self, path: usize) {
            self.steps.push(format!("free_path|{}", self.paths[path]));
        }

        fn module_count(&mut self) -> usize {
            self.steps.push("count".to_string());
            self.modules.len()
        }

        fn module_name(&mut self, index: usize) -> &'static str {
            let name = self.modules[index];
            self.steps.push(format!("name|{index}|{name}"));
            name
        }

        fn find(&mut self, binary: usize, data: usize, name: &'static str) -> bool {
            let binary = self.paths[binary].clone();
            let data = self.paths[data].clone();
            self.steps.push(format!("find|{name}|{binary}|{data}"));
            self.trace.push(format!("find|{name}|1|{binary}|{data}"));
            let index = self.finds.len();
            self.finds.push(FindCall { name, binary, data });
            self.fail_at != Some(index)
        }

        fn log_failed(&mut self, name: &'static str) {
            self.steps.push(format!("log_failed|{name}"));
            self.trace
                .push(format!("log|100|Failed to load core module {name}"));
            self.logs.push(name);
        }

        fn free_abs_path(&mut self, path: usize) {
            self.steps
                .push(format!("free_abs_path|{}", self.abs_paths[path]));
        }
    }
}

#[test]
fn one_module_is_found_with_its_name_substituted() {
    let fake = Fake::run(&["obs"], None);

    assert_eq!(
        fake.steps,
        vec![
            "abs_path|../../core/%module%/%module%",
            "abs_path|../../core/%module%/data",
            "count",
            "name|0|obs",
            "init_copy|C:\\obs\\core\\%module%\\%module%",
            "init_copy|C:\\obs\\core\\%module%\\data",
            "replace_module|C:\\obs\\core\\%module%\\%module%|obs",
            "replace_module|C:\\obs\\core\\%module%\\data|obs",
            "forward_slashes|C:\\obs\\core\\obs\\obs",
            "forward_slashes|C:\\obs\\core\\obs\\data",
            "find|obs|C:\\obs\\core\\obs\\obs|C:\\obs\\core\\obs\\data",
            "free_path|C:\\obs\\core\\obs\\obs",
            "free_path|C:\\obs\\core\\obs\\data",
            "count",
            "free_abs_path|C:\\obs\\core\\%module%\\%module%",
            "free_abs_path|C:\\obs\\core\\%module%\\data",
        ]
    );
    assert_eq!(
        fake.trace,
        vec![
            "abs_path|../../core/%module%/%module%",
            "abs_path|../../core/%module%/data",
            "find|obs|1|C:/obs/core/obs/obs|C:/obs/core/obs/data",
        ]
    );
    assert_eq!(
        fake.finds,
        vec![fake::FindCall {
            name: "obs",
            binary: "C:/obs/core/obs/obs".to_string(),
            data: "C:/obs/core/obs/data".to_string(),
        }]
    );
    assert!(fake.logs.is_empty());
}

#[test]
fn the_table_order_is_kept_and_the_templates_are_resolved_once() {
    let fake = Fake::run(&["obs", "obs-ffmpeg"], None);

    assert_eq!(
        fake.finds.iter().map(|find| find.name).collect::<Vec<_>>(),
        vec!["obs", "obs-ffmpeg"]
    );
    assert_eq!(fake.finds[1].binary, "C:/obs/core/obs-ffmpeg/obs-ffmpeg");
    assert_eq!(fake.finds[1].data, "C:/obs/core/obs-ffmpeg/data");
    assert_eq!(fake.steps.iter().filter(|step| *step == "count").count(), 3);
    assert_eq!(
        fake.steps
            .iter()
            .filter(|step| step.starts_with("abs_path|"))
            .count(),
        2
    );
    assert_eq!(
        fake.steps
            .iter()
            .filter(|step| step.starts_with("free_abs_path|"))
            .count(),
        2
    );
    assert!(fake.logs.is_empty());
}

#[test]
fn a_missing_second_module_stops_the_walk_after_one_log() {
    let fake = Fake::run(&["obs", "obs-ffmpeg"], Some(1));

    assert_eq!(
        fake.finds.iter().map(|find| find.name).collect::<Vec<_>>(),
        vec!["obs", "obs-ffmpeg"]
    );
    assert_eq!(fake.logs, vec!["obs-ffmpeg"]);
    assert_eq!(
        &fake.steps[fake.steps.len() - 4..],
        [
            "free_path|C:\\obs\\core\\obs-ffmpeg\\data",
            "log_failed|obs-ffmpeg",
            "free_abs_path|C:\\obs\\core\\%module%\\%module%",
            "free_abs_path|C:\\obs\\core\\%module%\\data",
        ]
    );
    assert_eq!(fake.steps.iter().filter(|step| *step == "count").count(), 2);
}

#[test]
fn a_missing_first_module_stops_before_the_second() {
    let fake = Fake::run(&["obs", "obs-ffmpeg"], Some(0));

    assert_eq!(
        fake.finds.iter().map(|find| find.name).collect::<Vec<_>>(),
        vec!["obs"]
    );
    assert_eq!(fake.logs, vec!["obs"]);
    assert_eq!(fake.steps.iter().filter(|step| *step == "count").count(), 1);
    assert!(!fake.steps.iter().any(|step| step.contains("obs-ffmpeg")));
    assert_eq!(
        &fake.steps[fake.steps.len() - 4..],
        [
            "free_path|C:\\obs\\core\\obs\\data",
            "log_failed|obs",
            "free_abs_path|C:\\obs\\core\\%module%\\%module%",
            "free_abs_path|C:\\obs\\core\\%module%\\data",
        ]
    );
}

#[test]
fn an_empty_table_resolves_only_the_templates() {
    let fake = Fake::run(&[], None);

    assert_eq!(
        fake.steps,
        vec![
            "abs_path|../../core/%module%/%module%",
            "abs_path|../../core/%module%/data",
            "count",
            "free_abs_path|C:\\obs\\core\\%module%\\%module%",
            "free_abs_path|C:\\obs\\core\\%module%\\data",
        ]
    );
    assert!(fake.trace.iter().all(|step| step.starts_with("abs_path|")));
    assert!(fake.finds.is_empty());
    assert!(fake.logs.is_empty());
}
