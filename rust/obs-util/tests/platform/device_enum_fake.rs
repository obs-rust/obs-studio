//! The fake host the `device_enum` Tier 1 and Tier 3 tests drive: the three
//! steps of [`Host`] answer from a scenario table and record the order they
//! were asked in ([`Fake::events`]).
//!
//! The trace names are the vocabulary the C oracle
//! (`rust/obs-c-oracle/oracle/device_enum_windows.c`) records too, so the
//! parity test compares the two traces as they are: `factory:ok` and
//! `factory:failed` for the creation, `enum:<i>:ok` and `enum:<i>:end` for
//! the adapter lookup, `desc:<i>:ok` and `desc:<i>:failed` for its
//! description, `release-adapter:<i>` for the adapter's `Release()` and
//! `release-factory` for the factory's. The callback's `offer:<i>:<luid>` is
//! recorded by the callback [`run`] supplies, into the same trace.

use std::cell::RefCell;
use std::rc::Rc;

use obs_util::device_enum::{Adapter, Host, enum_graphics_device_luids};

/// `DXGI_ADAPTER_DESC::AdapterLuid` of the adapter at `index`, as the oracle's
/// fake writes it: `LowPart` `0x1000 + index`, `HighPart` `0x2000 + index`.
pub fn luid(index: usize) -> u64 {
    let low = 0x1000u64.wrapping_add(u64::try_from(index).unwrap_or(u64::MAX));
    let high = 0x2000u64.wrapping_add(u64::try_from(index).unwrap_or(u64::MAX));
    (high << 32) | low
}

/// The fake host. Its public fields are the knobs a test turns; everything
/// the core asked for, and every offer the callback saw, lands in the shared
/// trace.
#[derive(Clone, Debug)]
pub struct Fake {
    /// The ordered events. Shared so the callback [`run`] supplies records
    /// into the same trace while the core holds `&mut Fake`.
    trace: Rc<RefCell<Vec<String>>>,
    /// Whether `CreateDXGIFactory1()` fails.
    pub factory_fails: bool,
    /// The factory's adapters: `Some(luid)` when `GetDesc()` succeeds,
    /// `None` when it fails.
    pub adapters: Vec<Option<u64>>,
}

impl Fake {
    /// A clean host: a factory that is created and has no adapters.
    pub fn new() -> Fake {
        Fake {
            trace: Rc::new(RefCell::new(Vec::new())),
            factory_fails: false,
            adapters: Vec::new(),
        }
    }

    /// A host whose factory holds `adapters`.
    pub fn with_adapters(adapters: Vec<Option<u64>>) -> Fake {
        Fake {
            adapters,
            ..Fake::new()
        }
    }

    /// Records one event.
    pub fn record(&mut self, event: String) {
        self.trace.borrow_mut().push(event);
    }

    /// The events recorded so far, in order.
    pub fn events(&self) -> Vec<String> {
        self.trace.borrow().clone()
    }

    /// The offers the callback saw, as `(index, luid)`.
    pub fn offers(&self) -> Vec<(u32, u64)> {
        self.trace
            .borrow()
            .iter()
            .filter_map(|event| {
                let rest = event.strip_prefix("offer:")?;
                let (index, luid) = rest.split_once(':')?;
                Some((index.parse().ok()?, luid.parse().ok()?))
            })
            .collect()
    }
}

impl Host for Fake {
    fn create_factory(&mut self) -> bool {
        self.record(
            if self.factory_fails {
                "factory:failed"
            } else {
                "factory:ok"
            }
            .to_string(),
        );
        !self.factory_fails
    }

    fn adapter_at(&mut self, index: u32) -> Adapter {
        let Some(adapter) = usize::try_from(index)
            .ok()
            .and_then(|index| self.adapters.get(index))
            .copied()
        else {
            self.record(format!("enum:{index}:end"));
            return Adapter::None;
        };

        self.record(format!("enum:{index}:ok"));
        self.record(format!(
            "desc:{index}:{}",
            if adapter.is_some() { "ok" } else { "failed" }
        ));
        self.record(format!("release-adapter:{index}"));
        match adapter {
            Some(luid) => Adapter::Described(luid),
            None => Adapter::Undescribed,
        }
    }

    fn release_factory(&mut self) {
        self.record("release-factory".to_string());
    }
}

/// Runs the core over `host`, recording each offer into the host's trace and
/// refusing `stop_index` (as the oracle's callback refuses the scenario's).
pub fn run(host: &mut Fake, stop_index: Option<u32>) -> bool {
    let trace = Rc::clone(&host.trace);
    enum_graphics_device_luids(host, |index, luid| {
        trace.borrow_mut().push(format!("offer:{index}:{luid}"));
        Some(index) != stop_index
    })
}
