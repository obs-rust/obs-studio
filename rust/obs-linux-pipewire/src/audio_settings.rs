//! The devices a PipeWire audio stream lists and the settings it takes
//! (`pipewire-audio.c.h`, `pipewire-audio-nodes.h`).
//!
//! The capture lists the server's sources and the output its sinks, both with
//! its duplex nodes, so that a user can pick one. The node names, labels and
//! media classes come from another process; the registry listener and the
//! property calls stay C.

use std::ffi::{CStr, CString};

use crate::audio_layout::MAX_CHANNELS;

/// `MAX_AUDIO_MIXES`: the mixes libobs has.
pub const MAX_MIXES: usize = 6;

/// The id and the label of the entry every list starts with.
pub const DEFAULT_ID: &CStr = c"default";
/// See [`DEFAULT_ID`].
pub const DEFAULT_LABEL: &CStr = c"Default";

/// Whether a node of `media_class` goes in the output's list (`for_output`)
/// or the capture's: duplex nodes go in both, sinks in the output's and
/// sources in the capture's. A node without a class goes in neither.
pub fn matches_direction(media_class: Option<&CStr>, for_output: bool) -> bool {
    let Some(class) = media_class.map(CStr::to_bytes) else {
        return false;
    };
    class.starts_with(b"Audio/Duplex")
        || class.starts_with(if for_output {
            b"Audio/Sink".as_slice()
        } else {
            b"Audio/Source".as_slice()
        })
}

/// The label of a node: its description, its nick, or its name, the first
/// that is not empty, and "Default" when all are.
pub fn pick_label<'a>(
    description: Option<&'a CStr>,
    nick: Option<&'a CStr>,
    name: Option<&'a CStr>,
) -> &'a CStr {
    [description, nick, name]
        .into_iter()
        .flatten()
        .find(|s| !s.is_empty())
        .unwrap_or(DEFAULT_LABEL)
}

/// One entry of a device list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Node {
    /// What the setting stores: the node name.
    pub id: CString,
    /// What the list shows.
    pub label: CString,
}

/// The device list of a capture or an output.
#[derive(Clone, Debug)]
pub struct Nodes {
    for_output: bool,
    items: Vec<Node>,
}

impl Nodes {
    /// A list that holds only "Default".
    pub fn new(for_output: bool) -> Self {
        Self {
            for_output,
            items: vec![Node {
                id: DEFAULT_ID.to_owned(),
                label: DEFAULT_LABEL.to_owned(),
            }],
        }
    }

    /// Adds a node the server announced, unless it has no name, is not of a
    /// media class this list shows, or a node of that name is in it. Returns
    /// whether it was added.
    pub fn add(
        &mut self,
        name: Option<&CStr>,
        description: Option<&CStr>,
        nick: Option<&CStr>,
        media_class: Option<&CStr>,
    ) -> bool {
        let Some(name) = name.filter(|n| !n.is_empty()) else {
            return false;
        };
        if !matches_direction(media_class, self.for_output)
            || self.items.iter().any(|n| n.id.as_c_str() == name)
        {
            return false;
        }
        self.items.push(Node {
            id: name.to_owned(),
            label: pick_label(description, nick, Some(name)).to_owned(),
        });
        true
    }

    /// The entries in the order they were added, "Default" first.
    pub fn items(&self) -> &[Node] {
        &self.items
    }
}

/// The channels of a capture or output setting: 1 to 8.
pub fn channels(raw: i64) -> u32 {
    const MAX: i64 = MAX_CHANNELS as i64;
    u32::try_from(raw.clamp(1, MAX)).unwrap_or(1)
}

/// The mix of an output setting: 0 to 5, otherwise 0.
pub fn mix(raw: i64) -> usize {
    usize::try_from(raw)
        .ok()
        .filter(|&m| m < MAX_MIXES)
        .unwrap_or(0)
}
