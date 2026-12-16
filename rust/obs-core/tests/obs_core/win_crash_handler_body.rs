//! Tier 1: `obs_core::win_crash_handler`'s port of the crash handler body
//! (`libobs/obs-win-crash-handler.c.h`), over a fake Windows host.
//!
//! The C body was extracted behind a host seam (the commit before the RED
//! one) and its calls are characterized by `win_crash_handler_body_windows.c`
//! in the C oracle. These cases drive the safe core through [`fake::FakeHost`],
//! which answers like those fakes and records the same call trace, and are
//! written from the C's calls and report text by hand. The Windows parity
//! test (`win_crash_handler_body_parity.rs`, Tier 3) compares the two.
//!
//! The `steps_*` cases cover the symbols, gates, debugger and load-failure
//! paths, the full report and trace, and every host failure. The `edge_*`
//! cases pin the report of each failure and the no-module-match header.

use self::fake::{ALL_SCENARIOS, FakeHost, Scenario};
use obs_core::win_crash_handler::{DbgHelpSymbol, EXCEPTION_CONTINUE_SEARCH, Gate, InitGate};

pub(crate) mod fake {
    use core::fmt::Display;
    use std::fmt::Write as _;

    use obs_core::win_crash_handler::{
        DbgHelpSymbol, Gate, Host, InitGate, MaskFrame, Symbol, ThreadEntry, WinVersion,
        exception_handler, initialize_crash_handler,
    };

