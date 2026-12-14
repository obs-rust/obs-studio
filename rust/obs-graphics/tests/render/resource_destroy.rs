use obs_graphics::resource_destroy::{Kind, destroy};
use std::ffi::c_void;
use std::ptr::NonNull;

#[derive(Default)]
struct Fake {
    present: bool,
    events: Vec<String>,
}

impl obs_graphics::resource_destroy::Host for Fake {
    fn has_context(&self) -> bool {
        self.present
    }

    fn no_context(&mut self, kind: Kind) {
        self.events.push(format!("log {}", kind.function()));
    }

    fn memory_destroyed(&mut self, resource: NonNull<c_void>) {
        self.events.push(format!("memory 0x{:x}", resource.addr()));
    }

    fn destroy(&mut self, kind: Kind, resource: NonNull<c_void>) {
        self.events
            .push(format!("destroy {kind:?} 0x{:x}", resource.addr()));
    }
}

fn resource(address: usize) -> NonNull<c_void> {
    NonNull::new(address as *mut c_void).expect("test addresses are non-null")
}

#[test]
fn absent_context_logs_the_entry_point_and_stops() {
    for kind in [
        Kind::Texture,
        Kind::VolumeTexture,
        Kind::StageSurface,
        Kind::ZStencil,
        Kind::Swapchain,
    ] {
        let mut host = Fake::default();
        destroy(&mut host, kind, Some(resource(0x1000)));
        assert_eq!(host.events, [format!("log {}", kind.function())]);
    }
}

#[test]
fn a_null_resource_is_silent() {
    for kind in [
        Kind::Texture,
        Kind::VolumeTexture,
        Kind::StageSurface,
        Kind::ZStencil,
        Kind::Swapchain,
    ] {
        let mut host = Fake {
            present: true,
            events: Vec::new(),
        };
        destroy(&mut host, kind, None);
        assert!(host.events.is_empty(), "{kind:?}");
    }
}

#[test]
fn an_accounted_resource_leaves_memory_before_the_device_destroy() {
    for kind in [
        Kind::Texture,
        Kind::VolumeTexture,
        Kind::StageSurface,
        Kind::ZStencil,
    ] {
        let mut host = Fake {
            present: true,
            events: Vec::new(),
        };
        destroy(&mut host, kind, Some(resource(0x2000)));
        assert_eq!(
            host.events,
            [
                "memory 0x2000".to_owned(),
                format!("destroy {kind:?} 0x2000")
            ]
        );
    }
}

#[test]
fn a_swapchain_has_no_memory_entry() {
    let mut host = Fake {
        present: true,
        events: Vec::new(),
    };
    destroy(&mut host, Kind::Swapchain, Some(resource(0x3000)));
    assert_eq!(host.events, ["destroy Swapchain 0x3000"]);
}
