//! Tier 1: `obs_canvas_rename_source` orchestration (#6593) over a recording
//! host. Mirrors `test_canvas_rules_callers::rename_source_signals` (the
//! main canvas also signals the core handler, another canvas only its own)
//! and pins the call order, the shared payload and the cleanup.
use obs_core::canvas_rename_source::{Host, rename_source};
use obs_core::canvas_rules;

const MAIN: u32 = 1;
const PROGRAM: u32 = 2 | 4 | 8;

#[derive(Default)]
struct Source {
    name: Option<Vec<u8>>,
    requested: Vec<u8>,
    canvas_alive: bool,
    /// The source left the canvas's name table after `canvas()`.
    left: bool,
    flags: u32,
    taken: Option<Vec<u8>>,
    flip_flags_on_canvas_signal: bool,
    rewrite_prev_on_source_signal: bool,
    rename_inside_source_signal: bool,
    calls: Vec<String>,
    raced_to: Option<Vec<u8>>,
    canvas_refs: i32,
}

/// The payload: (`new_name`, `prev_name`).
type Payload = (Option<Vec<u8>>, Option<Vec<u8>>);

fn show(name: Option<&[u8]>) -> String {
    name.map_or_else(
        || "(null)".into(),
        |n| String::from_utf8_lossy(n).into_owned(),
    )
}