    /// One driver scenario, in the C wrapper's numbering.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub(crate) enum Scenario {
        Full,
        Debugger,
        LoadDbghelpFail,
        LoadSymbolFail,
        SymRefreshNoSymInfo,
        CpuReadFail,
        CpuOpenFail,
        CpuEmpty,
        SnapshotFail,
        OpenThreadFail,
        NoModuleMatch,
        CpuLong,
    }

    pub(crate) const ALL_SCENARIOS: [Scenario; 12] = [
        Scenario::Full,
        Scenario::Debugger,
        Scenario::LoadDbghelpFail,
        Scenario::LoadSymbolFail,
        Scenario::SymRefreshNoSymInfo,
        Scenario::CpuReadFail,
        Scenario::CpuOpenFail,
        Scenario::CpuEmpty,
        Scenario::SnapshotFail,
        Scenario::OpenThreadFail,
        Scenario::NoModuleMatch,
        Scenario::CpuLong,
    ];

    impl Scenario {
        /// The wrapper's `SCENARIO_*` value.
        #[allow(dead_code)]
        pub(crate) const fn code(self) -> u32 {
            match self {
                Self::Full => 0,
                Self::Debugger => 1,
                Self::LoadDbghelpFail => 2,
                Self::LoadSymbolFail => 3,
                Self::SymRefreshNoSymInfo => 4,
                Self::CpuReadFail => 5,
                Self::CpuOpenFail => 6,
                Self::CpuEmpty => 7,
                Self::SnapshotFail => 8,
                Self::OpenThreadFail => 9,
                Self::NoModuleMatch => 10,
                Self::CpuLong => 11,
            }
        }
    }

    #[derive(Clone, Copy, Debug)]
    pub(crate) struct FakeException;

    #[derive(Clone, Copy, Debug)]
    pub(crate) struct FakeSnapshot;

    #[derive(Clone, Copy, Debug)]
    pub(crate) struct FakeThread {
        thread_id: u32,
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub(crate) enum FakeTrace {
        Main,
        Local,
    }

    #[derive(Clone, Copy)]
    struct TraceState {
        instruction_ptr: u64,
        frame: MaskFrame,
    }

    impl TraceState {
        const EMPTY: Self = Self {
            instruction_ptr: 0,
            frame: MaskFrame {
                stack: 0,
                pc: 0,
                params: [0; 4],
            },
        };
    }

    const THREADS: [ThreadEntry; 3] = [
        ThreadEntry {
            thread_id: 10,
            owner_process_id: 100,
        },
        ThreadEntry {
            thread_id: 11,
            owner_process_id: 100,
        },
        ThreadEntry {
            thread_id: 12,
            owner_process_id: 200,
        },
    ];

    const MODULES: [(&[u8], u64, u32); 2] = [
        (b"C:\\Program Files\\OBS\\obs64.exe", 0x1000, 0x2000),
        (b"C:\\Windows\\System32\\KERNEL32.DLL", 0x4000, 0x1000),
    ];

    const FIXED_DATE_TIME: &[u8] = b"2026-12-14, 23:44:45";

    /// What one run of the fake host produced.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub(crate) struct FakeRun {
        pub(crate) report: Vec<u8>,
        pub(crate) trace: String,
        pub(crate) return_value: i32,
        pub(crate) bcrash_called: bool,
        pub(crate) inside: bool,
        pub(crate) install_count: u32,
    }

    pub(crate) struct FakeHost {
        scenario: Scenario,
        trace: String,
        report: Vec<u8>,
        module_list: Vec<u8>,
        bcrash_called: bool,
        install_count: u32,
        has_sym_info: bool,
        main_state: TraceState,
        local_state: TraceState,
        main_index: usize,
        local_index: usize,
        snapshot_index: usize,
    }

    impl FakeHost {
        fn new(scenario: Scenario) -> Self {
            Self {
                scenario,
                trace: String::new(),
                report: Vec::new(),
                module_list: Vec::new(),
                bcrash_called: false,
                install_count: 0,
                has_sym_info: true,
                main_state: TraceState::EMPTY,
                local_state: TraceState::EMPTY,
                main_index: 0,
                local_index: 0,
                snapshot_index: 0,
            }
        }

        /// Installs the filter twice, then calls the exception handler once,
        /// as the C driver does.
        pub(crate) fn execute(scenario: Scenario) -> FakeRun {
            let mut host = Self::new(scenario);
            let mut gate = Gate::new();
            let mut init = InitGate::new();

            initialize_crash_handler(&mut host, &mut init);
            initialize_crash_handler(&mut host, &mut init);
            let return_value = exception_handler(&mut host, FakeException, &mut gate);

            FakeRun {
                report: host.report,
                trace: host.trace,
                return_value,
                bcrash_called: host.bcrash_called,
                inside: gate.is_inside(),
                install_count: host.install_count,
            }
        }

        fn hit(&mut self, line: &str) {
            self.trace.push_str(line);
            self.trace.push('\n');
        }

        fn hit_value(&mut self, name: &str, value: impl Display) {
            let _ = writeln!(self.trace, "{name}:{value}");
        }

        fn hit_hex(&mut self, name: &str, value: u64) {
            let _ = writeln!(self.trace, "{name}:{value:x}");
        }

        fn state(&self, trace: FakeTrace) -> &TraceState {
            match trace {
                FakeTrace::Main => &self.main_state,
                FakeTrace::Local => &self.local_state,
            }
        }

        fn state_mut(&mut self, trace: FakeTrace) -> &mut TraceState {
            match trace {
                FakeTrace::Main => &mut self.main_state,
                FakeTrace::Local => &mut self.local_state,
            }
        }
    }

    fn copy_name(out: &mut [u8], name: &[u8]) -> usize {
        let len = name.len().min(out.len());
        if let (Some(dst), Some(src)) = (out.get_mut(..len), name.get(..len)) {
            dst.copy_from_slice(src);
        }
        if let Some(slot) = out.get_mut(len) {
            *slot = 0;
        }
        len
    }

    impl Host for FakeHost {
        type Snapshot = FakeSnapshot;
        type Thread = FakeThread;
        type Trace = FakeTrace;
        type Exception = FakeException;

        fn load_dbghelp(&mut self) -> bool {
            self.hit("load_dbghelp");
            !matches!(self.scenario, Scenario::LoadDbghelpFail)
        }

        fn load_dbghelp_symbol(&mut self, symbol: DbgHelpSymbol) -> bool {
            self.hit_value("load_symbol", symbol.index());
            !(matches!(self.scenario, Scenario::LoadSymbolFail) && symbol.index() == 4)
        }

        fn begin_exception(&mut self, _exception: FakeException) {
            self.hit("begin_exception");
            self.main_index = 0;
        }

        fn get_system_time(&mut self) {
            self.hit("get_system_time");
        }

        fn exception_code(&mut self) -> u32 {
            0xC000_0005
        }

        fn sym_set_options(&mut self) {
            self.hit("sym_set_options");
        }

        fn sym_initialize_called(&mut self) -> bool {
            self.hit("sym_initialize_called");
            matches!(self.scenario, Scenario::SymRefreshNoSymInfo)
        }

        fn sym_initialize(&mut self, invade: bool) {
            self.hit_value("sym_initialize", u8::from(invade));
        }

        fn sym_refresh_module_list(&mut self) {
            self.hit("sym_refresh_module_list");
        }

        fn alloc_sym_info(&mut self) {
            self.hit("alloc_sym_info");
            self.has_sym_info = !matches!(self.scenario, Scenario::SymRefreshNoSymInfo);
        }

        fn has_sym_info(&mut self) -> bool {
            self.hit_value("has_sym_info", u8::from(self.has_sym_info));
            self.has_sym_info
        }

        fn win_version(&mut self) -> WinVersion {
            self.hit("win_version");
            WinVersion {
                major: 10,
                minor: 0,
                build: 26100,
                revision: 1742,
            }
        }

        fn open_processor_key(&mut self) -> bool {
            self.hit("open_processor_key");
            !matches!(self.scenario, Scenario::CpuOpenFail)
        }

        fn read_processor_name(&mut self, out: &mut [u8]) -> Option<usize> {
            self.hit("read_processor_name");
            match self.scenario {
                Scenario::CpuReadFail => None,
                Scenario::CpuEmpty => Some(0),
                Scenario::CpuLong => {
                    let len = 4000.min(out.len());
                    for (index, slot) in out.iter_mut().take(len).enumerate() {
                        slot.clone_from(&(b'a' + (index % 26) as u8));
                    }
                    Some(len)
                }
                _ => {
                    let name = b"Fake CPU 64";
                    let mut buf = [0u8; 11];
                    buf.copy_from_slice(name);
                    Some(copy_name(out, &buf))
                }
            }
        }

        fn close_processor_key(&mut self) {
            self.hit("close_processor_key");
        }

        fn main_trace(&self) -> FakeTrace {
            FakeTrace::Main
        }

        fn local_trace(&mut self) -> FakeTrace {
            self.local_state = TraceState::EMPTY;
            self.local_index = 0;
            FakeTrace::Local
        }

        fn instruction_ptr(&self, trace: FakeTrace) -> u64 {
            self.state(trace).instruction_ptr
        }

        fn init_instruction_data(&mut self, trace: FakeTrace) {
            self.hit("init_instruction_data");
            let instruction_ptr = match trace {
                FakeTrace::Main => {
                    self.main_index = 0;
                    if matches!(self.scenario, Scenario::NoModuleMatch) {
                        0x9000
                    } else {
                        0x1500
                    }
                }
                FakeTrace::Local => 0x4200,
            };
            let state = self.state_mut(trace);
            state.instruction_ptr = instruction_ptr;
            state.frame.pc = instruction_ptr;
        }

        fn frame_pc(&self, trace: FakeTrace) -> u64 {
            self.state(trace).frame.pc
        }

        fn frame_values(&self, trace: FakeTrace) -> MaskFrame {
            self.state(trace).frame
        }

        fn set_frame_values(&mut self, trace: FakeTrace, frame: MaskFrame) {
            self.state_mut(trace).frame = frame;
        }

        fn stack_walk(&mut self, _thread: FakeThread, trace: FakeTrace) -> bool {
            self.hit("stack_walk");
            match trace {
                FakeTrace::Main => {
                    let index = self.main_index;
                    self.main_index = index.saturating_add(1);
                    match index {
                        0 => {
                            self.main_state.frame = MaskFrame {
                                stack: 0x100,
                                pc: 0x1500,
                                params: [0x11, 0x22, 0x33, 0x44],
                            };
                            true
                        }
                        1 => {
                            self.main_state.frame = MaskFrame {
                                stack: 0x200,
                                pc: 0x1800,
                                params: [0xaa, 0xbb, 0xcc, 0xdd],
                            };
                            true
                        }
                        _ => false,
                    }
                }
                FakeTrace::Local => {
                    let index = self.local_index;
                    self.local_index = index.saturating_add(1);
                    if index == 0 {
                        self.local_state.frame = MaskFrame {
                            stack: 0x2000,
                            pc: 0x4200,
                            params: [0, 1, 2, 3],
                        };
                        true
                    } else {
                        false
                    }
                }
            }
        }

        fn module_name_for_address(&mut self, address: u64, out: &mut [u8]) -> usize {
            self.hit_hex("module_name_for_address", address);
            let name: &[u8] = match address {
                0x1500 | 0x1800 => b"c:\\program files\\obs\\obs64.exe",
                0x4200 => b"c:\\windows\\system32\\kernel32.dll",
                _ => b"",
            };
            copy_name(out, name)
        }

        fn lowercase_name(&mut self, name: &mut [u8]) {
            name.make_ascii_lowercase();
        }

        fn symbol_name(&mut self, address: u64, out: &mut [u8]) -> Option<Symbol> {
            self.hit_hex("symbol_name", address);
            if !self.has_sym_info {
                return None;
            }
            let (name, offset, flags): (&[u8], u64, u32) = match address {
                0x1500 => (b"main", 0x1a, 0),
                0x1800 => (b"Exported", 0x123, 0x200),
                _ => return None,
            };
            let _ = copy_name(out, name);
            Some(Symbol {
                offset,
                flags,
                name_len: name.len(),
            })
        }

        fn enumerate_modules<F>(&mut self, mut visit: F)
        where
            F: FnMut(&mut Self, &[u8], u64, u32) -> bool,
        {
            self.hit("enumerate_modules");
            for (name, base, size) in MODULES {
                if !visit(self, name, base, size) {
                    break;
                }
            }
        }

        fn append_report(&mut self, text: &[u8]) {
            self.report.extend_from_slice(text);
        }

        fn append_module_list(&mut self, text: &[u8]) {
            self.module_list.extend_from_slice(text);
        }

        fn append_module_list_to_report(&mut self) {
            self.report.extend_from_slice(&self.module_list);
        }

        fn bcrash(&mut self) {
            self.hit("bcrash");
            self.bcrash_called = true;
        }

        fn current_thread_id(&self) -> u32 {
            10
        }

        fn current_process_id(&self) -> u32 {
            100
        }

        fn create_thread_snapshot(&mut self) -> Option<FakeSnapshot> {
            self.hit("create_thread_snapshot");
            if matches!(self.scenario, Scenario::SnapshotFail) {
                None
            } else {
                Some(FakeSnapshot)
            }
        }

        fn snapshot_first(&mut self, _snapshot: FakeSnapshot) -> Option<ThreadEntry> {
            self.hit("snapshot_first");
            self.snapshot_index = 0;
            let entry = THREADS.first().copied();
            if entry.is_some() {
                self.snapshot_index = 1;
            }
            entry
        }

        fn snapshot_next(&mut self, _snapshot: FakeSnapshot) -> Option<ThreadEntry> {
            self.hit("snapshot_next");
            let entry = THREADS.get(self.snapshot_index).copied();
            if entry.is_some() {
                self.snapshot_index = self.snapshot_index.saturating_add(1);
            }
            entry
        }

        fn close_snapshot(&mut self, _snapshot: FakeSnapshot) {
            self.hit("close_snapshot");
        }

        fn open_thread(&mut self, thread_id: u32) -> Option<FakeThread> {
            self.hit_value("open_thread", thread_id);
            if matches!(self.scenario, Scenario::OpenThreadFail) && thread_id == 10 {
                None
            } else {
                Some(FakeThread { thread_id })
            }
        }

        fn close_thread(&mut self, thread: FakeThread) {
            self.hit_value("close_thread", thread.thread_id);
        }

        fn read_thread_context(&mut self, thread: FakeThread, _trace: FakeTrace) {
            self.hit_value("read_thread_context", thread.thread_id);
        }

        fn thread_name(&mut self, thread: FakeThread, out: &mut Vec<u8>) -> bool {
            self.hit_value("thread_name", thread.thread_id);
            out.clear();
            if thread.thread_id == 10 {
                out.extend_from_slice(b"Render Thread");
                true
            } else {
                false
            }
        }

        fn release_thread_name(&mut self) {
            self.hit("release_thread_name");
        }

        fn date_time(&mut self, out: &mut [u8]) -> usize {
            self.hit("date_time");
            copy_name(out, FIXED_DATE_TIME)
        }

        fn is_64_bit(&mut self) -> bool {
            true
        }

        fn obs_version(&self) -> &'static [u8] {
            b"31.0.0"
        }

        fn release_id(&self) -> &'static [u8] {
            b"24H2"
        }

        fn windows_is_64_bit(&mut self) -> bool {
            true
        }

        fn is_debugger_present(&mut self) -> bool {
            self.hit("is_debugger_present");
            matches!(self.scenario, Scenario::Debugger)
        }

        fn install_filter(&mut self) {
            self.hit("install_filter");
            self.install_count = self.install_count.saturating_add(1);
        }
    }
}

