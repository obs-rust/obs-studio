//! Tier 1 mirrors every assertion of test_graphics_gpu_metadata.c.
use obs_graphics::gpu_metadata::{self as metadata, Entry, Host};

/* Distinct tokens stand in for the backend's string identities. */
const EMPTY: usize = 1;
const OWNED: usize = 2;
const STATIC_RENDERER: usize = 3;

#[derive(Default)]
struct Fixture {
    context: bool,
    callbacks: [bool; 4],
    texts: [Option<usize>; 2],
    memory: [u64; 2],
    calls: [u32; 4],
    logs: Vec<(i32, String)>,
}

impl Host for Fixture {
    type Text = Option<usize>;
    type Memory = u64;
    fn has_context(&self) -> bool {
        self.context
    }
    fn debug(&mut self, entry: Entry) {
        self.logs.push((
            400,
            format!("{}: called while not in a graphics context", entry.name()),
        ));
    }
    fn has_driver_version(&self) -> bool {
        assert!(
            self.context,
            "context must precede even callback field access"
        );
        self.callbacks[0]
    }
    fn driver_version(&mut self) -> Self::Text {
        assert!(self.context && self.callbacks[0]);
        self.calls[0] += 1;
        self.texts[0]
    }
    fn has_renderer(&self) -> bool {
        assert!(
            self.context,
            "context must precede even callback field access"
        );
        self.callbacks[1]
    }
    fn renderer(&mut self) -> Self::Text {
        assert!(self.context && self.callbacks[1]);
        self.calls[1] += 1;
        self.texts[1]
    }
    fn has_dmem(&self) -> bool {
        assert!(
            self.context,
            "context must precede even callback field access"
        );
        self.callbacks[2]
    }
    fn dmem(&mut self) -> Self::Memory {
        assert!(self.context && self.callbacks[2]);
        self.calls[2] += 1;
        self.memory[0]
    }
    fn has_smem(&self) -> bool {
        assert!(
            self.context,
            "context must precede even callback field access"
        );
        self.callbacks[3]
    }
    fn smem(&mut self) -> Self::Memory {
        assert!(self.context && self.callbacks[3]);
        self.calls[3] += 1;
        self.memory[1]
    }
}

#[test]
fn test_graphics_gpu_metadata_no_context() {
    let mut host = Fixture {
        callbacks: [true; 4],
        ..Fixture::default()
    };
    for (i, callbacks) in [true, false].into_iter().enumerate() {
        host.callbacks = [callbacks; 4];
        assert_eq!(metadata::get_driver_version(&mut host), None);
        assert_eq!(host.logs.len(), 4 * i + 1);
        assert_eq!(
            host.logs.last(),
            Some(&(
                400,
                "gs_get_driver_version: called while not in a graphics context".into()
            ))
        );
        assert_eq!(metadata::get_renderer(&mut host), None);
        assert_eq!(host.logs.len(), 4 * i + 2);
        assert_eq!(
            host.logs.last(),
            Some(&(
                400,
                "gs_get_renderer: called while not in a graphics context".into()
            ))
        );
        assert_eq!(metadata::get_gpu_dmem(&mut host), 0);
        assert_eq!(host.logs.len(), 4 * i + 3);
        assert_eq!(
            host.logs.last(),
            Some(&(
                400,
                "gs_get_gpu_dmem: called while not in a graphics context".into()
            ))
        );
        assert_eq!(metadata::get_gpu_smem(&mut host), 0);
        assert_eq!(host.logs.len(), 4 * i + 4);
        assert_eq!(
            host.logs.last(),
            Some(&(
                400,
                "gs_get_gpu_smem: called while not in a graphics context".into()
            ))
        );
        assert_eq!(host.calls, [0; 4]);
    }
}

#[test]
fn test_graphics_gpu_metadata_absent_callbacks() {
    let mut host = Fixture {
        context: true,
        ..Fixture::default()
    };
    /* Each optional backend entry falls back silently to its default. */
    assert_eq!(metadata::get_driver_version(&mut host), None);
    assert_eq!(metadata::get_renderer(&mut host), None);
    assert_eq!(metadata::get_gpu_dmem(&mut host), 0);
    assert_eq!(metadata::get_gpu_smem(&mut host), 0);
    assert_eq!(host.calls, [0; 4]);
    assert!(host.logs.is_empty());
}

#[test]
fn test_graphics_gpu_metadata_each_slot_dispatches_alone() {
    let mut host = Fixture {
        context: true,
        callbacks: [true; 4],
        texts: [Some(0x1000), Some(0x2000)],
        memory: [1024, 2048],
        ..Fixture::default()
    };
    /* Distinct callbacks prove each entry reads only its own slot, once. */
    assert_eq!(metadata::get_driver_version(&mut host), host.texts[0]);
    assert_eq!(host.calls, [1, 0, 0, 0]);
    assert_eq!(metadata::get_renderer(&mut host), host.texts[1]);
    assert_eq!(host.calls, [1, 1, 0, 0]);
    assert_eq!(metadata::get_gpu_dmem(&mut host), 1024);
    assert_eq!(host.calls, [1, 1, 1, 0]);
    assert_eq!(metadata::get_gpu_smem(&mut host), 2048);
    assert_eq!(host.calls, [1, 1, 1, 1]);

    /* Removing one slot leaves the others dispatching. */
    host.callbacks[1] = false;
    host.callbacks[2] = false;
    assert_eq!(metadata::get_driver_version(&mut host), host.texts[0]);
    assert_eq!(metadata::get_renderer(&mut host), None);
    assert_eq!(metadata::get_gpu_dmem(&mut host), 0);
    assert_eq!(metadata::get_gpu_smem(&mut host), 2048);
    assert_eq!(host.calls, [2, 1, 1, 2]);
    assert!(host.logs.is_empty());
}

#[test]
fn test_graphics_gpu_metadata_strings_returned_unchanged() {
    let mut host = Fixture {
        context: true,
        callbacks: [true; 4],
        ..Fixture::default()
    };
    let values = [None, Some(EMPTY), Some(OWNED), Some(STATIC_RENDERER)];
    for (i, value) in values.into_iter().enumerate() {
        host.texts = [value, value];
        /* The very identity comes back: no copy, no allocation. */
        assert_eq!(metadata::get_driver_version(&mut host), value);
        assert_eq!(metadata::get_renderer(&mut host), value);
        assert_eq!(host.calls, [i as u32 + 1, i as u32 + 1, 0, 0]);
    }
    assert_eq!(host.texts[0], Some(STATIC_RENDERER));
    assert!(host.logs.is_empty());
}

#[test]
fn test_graphics_gpu_metadata_memory_values_bit_for_bit() {
    let mut host = Fixture {
        context: true,
        callbacks: [true; 4],
        ..Fixture::default()
    };
    let values = [
        0,
        1,
        4294967295,
        4294967296,
        0x8000_0000_0000_0000,
        0x0123_4567_89ab_cdef,
        u64::MAX,
    ];
    for (i, value) in values.into_iter().enumerate() {
        host.memory = [value, !value];
        assert_eq!(metadata::get_gpu_dmem(&mut host), value);
        assert_eq!(metadata::get_gpu_smem(&mut host), !value);
        assert_eq!(host.calls, [0, 0, i as u32 + 1, i as u32 + 1]);
    }
    assert!(host.logs.is_empty());
}

#[test]
fn diagnostic_names_match_c() {
    for entry in [
        Entry::DriverVersion,
        Entry::Renderer,
        Entry::Dmem,
        Entry::Smem,
    ] {
        assert_eq!(entry.c_name().to_bytes(), entry.name().as_bytes());
    }
}
