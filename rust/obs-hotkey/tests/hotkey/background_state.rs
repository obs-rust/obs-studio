//! One-for-one assertions from test_hotkey_background_state.c.
use obs_hotkey::background_state::{Backend, NATIVE, query};
use std::cell::Cell;

struct Recording<'a> {
    success: bool,
    state: i32,
    flags: u32,
    output: Option<&'a Cell<u32>>,
    events: Vec<&'static str>,
    held: bool,
}
impl Backend for Recording<'_> {
    fn lock(&mut self) -> bool {
        assert!(self.events.is_empty());
        if let Some(output) = self.output {
            assert_eq!(output.get(), 0);
        }
        self.events.push("lock");
        self.held = self.success;
        self.success
    }
    fn state(&mut self) -> i32 {
        assert!(self.held);
        self.events.push("state");
        self.state
    }
    fn flags(&mut self) -> u32 {
        assert!(self.held);
        self.events.push("flags");
        self.flags
    }
    fn unlock(&mut self) {
        assert!(self.held);
        if let Some(output) = self.output {
            assert_eq!(output.get(), self.flags);
        }
        self.events.push("unlock");
        self.state = NATIVE;
        self.flags = 0;
        self.held = false;
    }
}

fn compare(success: bool, with_flags: bool, state: i32, flags: u32) {
    let output = Cell::new(u32::MAX);
    let mut backend = Recording {
        success,
        state,
        flags,
        output: with_flags.then_some(&output),
        events: Vec::new(),
        held: false,
    };
    let result = query(&mut backend, with_flags.then_some(|value| output.set(value)));
    assert_eq!(result, if success { state } else { NATIVE });
    assert_eq!(
        output.get(),
        if with_flags {
            if success { flags } else { 0 }
        } else {
            u32::MAX
        }
    );
    let expected = if !success {
        vec!["lock"]
    } else if with_flags {
        vec!["lock", "state", "flags", "unlock"]
    } else {
        vec!["lock", "state", "unlock"]
    };
    assert_eq!(backend.events, expected);
    assert!(!backend.held);
}

#[test]
fn failed_lock() {
    compare(false, true, 1, u32::MAX);
    compare(false, false, 1, u32::MAX);
}

#[test]
fn states_and_flags() {
    for state in [0, 1, 2, 3, 4, 5, 6, 7, 8, 12345, i32::MIN, -1, i32::MAX] {
        for flags in [0, 1, 0x8000_0000, 0xa5a5_1234, u32::MAX] {
            compare(true, true, state, flags);
            compare(true, false, state, flags);
        }
    }
}