use fake::FakeRun;

/// The calls the original C body makes in the full scenario, in order.
fn full_trace() -> String {
    let mut trace = String::new();
    for line in ["install_filter", "is_debugger_present", "load_dbghelp"] {
        trace.push_str(line);
        trace.push('\n');
    }
    for index in 0..=10 {
        trace.push_str(&format!("load_symbol:{index}\n"));
    }
    for line in [
        "begin_exception",
        "get_system_time",
        "sym_set_options",
        "sym_initialize_called",
        "sym_initialize:1",
        "alloc_sym_info",
        "win_version",
        "open_processor_key",
        "read_processor_name",
        "close_processor_key",
        "init_instruction_data",
        "enumerate_modules",
        "date_time",
        "create_thread_snapshot",
        "snapshot_first",
        "open_thread:10",
        "read_thread_context:10",
        "init_instruction_data",
        "thread_name:10",
        "release_thread_name",
        "stack_walk",
        "module_name_for_address:1500",
        "has_sym_info:1",
        "symbol_name:1500",
        "stack_walk",
        "module_name_for_address:1800",
        "has_sym_info:1",
        "symbol_name:1800",
        "stack_walk",
        "close_thread:10",
        "snapshot_next",
        "snapshot_next",
        "snapshot_next",
        "snapshot_first",
        "snapshot_next",
        "open_thread:11",
        "read_thread_context:11",
        "init_instruction_data",
        "thread_name:11",
        "release_thread_name",
        "stack_walk",
        "module_name_for_address:4200",
        "has_sym_info:1",
        "symbol_name:4200",
        "stack_walk",
        "close_thread:11",
        "snapshot_next",
        "snapshot_next",
        "close_snapshot",
        "bcrash",
    ] {
        trace.push_str(line);
        trace.push('\n');
    }
    trace
}

