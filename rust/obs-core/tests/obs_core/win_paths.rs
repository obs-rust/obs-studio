//! Windows host behavior behind test_module_lists and test_find_data_file.
//! The generic search of user-added paths is covered in find_data_file.rs.

use obs_core::win_paths::{find_libobs_data_file, module_extension};

#[test]
fn module_lists_windows_suffix() {
    assert_eq!(module_extension(), c".dll");
}

#[test]
fn find_data_file_builtin_precedes_executable_directory() {
    let path = find_libobs_data_file(
        b"default.effect",
        |path| path == b"../../data/libobs/default.effect",
        |_| panic!("a working-directory hit must end the search"),
    );
    assert_eq!(path.unwrap(), b"../../data/libobs/default.effect");
}

#[test]
fn find_data_file_falls_back_without_normalizing_the_path() {
    let mut probes = Vec::new();
    let path = find_libobs_data_file(
        b"../sub\\name\xff",
        |candidate| {
            probes.push(candidate.to_vec());
            probes.len() == 2
        },
        |prefix| {
            assert_eq!(prefix, b"../../data/libobs/");
            Some([b"D:/OBS/bin/64bit/".as_slice(), prefix].concat())
        },
    );
    assert_eq!(probes.len(), 2);
    assert_eq!(probes[0], b"../../data/libobs/../sub\\name\xff");
    assert_eq!(
        probes[1],
        b"D:/OBS/bin/64bit/../../data/libobs/../sub\\name\xff"
    );
    assert_eq!(path.unwrap(), probes[1]);
}

#[test]
fn find_data_file_missing_builtin_path() {
    for root in [None, Some(b"C:/data/libobs/".to_vec())] {
        let mut probes = Vec::new();
        let path = find_libobs_data_file(
            b"absent",
            |candidate| {
                probes.push(candidate.to_vec());
                false
            },
            |_| root.clone(),
        );
        assert_eq!(path, None);
        assert_eq!(probes.len(), if root.is_some() { 2 } else { 1 });
        assert_eq!(probes[0], b"../../data/libobs/absent");
        if root.is_some() {
            assert_eq!(probes[1], b"C:/data/libobs/absent");
        }
    }
}

#[test]
fn find_data_file_empty_name_still_probes_the_directory() {
    let result = find_libobs_data_file(b"", |_| true, |_| None);
    assert_eq!(result.unwrap(), b"../../data/libobs/");
}
