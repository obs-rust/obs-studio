//! Tier 1: `obs_util::window_helpers_metadata`, the metadata functions split
//! from `window-helpers.c`.
//!
//! The `characterize_*` cases port `test/cmocka/test_window_helpers_metadata.c`
//! 1:1: the same cases, values and expectations, with a fake [`Host`] standing
//! in for the real windows and Win32 calls. The C test creates windows; the
//! fake host returns what those windows would report, so the safe core is
//! exercised without a window.
//!
//! The `edge_*` cases cover the paths the C test leaves to Tier 3: a child of
//! another process, an executable basename, and a process image name without a
//! backslash.

use std::collections::HashMap;

use obs_util::window_helpers_metadata::{
    Host, SavedFields, build_window_strings, is_uwp_window, uwp_actual_window, window_class,
    window_exe, window_title,
};

const CURRENT_PROCESS: u32 = 100;

#[derive(Default)]
struct FakeHost {
    current_process: u32,
    classes: HashMap<u32, Vec<u8>>,
    titles: HashMap<u32, Vec<u8>>,
    text_failures: Vec<u32>,
    process_ids: HashMap<u32, u32>,
    images: HashMap<u32, Vec<u8>>,
    children: HashMap<u32, Vec<u32>>,
}

impl FakeHost {
    fn new() -> Self {
        Self {
            current_process: CURRENT_PROCESS,
            ..Self::default()
        }
    }
}

impl Host for FakeHost {
    type Handle = u32;

    fn class_name(&self, window: Self::Handle) -> Option<Vec<u8>> {
        self.classes.get(&window).cloned()
    }

    fn text_length(&self, window: Self::Handle) -> usize {
        self.titles.get(&window).map_or(0, Vec::len)
    }

    fn window_text(&self, window: Self::Handle, len: usize) -> Option<Vec<u8>> {
        if self.text_failures.contains(&window) {
            return None;
        }

        self.titles
            .get(&window)
            .map(|text| text[..text.len().min(len)].to_vec())
    }

    fn thread_process_id(&self, window: Self::Handle) -> u32 {
        self.process_ids.get(&window).copied().unwrap_or(0)
    }

    fn current_process_id(&self) -> u32 {
        self.current_process
    }

    fn process_image_name(&self, process_id: u32) -> Option<Vec<u8>> {
        self.images.get(&process_id).cloned()
    }

    fn find_window_ex(
        &self,
        parent: Self::Handle,
        after: Option<Self::Handle>,
    ) -> Option<Self::Handle> {
        let children = self.children.get(&parent)?;

        match after {
            None => children.first().copied(),
            Some(after) => {
                let index = children.iter().position(|&child| child == after)?;
                children.get(index + 1).copied()
            }
        }
    }
}

fn saved(class: Option<&[u8]>, title: Option<&[u8]>, exe: Option<&[u8]>) -> SavedFields {
    SavedFields {
        class: class.map(|value| value.to_vec()),
        title: title.map(|value| value.to_vec()),
        exe: exe.map(|value| value.to_vec()),
    }
}

#[test]
fn characterize_build_strings_null_three_nulls() {
    assert_eq!(build_window_strings(None), saved(None, None, None));
}

#[test]
fn characterize_build_strings_two_fields_nothing() {
    assert_eq!(
        build_window_strings(Some(b"title:class")),
        saved(None, None, None)
    );
}

#[test]
fn characterize_build_strings_three_fields() {
    assert_eq!(
        build_window_strings(Some(b"title:class:exe")),
        saved(Some(b"class"), Some(b"title"), Some(b"exe"))
    );
}

#[test]
fn characterize_build_strings_empty_fields() {
    assert_eq!(build_window_strings(Some(b"::")), saved(None, None, None));
}

#[test]
fn characterize_build_strings_extra_fields() {
    assert_eq!(
        build_window_strings(Some(b"a:b:c:d")),
        saved(Some(b"b"), Some(b"a"), Some(b"c"))
    );
}

#[test]
fn characterize_build_strings_hash_and_colon_order() {
    assert_eq!(
        build_window_strings(Some(b"t#22x:#3Ay:e#3A")),
        saved(Some(b":y"), Some(b"t#x"), Some(b"e:"))
    );
}

#[test]
fn characterize_build_strings_parameter_order_class_title_exe() {
    assert_eq!(
        build_window_strings(Some(b"the title:the class:the exe")),
        saved(Some(b"the class"), Some(b"the title"), Some(b"the exe"))
    );
}