const TRACE_TOP_64: &str = concat!(
    "Stack            EIP              Arg0             ",
    "Arg1             Arg2             Arg3             Address\r\n",
);

const FULL_REPORT: &str = concat!(
    "Unhandled exception: c0000005\r\n",
    "Date/Time: 2026-12-14, 23:44:45\r\n",
    "Fault address: 1500 (c:\\program files\\obs\\obs64.exe)\r\n",
    "libobs version: 31.0.0 (64-bit)\r\n",
    "Windows version: 10.0 build 26100 (release: 24H2; revision: 1742; 64-bit)\r\n",
    "CPU: Fake CPU 64\r\n",
    "\r\n",
    "\r\n",
    "Thread A: Render Thread (Crashed)\r\n",
    "Stack            EIP              Arg0             ",
    "Arg1             Arg2             Arg3             Address\r\n",
    "0000000000000100 0000000000001500 0000000000000011 0000000000000022 ",
    "0000000000000033 0000000000000044 obs64.exe!main+0x1a\r\n",
    "0000000000000200 0000000000001800 00000000000000AA 00000000000000BB ",
    "00000000000000CC 00000000000000DD obs64.exe!0x1800\r\n",
    "\r\n",
    "Thread B:\r\n",
    "Stack            EIP              Arg0             ",
    "Arg1             Arg2             Arg3             Address\r\n",
    "0000000000002000 0000000000004200 0000000000000000 0000000000000001 ",
    "0000000000000002 0000000000000003 kernel32.dll!0x4200\r\n",
    "\r\n",
    "Loaded modules:\r\n",
    "Base Address                      Module\r\n",
    "0000000000001000-0000000000003000 C:\\Program Files\\OBS\\obs64.exe\r\n",
    "0000000000004000-0000000000005000 C:\\Windows\\System32\\KERNEL32.DLL\r\n",
);

