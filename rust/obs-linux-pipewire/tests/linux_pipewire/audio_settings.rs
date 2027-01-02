//! Tier 1 for the devices an audio stream lists and the settings it takes.

use std::ffi::CStr;

use obs_linux_pipewire::audio_settings::{
    DEFAULT_ID, DEFAULT_LABEL, MAX_MIXES, Nodes, channels, matches_direction, mix, pick_label,
};

fn ids(nodes: &Nodes) -> Vec<&CStr> {
    nodes.items().iter().map(|n| n.id.as_c_str()).collect()
}

fn labels(nodes: &Nodes) -> Vec<&CStr> {
    nodes.items().iter().map(|n| n.label.as_c_str()).collect()
}

#[test]
fn the_capture_lists_sources_and_duplex_nodes() {
    for class in [c"Audio/Source", c"Audio/Source/Virtual", c"Audio/Duplex"] {
        assert!(matches_direction(Some(class), false), "{class:?}");
    }
    for class in [
        c"Audio/Sink",
        c"Video/Source",
        c"Stream/Output/Audio",
        c"Audio",
    ] {
        assert!(!matches_direction(Some(class), false), "{class:?}");
    }
}

#[test]
fn the_output_lists_sinks_and_duplex_nodes() {
    for class in [c"Audio/Sink", c"Audio/Sink/Virtual", c"Audio/Duplex"] {
        assert!(matches_direction(Some(class), true), "{class:?}");
    }
    for class in [
        c"Audio/Source",
        c"Video/Sink",
        c"Stream/Input/Audio",
        c"Audio/Sin",
    ] {
        assert!(!matches_direction(Some(class), true), "{class:?}");
    }
}

#[test]
fn a_node_without_a_media_class_is_in_no_list() {
    for for_output in [false, true] {
        assert!(!matches_direction(None, for_output));
        assert!(!matches_direction(Some(c""), for_output));
    }
}

#[test]
fn a_node_is_labelled_by_its_description_then_nick_then_name() {
    let (desc, nick, name) = (Some(c"Scarlett 2i2"), Some(c"2i2"), Some(c"alsa_input.usb"));
    assert_eq!(pick_label(desc, nick, name), c"Scarlett 2i2");
    assert_eq!(pick_label(Some(c""), nick, name), c"2i2");
    assert_eq!(pick_label(None, Some(c""), name), c"alsa_input.usb");
    assert_eq!(pick_label(None, None, Some(c"")), c"Default");
    assert_eq!(pick_label(None, None, None), c"Default");
}

#[test]
fn a_list_starts_with_default() {
    for for_output in [false, true] {
        let nodes = Nodes::new(for_output);
        assert_eq!(ids(&nodes), [DEFAULT_ID]);
        assert_eq!(labels(&nodes), [DEFAULT_LABEL]);
    }
}

#[test]
fn a_list_holds_each_node_name_once_in_order() {
    let mut nodes = Nodes::new(false);
    let source = Some(c"Audio/Source");
    assert!(nodes.add(
        Some(c"alsa_input.usb"),
        Some(c"Scarlett 2i2"),
        Some(c"2i2"),
        source
    ));
    assert!(!nodes.add(Some(c"alsa_input.usb"), Some(c"Another"), None, source));
    assert!(!nodes.add(
        Some(c"alsa_output.usb"),
        Some(c"Speakers"),
        None,
        Some(c"Audio/Sink")
    ));
    assert!(nodes.add(
        Some(c"pw_duplex.1"),
        None,
        Some(c"Duplex"),
        Some(c"Audio/Duplex")
    ));
    assert!(nodes.add(Some(c"mic"), None, None, source));
    assert_eq!(
        ids(&nodes),
        [DEFAULT_ID, c"alsa_input.usb", c"pw_duplex.1", c"mic"]
    );
    assert_eq!(
        labels(&nodes),
        [DEFAULT_LABEL, c"Scarlett 2i2", c"Duplex", c"mic"]
    );
}

#[test]
fn a_node_without_a_name_or_named_default_is_not_added() {
    let mut nodes = Nodes::new(true);
    let sink = Some(c"Audio/Sink");
    assert!(!nodes.add(None, Some(c"Speakers"), None, sink));
    assert!(!nodes.add(Some(c""), Some(c"Speakers"), None, sink));
    assert!(!nodes.add(Some(c"default"), Some(c"Speakers"), None, sink));
    assert_eq!(labels(&nodes), [DEFAULT_LABEL]);
}

#[test]
fn a_list_grows_past_its_first_allocation() {
    let mut nodes = Nodes::new(false);
    for i in 0..100 {
        let name = std::ffi::CString::new(format!("node.{i}")).unwrap_or_default();
        assert!(nodes.add(Some(&name), None, None, Some(c"Audio/Source")));
    }
    assert_eq!(nodes.items().len(), 101);
    assert_eq!(nodes.items()[100].id.as_c_str(), c"node.99");
}

#[test]
fn a_node_name_that_is_not_utf8_is_kept_byte_for_byte() {
    let mut nodes = Nodes::new(false);
    let name = c"mic\xff\xfe";
    assert!(nodes.add(Some(name), None, None, Some(c"Audio/Source")));
    assert_eq!(nodes.items()[1].id.as_c_str(), name);
    assert_eq!(nodes.items()[1].label.as_c_str(), name);
}

#[test]
fn the_channels_setting_is_one_to_eight() {
    for (raw, want) in [
        (i64::MIN, 1),
        (-1, 1),
        (0, 1),
        (1, 1),
        (2, 2),
        (8, 8),
        (9, 8),
        (i64::MAX, 8),
    ] {
        assert_eq!(channels(raw), want, "{raw}");
    }
}

#[test]
fn the_mix_setting_outside_the_mixes_is_the_first() {
    for (raw, want) in [
        (i64::MIN, 0),
        (-1, 0),
        (0, 0),
        (1, 1),
        (5, 5),
        (6, 0),
        (i64::MAX, 0),
    ] {
        assert_eq!(mix(raw), want, "{raw}");
    }
    assert_eq!(MAX_MIXES, 6);
}
