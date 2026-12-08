//! Tier 1 unit tests for `obs_core::module_create_disabled` (#5642).
//!
//! Mirrors every assertion of `test/cmocka/test_create_disabled_module.c` plus
//! step-order verification, NULL/empty path handling, duplicate-name prepend,
//! and snapshot-at-creation metadata behavior.

use std::collections::HashMap;

use obs_core::module_create_disabled::{DisabledModuleEnv, create_disabled_module};

const OBS_MODULE_INVALID: i32 = 0;
const OBS_MODULE_MISSING: i32 = 2;
const OBS_MODULE_DISABLED: i32 = 3;
const OBS_MODULE_DISABLED_SAFE: i32 = 4;
const OBS_MODULE_FAILED_TO_OPEN: i32 = 5;
const OBS_MODULE_FAILED_TO_INITIALIZE: i32 = 6;

const OBS_MODULE_TYPE_UNDEFINED: i32 = 0;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct FakeDarray {
    array_is_null: bool,
    num: usize,
    capacity: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct FakeMetadata {
    display_name: String,
    id: String,
    version: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct FakeModule {
    bin_path_alloc_id: Option<usize>,
    bin_path: Option<String>,
    file_from_alloc_id: Option<usize>,
    file_offset: Option<usize>,
    file: Option<String>,
    mod_name: Option<String>,
    data_path_alloc_id: Option<usize>,
    data_path: Option<String>,
    module_lib_is_null: bool,
    loaded: bool,
    load_state: i32,
    module_type: i32,
    callbacks_all_null: bool,
    metadata: Option<FakeMetadata>,
    next: Option<usize>,
    sources: FakeDarray,
    outputs: FakeDarray,
    encoders: FakeDarray,
    services: FakeDarray,
}

impl FakeModule {
    fn zeroed() -> Self {
        Self {
            bin_path_alloc_id: None,
            bin_path: None,
            file_from_alloc_id: None,
            file_offset: None,
            file: None,
            mod_name: None,
            data_path_alloc_id: None,
            data_path: None,
            module_lib_is_null: true,
            loaded: false,
            load_state: 0,
            module_type: OBS_MODULE_TYPE_UNDEFINED,
            callbacks_all_null: true,
            metadata: None,
            next: None,
            sources: FakeDarray {
                array_is_null: true,
                num: 0,
                capacity: 0,
            },
            outputs: FakeDarray {
                array_is_null: true,
                num: 0,
                capacity: 0,
            },
            encoders: FakeDarray {
                array_is_null: true,
                num: 0,
                capacity: 0,
            },
            services: FakeDarray {
                array_is_null: true,
                num: 0,
                capacity: 0,
            },
        }
    }
}

struct FakeEnv {
    ext: &'static str,
    next_alloc_id: usize,
    allocs: HashMap<usize, String>,
    draft: Option<FakeModule>,
    modules: Vec<FakeModule>,
    first_disabled_module: Option<usize>,
    outputs: Vec<Option<usize>>,
    manifests: HashMap<String, FakeMetadata>,
    events: Vec<&'static str>,
}

impl FakeEnv {
    fn new(ext: &'static str) -> Self {
        Self {
            ext,
            next_alloc_id: 1,
            allocs: HashMap::new(),
            draft: None,
            modules: Vec::new(),
            first_disabled_module: None,
            outputs: Vec::new(),
            manifests: HashMap::new(),
            events: Vec::new(),
        }
    }

    fn alloc_out_slot(&mut self) -> usize {
        let slot = self.outputs.len();
        self.outputs.push(None);
        slot
    }

    fn create(
        &mut self,
        path: Option<&'static str>,
        data_path: Option<&'static str>,
        load_state: i32,
    ) -> (bool, usize) {
        let slot = self.alloc_out_slot();
        let ok = create_disabled_module(self, slot, path, data_path, load_state);
        let id = self.outputs[slot].expect("out slot must receive created module");
        (ok, id)
    }

    fn get_disabled_module(&self, name: &str) -> Option<usize> {
        let mut cur = self.first_disabled_module;
        while let Some(id) = cur {
            let m = &self.modules[id];
            if m.mod_name.as_deref() == Some(name) {
                return Some(id);
            }
            cur = m.next;
        }
        None
    }

    fn draft_mut(&mut self) -> &mut FakeModule {
        self.draft.as_mut().expect("no active zeroed draft")
    }
}

impl DisabledModuleEnv for FakeEnv {
    type Draft = ();
    type Module = Option<usize>;
    type OutSlot = usize;
    type Path = Option<&'static str>;
    type OwnedStr = Option<usize>;
    type FileName = Option<(usize, usize)>;
    type LoadState = i32;

    fn with_zeroed_draft<F>(&mut self, body: F)
    where
        F: FnOnce(&mut Self, Self::Draft),
    {
        self.events.push("with_zeroed_draft:enter");
        assert!(self.draft.is_none(), "nested draft not expected");
        self.draft = Some(FakeModule::zeroed());
        body(self, ());
        self.draft = None;
        self.events.push("with_zeroed_draft:exit");
    }

    fn dup_string(&mut self, value: Self::Path) -> Self::OwnedStr {
        self.events.push("dup_string");
        let s = value?;
        let id = self.next_alloc_id;
        self.next_alloc_id += 1;
        self.allocs.insert(id, s.to_owned());
        Some(id)
    }

    fn set_bin_path(&mut self, _draft: Self::Draft, bin_path: Self::OwnedStr) {
        self.events.push("set_bin_path");
        let text = bin_path.map(|id| self.allocs[&id].clone());
        let d = self.draft_mut();
        d.bin_path_alloc_id = bin_path;
        d.bin_path = text;
    }

    fn file_name(&mut self, bin_path: Self::OwnedStr) -> Self::FileName {
        self.events.push("file_name");
        let id = bin_path?;
        let s = &self.allocs[&id];
        let offset = s.rfind('/').map_or(0, |pos| pos + 1);
        Some((id, offset))
    }

    fn set_file(&mut self, _draft: Self::Draft, file: Self::FileName) {
        self.events.push("set_file");
        let text = file.map(|(id, offset)| self.allocs[&id][offset..].to_owned());
        let d = self.draft_mut();
        d.file_from_alloc_id = file.map(|(id, _)| id);
        d.file_offset = file.map(|(_, offset)| offset);
        d.file = text;
    }

    fn module_name(&mut self, file: Self::FileName) -> Self::OwnedStr {
        self.events.push("module_name");
        let (id, offset) = file?;
        let slice = &self.allocs[&id][offset..];
        let ext_len = self.ext.len();
        if slice.len() <= ext_len {
            return None;
        }
        let trimmed = slice[..slice.len() - ext_len].to_owned();
        let alloc_id = self.next_alloc_id;
        self.next_alloc_id += 1;
        self.allocs.insert(alloc_id, trimmed);
        Some(alloc_id)
    }

    fn set_mod_name(&mut self, _draft: Self::Draft, mod_name: Self::OwnedStr) {
        self.events.push("set_mod_name");
        let text = mod_name.map(|id| self.allocs[&id].clone());
        self.draft_mut().mod_name = text;
    }

    fn set_data_path(&mut self, _draft: Self::Draft, data_path: Self::OwnedStr) {
        self.events.push("set_data_path");
        let text = data_path.map(|id| self.allocs[&id].clone());
        let d = self.draft_mut();
        d.data_path_alloc_id = data_path;
        d.data_path = text;
    }

    fn first_disabled_module(&mut self) -> Self::Module {
        self.events.push("first_disabled_module");
        self.first_disabled_module
    }

    fn set_next(&mut self, _draft: Self::Draft, next: Self::Module) {
        self.events.push("set_next");
        self.draft_mut().next = next;
    }

    fn set_load_state(&mut self, _draft: Self::Draft, state: Self::LoadState) {
        self.events.push("set_load_state");
        self.draft_mut().load_state = state;
    }

    fn init_sources(&mut self, _draft: Self::Draft) {
        self.events.push("init_sources");
        self.draft_mut().sources = FakeDarray {
            array_is_null: true,
            num: 0,
            capacity: 0,
        };
    }

    fn init_outputs(&mut self, _draft: Self::Draft) {
        self.events.push("init_outputs");
        self.draft_mut().outputs = FakeDarray {
            array_is_null: true,
            num: 0,
            capacity: 0,
        };
    }

    fn init_encoders(&mut self, _draft: Self::Draft) {
        self.events.push("init_encoders");
        self.draft_mut().encoders = FakeDarray {
            array_is_null: true,
            num: 0,
            capacity: 0,
        };
    }

    fn init_services(&mut self, _draft: Self::Draft) {
        self.events.push("init_services");
        self.draft_mut().services = FakeDarray {
            array_is_null: true,
            num: 0,
            capacity: 0,
        };
    }

    fn load_metadata(&mut self, _draft: Self::Draft) {
        self.events.push("load_metadata");
        let data_path = self.draft_mut().data_path.clone();
        if let Some(dir) = data_path
            && let Some(meta) = self.manifests.get(&dir).cloned()
        {
            self.draft_mut().metadata = Some(meta);
        }
    }

    fn clone_draft(&mut self, _draft: Self::Draft) -> Self::Module {
        self.events.push("clone_draft");
        let snapshot = self
            .draft
            .as_ref()
            .expect("draft must be active when cloning")
            .clone();
        let id = self.modules.len();
        self.modules.push(snapshot);
        Some(id)
    }

    fn store_output(&mut self, out: Self::OutSlot, module: Self::Module) {
        self.events.push("store_output");
        self.outputs[out] = module;
    }

    fn set_first_disabled_module(&mut self, module: Self::Module) {
        self.events.push("set_first_disabled_module");
        self.first_disabled_module = module;
    }
}

#[test]
fn initialized_owned_fields_and_exact_step_order() {
    let mut env = FakeEnv::new(".so");
    let (ok, id) = env.create(
        Some("absent/owned.so"),
        Some("data-dir"),
        OBS_MODULE_DISABLED_SAFE,
    );
    assert!(ok);

    let m = &env.modules[id];
    assert_eq!(m.bin_path.as_deref(), Some("absent/owned.so"));
    assert_eq!(m.data_path.as_deref(), Some("data-dir"));
    assert_eq!(m.file_from_alloc_id, m.bin_path_alloc_id);
    assert_eq!(m.file_offset, Some("absent/".len()));
    assert_eq!(m.file.as_deref(), Some("owned.so"));
    assert_eq!(m.mod_name.as_deref(), Some("owned"));
    assert_eq!(env.get_disabled_module("owned"), Some(id));
    assert_eq!(m.load_state, OBS_MODULE_DISABLED_SAFE);
    assert_eq!(m.module_type, OBS_MODULE_TYPE_UNDEFINED);
    assert!(!m.loaded);
    assert!(m.module_lib_is_null);
    assert!(m.callbacks_all_null);
    assert!(m.metadata.is_none());
    assert!(m.next.is_none());
    for arr in [&m.sources, &m.outputs, &m.encoders, &m.services] {
        assert!(arr.array_is_null);
        assert_eq!(arr.num, 0);
        assert_eq!(arr.capacity, 0);
    }

    assert_eq!(
        env.events,
        [
            "with_zeroed_draft:enter",
            "dup_string",
            "set_bin_path",
            "file_name",
            "set_file",
            "module_name",
            "set_mod_name",
            "dup_string",
            "set_data_path",
            "first_disabled_module",
            "set_next",
            "set_load_state",
            "init_sources",
            "init_outputs",
            "init_encoders",
            "init_services",
            "load_metadata",
            "clone_draft",
            "store_output",
            "set_first_disabled_module",
            "with_zeroed_draft:exit",
        ]
    );
}

#[test]
fn states_duplicates_and_prepend() {
    let mut env = FakeEnv::new(".so");
    let states = [
        OBS_MODULE_INVALID,
        OBS_MODULE_MISSING,
        OBS_MODULE_DISABLED,
        OBS_MODULE_DISABLED_SAFE,
        OBS_MODULE_FAILED_TO_OPEN,
        OBS_MODULE_FAILED_TO_INITIALIZE,
    ];
    let mut previous = None;
    for load_state in states {
        let (ok, id) = env.create(Some("duplicate.so"), Some("data-dir"), load_state);
        assert!(ok);
        assert_ne!(Some(id), previous);
        assert_eq!(env.modules[id].next, previous);
        assert_eq!(env.modules[id].load_state, load_state);
        assert_eq!(env.get_disabled_module("duplicate"), Some(id));
        previous = Some(id);
    }
    assert_eq!(env.first_disabled_module, previous);
    assert_eq!(env.modules.len(), states.len());
}

#[test]
fn metadata_is_loaded_at_creation() {
    let mut env = FakeEnv::new(".so");
    env.manifests.insert(
        "data-dir".to_owned(),
        FakeMetadata {
            display_name: "Shown".to_owned(),
            id: "disabled.id".to_owned(),
            version: "1.2".to_owned(),
        },
    );

    let (ok, first) = env.create(Some("manifest.so"), Some("data-dir"), OBS_MODULE_DISABLED);
    assert!(ok);
    let m = &env.modules[first];
    assert_eq!(
        m.metadata.as_ref().map(|meta| meta.display_name.as_str()),
        Some("Shown")
    );
    assert_eq!(
        m.metadata.as_ref().map(|meta| meta.id.as_str()),
        Some("disabled.id")
    );
    assert_eq!(
        m.metadata.as_ref().map(|meta| meta.version.as_str()),
        Some("1.2")
    );
    assert_eq!(m.mod_name.as_deref(), Some("manifest"));
    assert_eq!(env.get_disabled_module("manifest"), Some(first));
    assert_eq!(env.get_disabled_module("Shown"), None);

    // Removing the manifest afterwards leaves the already-created module's metadata intact,
    // while a newly created module observes the absence of the manifest.
    env.manifests.remove("data-dir");
    assert_eq!(
        env.modules[first]
            .metadata
            .as_ref()
            .map(|meta| meta.id.as_str()),
        Some("disabled.id")
    );

    let (ok2, second) = env.create(
        Some("manifest.so"),
        Some("data-dir"),
        OBS_MODULE_FAILED_TO_OPEN,
    );
    assert!(ok2);
    assert!(env.modules[second].metadata.is_none());
    assert_eq!(env.modules[second].next, Some(first));
    assert_eq!(env.get_disabled_module("manifest"), Some(second));
}

#[test]
fn null_and_empty_paths_are_forwarded_faithfully() {
    let mut env = FakeEnv::new(".so");
    let (ok_null, id_null) = env.create(None, None, OBS_MODULE_DISABLED);
    assert!(ok_null);
    let m_null = &env.modules[id_null];
    assert!(m_null.bin_path.is_none());
    assert!(m_null.file.is_none());
    assert!(m_null.mod_name.is_none());
    assert!(m_null.data_path.is_none());

    let (ok_empty, id_empty) = env.create(Some(""), Some(""), OBS_MODULE_MISSING);
    assert!(ok_empty);
    let m_empty = &env.modules[id_empty];
    assert_eq!(m_empty.bin_path.as_deref(), Some(""));
    assert_eq!(m_empty.file.as_deref(), Some(""));
    assert!(m_empty.mod_name.is_none());
    assert_eq!(m_empty.data_path.as_deref(), Some(""));
    assert_eq!(m_empty.next, Some(id_null));
}