fn full_report() -> String {
    FULL_REPORT.to_owned()
}

fn report_text(run: &FakeRun) -> String {
    String::from_utf8(run.report.clone()).expect("report is ASCII")
}

fn assert_empty_failure(run: &FakeRun) {
    assert!(run.report.is_empty(), "report: {:?}", report_text(run));
    assert!(run.bcrash_called);
    assert!(run.inside);
    assert_eq!(run.return_value, 0);
    assert_eq!(run.install_count, 1);
}

#[test]
fn steps_dbghelp_symbols() {
    let names = [
        c"SymInitialize",
        c"SymCleanup",
        c"SymSetOptions",
        c"SymFunctionTableAccess64",
        c"SymGetModuleBase64",
        c"SymFromAddrW",
        c"SymGetModuleInfo64",
        c"SymRefreshModuleList",
        c"StackWalk64",
        c"EnumerateLoadedModulesW64",
        c"MiniDumpWriteDump",
    ];
    assert_eq!(DbgHelpSymbol::ALL.len(), names.len());
    for (index, (symbol, name)) in DbgHelpSymbol::ALL.iter().zip(names).enumerate() {
        assert_eq!(symbol.index(), index);
        assert_eq!(symbol.name(), name);
    }
}

#[test]
fn steps_gate_and_init_gate() {
    let mut gate = Gate::new();
    assert!(!gate.is_inside());
    assert!(!gate.pass_on(false));
    assert!(gate.pass_on(true));
    gate.enter();
    assert!(gate.is_inside());
    assert!(gate.pass_on(false));
    assert!(gate.pass_on(true));

    let mut init = InitGate::new();
    assert!(init.should_install());
    init.mark_installed();
    assert!(!init.should_install());
    assert_eq!(EXCEPTION_CONTINUE_SEARCH, 0);
}