impl Source {
    fn new(name: &[u8], requested: &[u8], flags: u32) -> Self {
        Self {
            name: Some(name.to_vec()),
            requested: requested.to_vec(),
            canvas_alive: true,
            flags,
            ..Self::default()
        }
    }
    fn signal(&mut self, who: &str, data: &Payload) {
        self.calls.push(format!(
            "signal {who} new={} prev={}",
            show(data.0.as_deref()),
            show(data.1.as_deref())
        ));
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct CanvasRef;

impl Host for Source {
    type Canvas = CanvasRef;
    type Names = Payload;
    type Data = Payload;

    fn canvas(&mut self) -> Option<CanvasRef> {
        self.calls.push("canvas".into());
        if self.canvas_alive {
            self.canvas_refs += 1;
            Some(CanvasRef)
        } else {
            None
        }
    }
    fn rename(&mut self, _canvas: CanvasRef) -> Option<Payload> {
        if self.left {
            self.calls.push("not listed".into());
            return None;
        }
        self.calls
            .push(format!("rename {}", show(Some(&self.requested))));
        let mut name = self.requested.clone();
        if self.taken.as_deref() == Some(&name[..]) {
            name.extend_from_slice(b" 2");
        }
        let previous = self.name.replace(name.clone());
        // Another thread renames the source right after this rename.
        if let Some(raced) = self.raced_to.take() {
            self.name = Some(raced);
        }
        Some((Some(name), previous))
    }
    fn data(&mut self, names: Payload) -> Payload {
        self.calls.push("data".into());
        names
    }
    fn signal_source(&mut self, data: &mut Payload) {
        self.signal("source", data);
        if self.rewrite_prev_on_source_signal {
            data.1 = Some(b"callback".to_vec());
        }
        if self.rename_inside_source_signal {
            self.name = Some(b"inside".to_vec());
        }
    }
    fn signal_canvas(&mut self, _canvas: CanvasRef, data: &mut Payload) {
        self.signal("canvas", data);
        if self.flip_flags_on_canvas_signal {
            self.flags ^= MAIN;
        }
    }
    fn flags(&self, _canvas: CanvasRef) -> u32 {
        self.flags
    }
    fn signal_global(&mut self, data: &mut Payload) {
        self.signal("core", data);
    }
    fn free_data(&mut self, _data: Payload) {
        self.calls.push("free_data".into());
    }
    fn release(&mut self, _canvas: CanvasRef) {
        self.calls.push("release".into());
        self.canvas_refs -= 1;
    }
}

fn run(source: &mut Source) -> Vec<String> {
    rename_source(source);
    assert_eq!(source.canvas_refs, 0, "the canvas reference is dropped");
    source.calls.clone()
}

#[test]
fn main_canvas_signals_source_canvas_then_core() {
    let mut source = Source::new(b"scene", b"scene 2", MAIN | PROGRAM);
    assert_eq!(
        run(&mut source),
        [
            "canvas",
            "rename scene 2",
            "data",
            "signal source new=scene 2 prev=scene",
            "signal canvas new=scene 2 prev=scene",
            "signal core new=scene 2 prev=scene",
            "free_data",
            "release",
        ]
    );
    assert_eq!(source.name.as_deref(), Some(&b"scene 2"[..]));
}

#[test]
fn other_canvas_keeps_the_rename_to_itself() {
    let mut source = Source::new(b"scene", b"renamed", PROGRAM);
    let calls = run(&mut source);
    assert!(calls.iter().all(|call| !call.starts_with("signal core")));
    assert!(calls.contains(&"signal canvas new=renamed prev=scene".to_string()));
}

#[test]
fn no_live_canvas_does_nothing() {
    let mut source = Source::new(b"scene", b"renamed", MAIN);
    source.canvas_alive = false;
    assert_eq!(run(&mut source), ["canvas"]);
    assert_eq!(source.name.as_deref(), Some(&b"scene"[..]));
}

/// #7742: another thread removes the source between the two steps.
#[test]
fn a_source_that_left_its_canvas_keeps_its_name_and_nobody_is_told() {
    let mut source = Source::new(b"scene", b"renamed", MAIN);
    source.left = true;
    assert_eq!(run(&mut source), ["canvas", "not listed", "release"]);
    assert_eq!(source.name.as_deref(), Some(&b"scene"[..]));
}

#[test]
fn new_name_is_the_one_the_rename_gave() {
    let mut source = Source::new(b"a", b"b", MAIN);
    source.taken = Some(b"b".to_vec());
    let calls = run(&mut source);
    assert!(calls.contains(&"signal source new=b 2 prev=a".to_string()));
    // A rename made inside a callback does not reach the payload.
    let mut source = Source::new(b"a", b"b", MAIN);
    source.rename_inside_source_signal = true;
    let calls = run(&mut source);
    assert!(calls.contains(&"signal core new=b prev=a".to_string()));
    assert_eq!(source.name.as_deref(), Some(&b"inside"[..]));
}

#[test]
fn a_rename_by_another_thread_does_not_reach_the_payload() {
    let mut source = Source::new(b"a", b"b", MAIN);
    source.raced_to = Some(b"c".to_vec());
    let calls = run(&mut source);
    for who in ["source", "canvas", "core"] {
        assert!(calls.contains(&format!("signal {who} new=b prev=a")));
    }
    assert_eq!(source.name.as_deref(), Some(&b"c"[..]));
}

#[test]
fn payload_is_shared_by_every_signal() {
    let mut source = Source::new(b"a", b"b", MAIN);
    source.rewrite_prev_on_source_signal = true;
    let calls = run(&mut source);
    assert!(calls.contains(&"signal canvas new=b prev=callback".to_string()));
    assert!(calls.contains(&"signal core new=b prev=callback".to_string()));
}

#[test]
fn flags_are_read_after_the_canvas_signal() {
    let mut on_main = Source::new(b"a", b"b", MAIN);
    on_main.flip_flags_on_canvas_signal = true;
    assert!(
        run(&mut on_main)
            .iter()
            .all(|c| !c.starts_with("signal core"))
    );

    let mut elsewhere = Source::new(b"a", b"b", PROGRAM);
    elsewhere.flip_flags_on_canvas_signal = true;
    assert!(
        run(&mut elsewhere)
            .iter()
            .any(|c| c.starts_with("signal core"))
    );
}

#[test]
fn null_old_name_is_an_empty_prev_name() {
    let mut source = Source::new(b"", b"b", MAIN);
    source.name = None;
    let calls = run(&mut source);
    assert!(calls.contains(&"signal source new=b prev=(null)".to_string()));
}

#[test]
fn global_rule_is_the_main_flag() {
    for flags in [0, MAIN, PROGRAM, MAIN | PROGRAM, u32::MAX, !MAIN] {
        let mut source = Source::new(b"a", b"b", flags);
        let core = run(&mut source)
            .iter()
            .any(|c| c.starts_with("signal core"));
        assert_eq!(core, canvas_rules::global_signals(flags), "{flags:#x}");
        assert_eq!(core, flags & MAIN != 0, "{flags:#x}");
    }
}
