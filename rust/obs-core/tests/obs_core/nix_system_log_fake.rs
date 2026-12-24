//! The fixture host the `nix_system_log` Tier 1 and Tier 3 tests log through.

use obs_core::nix_system_log::{Host, Kernel, Line, Memory, Processor};
use obs_util::config_file::Config;

/// What a host answers. `None` is a missing file, a failed call or an unset
/// variable.
#[derive(Clone, Debug)]
pub struct Fixture {
    pub processor: Option<Processor>,
    pub cores: (i32, i32),
    pub memory: Option<Memory>,
    pub kernel: Option<Kernel>,
    /// `/.flatpak-info`; `Some(None)` exists but cannot be opened.
    pub flatpak: Option<Option<Vec<u8>>>,
    pub os_release: Option<Vec<u8>>,
    pub current_desktop: Option<Vec<u8>>,
    pub session_desktop: Option<Vec<u8>>,
    pub session_type: Option<Vec<u8>>,
    pub x11: bool,
}

impl Default for Fixture {
    /// A host where every read fails: only the core count is logged.
    fn default() -> Self {
        Self {
            processor: None,
            cores: (4, 8),
            memory: None,
            kernel: None,
            flatpak: None,
            os_release: None,
            current_desktop: None,
            session_desktop: None,
            session_type: None,
            x11: false,
        }
    }
}

/// One thing the log did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    Line(Line),
    /// `obs_nix_x11_log_info()`.
    X11,
}

/// Runs over a [`Fixture`] and records what it logs. `SESSION` is
/// [`Host::LOGS_SESSION`]: false for OpenBSD.
pub struct Fake<const SESSION: bool> {
    pub fixture: Fixture,
    pub events: Vec<Event>,
}

impl<const SESSION: bool> Fake<SESSION> {
    pub fn new(fixture: Fixture) -> Self {
        Self {
            fixture,
            events: Vec::new(),
        }
    }
}

impl<const SESSION: bool> Host for Fake<SESSION> {
    const LOGS_SESSION: bool = SESSION;

    fn processor(&mut self) -> Option<Processor> {
        self.fixture.processor.clone()
    }
    fn cores(&mut self) -> (i32, i32) {
        self.fixture.cores
    }
    fn memory(&mut self) -> Option<Memory> {
        self.fixture.memory
    }
    fn kernel(&mut self) -> Option<Kernel> {
        self.fixture.kernel.clone()
    }
    fn in_flatpak(&mut self) -> bool {
        self.fixture.flatpak.is_some()
    }
    fn flatpak_info(&mut self) -> Option<Config> {
        let text = self.fixture.flatpak.clone().flatten()?;
        Some(Config::open_string(&text))
    }
    fn os_release(&mut self) -> Option<Vec<u8>> {
        self.fixture.os_release.clone()
    }
    fn env(&mut self, name: &str) -> Option<Vec<u8>> {
        match name {
            "XDG_CURRENT_DESKTOP" => self.fixture.current_desktop.clone(),
            "XDG_SESSION_DESKTOP" => self.fixture.session_desktop.clone(),
            "XDG_SESSION_TYPE" => self.fixture.session_type.clone(),
            other => panic!("the C reads no {other}"),
        }
    }
    fn on_x11(&mut self) -> bool {
        self.fixture.x11
    }
    fn log_x11_info(&mut self) {
        self.events.push(Event::X11);
    }
    fn log(&mut self, line: Line) {
        self.events.push(Event::Line(line));
    }
}