#[test]
fn steps_debugger_passes_through() {
    let run = FakeHost::execute(Scenario::Debugger);
    assert_eq!(run.trace, "install_filter\nis_debugger_present\n");
    assert!(run.report.is_empty());
    assert_eq!(run.return_value, EXCEPTION_CONTINUE_SEARCH);
    assert!(!run.bcrash_called);
    assert!(!run.inside);
    assert_eq!(run.install_count, 1);
}

#[test]
fn steps_load_failures_stop_before_begin_exception() {
    let run = FakeHost::execute(Scenario::LoadDbghelpFail);
    assert_eq!(
        run.trace,
        "install_filter\nis_debugger_present\nload_dbghelp\nbcrash\n"
    );
    assert_empty_failure(&run);

    let run = FakeHost::execute(Scenario::LoadSymbolFail);
    assert_eq!(
        run.trace,
        concat!(
            "install_filter\n",
            "is_debugger_present\n",
            "load_dbghelp\n",
            "load_symbol:0\n",
            "load_symbol:1\n",
            "load_symbol:2\n",
            "load_symbol:3\n",
            "load_symbol:4\n",
            "bcrash\n",
        )
    );
    assert_empty_failure(&run);
}

#[test]
fn steps_full_trace_and_report() {
    let run = FakeHost::execute(Scenario::Full);
    assert_eq!(run.trace, full_trace());
    assert_eq!(report_text(&run), full_report());
    assert_eq!(run.return_value, 0);
    assert!(run.bcrash_called);
    assert!(run.inside);
    assert_eq!(run.install_count, 1);
    assert!(TRACE_TOP_64.contains("Stack"));
}

#[test]
fn steps_sym_refresh_no_sym_info() {
    let run = FakeHost::execute(Scenario::SymRefreshNoSymInfo);
    let expected_trace = full_trace()
        .replace("sym_initialize:1\n", "sym_refresh_module_list\n")
        .replace("has_sym_info:1\n", "has_sym_info:0\n")
        .replace("symbol_name:1500\n", "")
        .replace("symbol_name:1800\n", "")
        .replace("symbol_name:4200\n", "");
    assert_eq!(run.trace, expected_trace);
    let expected_report = full_report()
        .replace("obs64.exe!main+0x1a", "obs64.exe!0x1500")
        .replace("obs64.exe!0x1800", "obs64.exe!0x1800")
        .replace("kernel32.dll!0x4200", "kernel32.dll!0x4200");
    assert_eq!(report_text(&run), expected_report);
    assert_eq!(run.return_value, 0);
    assert!(run.bcrash_called);
    assert!(run.inside);
    assert_eq!(run.install_count, 1);
}

