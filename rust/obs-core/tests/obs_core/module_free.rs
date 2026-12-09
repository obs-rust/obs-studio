//! Tier 1: `free_module` (#6361) over a recording host: the NULL no-op, the
//! callback order, the unlink walk on both lists and the release order.

use obs_core::module_free::{List, ModuleFreeEnv, Path, free_module};

#[derive(Clone, Copy, Default)]
struct Module {
    library: bool,
    free_locale: bool,
    loaded: bool,
    unload: bool,
    enabled: bool,
    metadata: bool,
    next: Option<usize>,
}

#[derive(Default)]
struct Host {
    modules: Vec<Module>,
    first: Option<usize>,
    first_disabled: Option<usize>,
    events: Vec<String>,
}

impl Host {
    fn chain(&mut self, enabled: bool, ids: &[usize]) {
        for (i, &id) in ids.iter().enumerate() {
            self.modules[id].enabled = enabled;
            self.modules[id].next = ids.get(i + 1).copied();
        }
        let head = ids.first().copied();
        if enabled {
            self.first = head;
        } else {
            self.first_disabled = head;
        }
    }

    fn list(&self, enabled: bool) -> Vec<usize> {
        let mut out = Vec::new();
        let mut cur = if enabled {
            self.first
        } else {
            self.first_disabled
        };
        while let Some(id) = cur {
            out.push(id);
            cur = self.modules[id].next;
        }
        out
    }

    fn with(count: usize) -> Self {
        Self {
            modules: vec![Module::default(); count],
            ..Self::default()
        }
    }
}

impl ModuleFreeEnv for Host {
    type Module = usize;

    fn has_library(&mut self, m: usize) -> bool {
        self.modules[m].library
    }
    fn has_free_locale(&mut self, m: usize) -> bool {
        self.modules[m].free_locale
    }
    fn free_locale(&mut self, m: usize) {
        self.events.push(format!("free_locale {m}"));
    }
    fn loaded(&mut self, m: usize) -> bool {
        self.modules[m].loaded
    }
    fn has_unload(&mut self, m: usize) -> bool {
        self.modules[m].unload
    }
    fn unload(&mut self, m: usize) {
        self.events.push(format!("unload {m}"));
    }
    fn enabled(&mut self, m: usize) -> bool {
        self.modules[m].enabled
    }
    fn first(&mut self, enabled: bool) -> Option<usize> {
        if enabled {
            self.first
        } else {
            self.first_disabled
        }
    }
    fn set_first(&mut self, enabled: bool, m: Option<usize>) {
        self.events.push(format!("set_first {enabled} {m:?}"));
        if enabled {
            self.first = m;
        } else {
            self.first_disabled = m;
        }
    }
    fn next(&mut self, m: usize) -> Option<usize> {
        self.modules[m].next
    }
    fn set_next(&mut self, m: usize, next: Option<usize>) {
        self.events.push(format!("set_next {m} {next:?}"));
        self.modules[m].next = next;
    }
    fn release_path(&mut self, m: usize, path: Path) {
        self.events.push(format!("path {m} {path:?}"));
    }
    fn release_list(&mut self, m: usize, list: List) {
        self.events.push(format!("list {m} {list:?}"));
    }
    fn has_metadata(&mut self, m: usize) -> bool {
        self.modules[m].metadata
    }
    fn release_metadata(&mut self, m: usize) {
        self.events.push(format!("metadata {m}"));
    }
    fn release(&mut self, m: usize) {
        self.events.push(format!("release {m}"));
    }
}

fn storage(m: usize, metadata: bool) -> Vec<String> {
    let mut out = vec![
        format!("path {m} Name"),
        format!("path {m} Binary"),
        format!("path {m} Data"),
        format!("list {m} Sources"),
        format!("list {m} Outputs"),
        format!("list {m} Encoders"),
        format!("list {m} Services"),
    ];
    if metadata {
        out.push(format!("metadata {m}"));
    }
    out.push(format!("release {m}"));
    out
}

#[test]
fn null_module_is_a_no_op() {
    let mut host = Host::with(2);
    host.chain(true, &[0, 1]);
    free_module(&mut host, None);
    assert!(host.events.is_empty());
    assert_eq!(host.list(true), [0, 1]);
}

#[test]
fn library_callbacks_run_free_locale_then_unload() {
    for bits in 0..16u8 {
        let mut host = Host::with(1);
        host.modules[0] = Module {
            library: bits & 1 != 0,
            free_locale: bits & 2 != 0,
            loaded: bits & 4 != 0,
            unload: bits & 8 != 0,
            enabled: true,
            ..Module::default()
        };
        host.first = Some(0);
        free_module(&mut host, Some(0));
        let m = host.modules[0];
        let mut expected = Vec::new();
        if m.library && m.free_locale {
            expected.push("free_locale 0".to_owned());
        }
        if m.library && m.loaded && m.unload {
            expected.push("unload 0".to_owned());
        }
        expected.push("set_first true None".to_owned());
        expected.extend(storage(0, false));
        assert_eq!(host.events, expected, "bits {bits:04b}");
    }
}

#[test]
fn unlinks_from_its_own_list_at_every_position() {
    for enabled in [true, false] {
        for victim in 0..4 {
            let mut host = Host::with(6);
            host.chain(enabled, &[0, 1, 2, 3]);
            host.chain(!enabled, &[4, 5]);
            free_module(&mut host, Some(victim));
            let expected: Vec<usize> = (0..4).filter(|&id| id != victim).collect();
            assert_eq!(host.list(enabled), expected, "{enabled} {victim}");
            assert_eq!(host.list(!enabled), [4, 5], "{enabled} {victim}");
            let link = if victim == 0 {
                format!("set_first {enabled} Some(1)")
            } else {
                let next = (victim < 3).then_some(victim + 1);
                format!("set_next {} {next:?}", victim - 1)
            };
            assert_eq!(host.events[0], link, "{enabled} {victim}");
            assert_eq!(host.events[1..], storage(victim, false)[..]);
        }
    }
}

#[test]
fn a_module_on_neither_list_only_releases() {
    let mut host = Host::with(4);
    host.chain(true, &[0, 1]);
    host.chain(false, &[2]);
    host.modules[3].enabled = false;
    free_module(&mut host, Some(3));
    assert_eq!(host.events, storage(3, false));
    assert_eq!(host.list(true), [0, 1]);
    assert_eq!(host.list(false), [2]);
}

#[test]
fn a_disabled_module_is_not_looked_for_on_the_enabled_list() {
    // The C picks the list by load state alone: a module whose state says
    // disabled but which sits on the enabled list stays linked there.
    let mut host = Host::with(2);
    host.chain(true, &[0, 1]);
    host.modules[1].enabled = false;
    free_module(&mut host, Some(1));
    assert_eq!(host.events, storage(1, false));
    assert_eq!(host.list(true), [0, 1]);
}

#[test]
fn metadata_is_released_only_when_present() {
    let mut host = Host::with(1);
    host.modules[0].metadata = true;
    free_module(&mut host, Some(0));
    assert_eq!(host.events, storage(0, true));
}