#[test]
fn characterize_title_no_title() {
    let mut host = FakeHost::new();
    host.titles.insert(1, Vec::new());

    assert_eq!(window_title(&host, 1), None);
}

#[test]
fn characterize_title_short() {
    let mut host = FakeHost::new();
    host.titles.insert(1, b"short title".to_vec());

    assert_eq!(window_title(&host, 1), Some(b"short title".to_vec()));
}

#[test]
fn characterize_title_1024_stack() {
    let mut host = FakeHost::new();
    host.titles.insert(1, vec![b'x'; 1024]);

    assert_eq!(window_title(&host, 1), Some(vec![b'x'; 1024]));
}

#[test]
fn characterize_title_1025_heap() {
    let mut host = FakeHost::new();
    host.titles.insert(1, vec![b'y'; 1025]);

    assert_eq!(window_title(&host, 1), Some(vec![b'y'; 1025]));
}

#[test]
fn characterize_title_get_window_text_failure() {
    let mut host = FakeHost::new();
    host.titles.insert(1, b"fail".to_vec());
    host.text_failures.push(1);

    assert_eq!(window_title(&host, 1), None);
}

#[test]
fn characterize_class_writes() {
    let mut host = FakeHost::new();
    host.classes
        .insert(1, b"ObsWindowHelpersMetadataClass".to_vec());

    assert_eq!(
        window_class(&host, 1),
        Some(b"ObsWindowHelpersMetadataClass".to_vec())
    );
}

#[test]
fn characterize_class_failure() {
    let host = FakeHost::new();

    assert_eq!(window_class(&host, 1), None);
}

#[test]
fn characterize_exe_own_process_false() {
    let mut host = FakeHost::new();
    host.process_ids.insert(1, CURRENT_PROCESS);
    host.images
        .insert(CURRENT_PROCESS, b"C:\\App\\own.exe".to_vec());

    assert_eq!(window_exe(&host, 1), None);
}

#[test]
fn characterize_exe_invalid_window_unknown() {
    let host = FakeHost::new();

    assert_eq!(window_exe(&host, 1), Some(b"unknown".to_vec()));
}

#[test]
fn characterize_uwp_window_classes() {
    let mut host = FakeHost::new();
    host.classes.insert(1, b"ApplicationFrameWindow".to_vec());
    host.classes
        .insert(2, b"WinUIDesktopWin32WindowClass".to_vec());
    host.classes
        .insert(3, b"ObsWindowHelpersMetadataOther".to_vec());

    assert!(is_uwp_window(&host, 1));
    assert!(is_uwp_window(&host, 2));
    assert!(!is_uwp_window(&host, 3));
    assert!(!is_uwp_window(&host, 4));
}

#[test]
fn characterize_uwp_actual_no_child() {
    let mut host = FakeHost::new();
    host.process_ids.insert(1, CURRENT_PROCESS);

    assert_eq!(uwp_actual_window(&host, 1), None);
}

#[test]
fn characterize_uwp_actual_same_pid_child_null() {
    let mut host = FakeHost::new();
    host.process_ids.insert(1, CURRENT_PROCESS);
    host.process_ids.insert(2, CURRENT_PROCESS);
    host.children.insert(1, vec![2]);

    assert_eq!(uwp_actual_window(&host, 1), None);
}

#[test]
fn edge_exe_basename() {
    let mut host = FakeHost::new();
    host.process_ids.insert(1, 200);
    host.images
        .insert(200, b"C:\\Program Files\\App\\app.exe".to_vec());

    assert_eq!(window_exe(&host, 1), Some(b"app.exe".to_vec()));
}

#[test]
fn edge_exe_without_backslash_unknown() {
    let mut host = FakeHost::new();
    host.process_ids.insert(1, 200);
    host.images.insert(200, b"app.exe".to_vec());

    assert_eq!(window_exe(&host, 1), Some(b"unknown".to_vec()));
}

#[test]
fn edge_uwp_actual_skips_same_pid_child() {
    let mut host = FakeHost::new();
    host.process_ids.insert(1, CURRENT_PROCESS);
    host.process_ids.insert(2, CURRENT_PROCESS);
    host.process_ids.insert(3, 200);
    host.children.insert(1, vec![2, 3]);

    assert_eq!(uwp_actual_window(&host, 1), Some(3));
}

#[test]
fn edge_build_strings_empty_string_nothing() {
    assert_eq!(build_window_strings(Some(b"")), saved(None, None, None));
}

#[test]
fn edge_build_strings_empty_class_only() {
    assert_eq!(
        build_window_strings(Some(b"a::c")),
        saved(None, Some(b"a"), Some(b"c"))
    );
}