#[test]
fn steps_cpu_query_failures() {
    let full = full_trace();

    let run = FakeHost::execute(Scenario::CpuOpenFail);
    let expected_trace = full.replace("read_processor_name\nclose_processor_key\n", "");
    assert_eq!(run.trace, expected_trace);
    let expected_report =
        full_report().replace("CPU: Fake CPU 64\r\n", "CPU: <unable to query>\r\n");
    assert_eq!(report_text(&run), expected_report);
    assert!(run.bcrash_called);
    assert!(run.inside);

    let run = FakeHost::execute(Scenario::CpuReadFail);
    assert_eq!(run.trace, full);
    let expected_report =
        full_report().replace("CPU: Fake CPU 64\r\n", "CPU: <unable to query>\r\n");
    assert_eq!(report_text(&run), expected_report);
    assert!(run.bcrash_called);
    assert!(run.inside);
}

#[test]
fn steps_cpu_empty_and_long() {
    let full = full_trace();

    let run = FakeHost::execute(Scenario::CpuEmpty);
    assert_eq!(run.trace, full);
    let expected_report = full_report().replace("CPU: Fake CPU 64\r\n", "CPU: (null)\r\n");
    assert_eq!(report_text(&run), expected_report);
    assert!(run.bcrash_called);

    let run = FakeHost::execute(Scenario::CpuLong);
    assert_eq!(run.trace, full);
    let long_cpu: String = (0..4000)
        .map(|index| char::from(b'a' + (index % 26) as u8))
        .collect();
    let expected_report =
        full_report().replace("CPU: Fake CPU 64\r\n", &format!("CPU: {long_cpu}\r\n"));
    assert_eq!(report_text(&run), expected_report);
    assert!(run.bcrash_called);
}

#[test]
fn steps_snapshot_failure_writes_header_and_modules() {
    let run = FakeHost::execute(Scenario::SnapshotFail);
    let full = full_trace();
    let marker = "create_thread_snapshot\n";
    let prefix = full.find(marker).map(|at| &full[..at + marker.len()]);
    assert_eq!(
        run.trace,
        format!("{}bcrash\n", prefix.expect("snapshot marker"))
    );
    let expected_report = full_report()
        .split("\r\nThread A:")
        .next()
        .expect("header")
        .to_owned()
        + "\r\nLoaded modules:\r\nBase Address                      Module\r\n\
          0000000000001000-0000000000003000 C:\\Program Files\\OBS\\obs64.exe\r\n\
          0000000000004000-0000000000005000 C:\\Windows\\System32\\KERNEL32.DLL\r\n";
    assert_eq!(report_text(&run), expected_report);
    assert!(run.bcrash_called);
    assert!(run.inside);
}

#[test]
fn steps_open_thread_failure_skips_only_that_thread() {
    let run = FakeHost::execute(Scenario::OpenThreadFail);
    let full = full_trace();
    let start = full.find("open_thread:10\n").expect("thread 10 opens");
    let end_marker = "close_thread:10\n";
    let end = full.find(end_marker).expect("thread 10 closes") + end_marker.len();
    let expected_trace = format!("{}open_thread:10\n{}", &full[..start], &full[end..]);
    assert_eq!(run.trace, expected_trace);

    let expected_report = full_report()
        .replace(
            "\r\nThread A: Render Thread (Crashed)\r\nStack            EIP              Arg0             Arg1             Arg2             Arg3             Address\r\n\
             0000000000000100 0000000000001500 0000000000000011 0000000000000022 0000000000000033 0000000000000044 obs64.exe!main+0x1a\r\n\
             0000000000000200 0000000000001800 00000000000000AA 00000000000000BB 00000000000000CC 00000000000000DD obs64.exe!0x1800\r\n",
            "",
        );
    assert_eq!(report_text(&run), expected_report);
    assert!(run.bcrash_called);
    assert!(run.inside);
}

#[test]
fn steps_no_module_match_header() {
    let run = FakeHost::execute(Scenario::NoModuleMatch);
    assert_eq!(run.trace, full_trace());
    let expected_report = full_report().replace(
        "Fault address: 1500 (c:\\program files\\obs\\obs64.exe)\r\n",
        "Fault address: 9000 ((null))\r\n",
    );
    assert_eq!(report_text(&run), expected_report);
    assert!(run.bcrash_called);
    assert!(run.inside);
}

#[test]
fn steps_all_scenarios_share_the_install_once_gate() {
    for scenario in ALL_SCENARIOS {
        let run = FakeHost::execute(scenario);
        assert_eq!(run.install_count, 1, "{scenario:?}");
        assert_eq!(run.return_value, 0, "{scenario:?}");
    }
}
